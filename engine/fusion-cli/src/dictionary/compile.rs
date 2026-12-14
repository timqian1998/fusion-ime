use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
};

use fusion_core::{
    dictionary::{
        Kind,
        format::{
            CHINESE_PERSON_FLAG, CHINESE_PERSON_FLAGS, CHINESE_WHOLE_INPUT_FLAG,
            ENGLISH_PERSON_SEPARATOR, JAPANESE_PERSON_POS, JAPANESE_PERSON_PREFIX,
        },
        initial_sound,
    },
    pinyin::SyllableId,
    romaji,
};
use serde_json::json;

use super::{
    Input,
    tables::{Compiled, Index, Tables, append, size},
};

#[cfg(test)]
pub(super) fn chinese(lexicon: &Input, bigrams: &Input) -> Result<[Compiled; 2], String> {
    chinese_with_model(lexicon, bigrams, None)
}

pub(super) fn chinese_with_model(
    lexicon: &Input,
    bigrams: &Input,
    word_model: Option<&Input>,
) -> Result<[Compiled; 2], String> {
    let mut vocabulary = BTreeSet::new();
    let mut pairs = Vec::new();
    let bigram_rows = bigrams.rows(["previous", "next", "count"], |[previous, next, count]| {
        nonempty(previous)?;
        nonempty(next)?;
        vocabulary.extend([previous, next]);
        pairs.push((previous, next, parse::<u32>(count)?));
        Ok(())
    })?;

    let mut lexemes = Vec::new();
    let mut reading_buffer = Vec::new();
    let mut unknown = BTreeMap::new();
    let mut skipped = 0;
    let mut aliases = 0;
    let mut packed_person_names = false;
    let mut lex = Tables::default();
    let lexicon_rows = lexicon.rows(
        ["word", "pinyin", "frequency", "source"],
        |[word, pinyin, frequency, source]| {
            nonempty(word)?;
            nonempty(pinyin)?;
            vocabulary.insert(word);
            let frequency = parse::<f32>(frequency)?;
            if !frequency.is_finite() || frequency < 0.0 {
                return Err("expected a finite nonnegative frequency".into());
            }
            reading_buffer.clear();
            let mut supported = true;
            for syllable in pinyin.split_ascii_whitespace() {
                match syllable_id(syllable, &mut aliases) {
                    Some(id) => reading_buffer.extend_from_slice(&id.raw().to_le_bytes()),
                    None => {
                        *unknown.entry(syllable).or_insert(0) += 1;
                        supported = false;
                    }
                }
            }
            if supported && !reading_buffer.is_empty() {
                let (source, whole_input_only) = source
                    .strip_suffix(";whole-input-only")
                    .map_or((source, false), |source| (source, true));
                let is_person_name = source.split('+').any(|id| id == "wikidata-famous-people");
                packed_person_names |= is_person_name || whole_input_only;
                lexemes.push((
                    lex.pool.intern(&reading_buffer)?,
                    word,
                    frequency.abs().to_bits(),
                    is_person_name,
                    whole_input_only || source == "wikidata-famous-people",
                ));
            } else {
                skipped += 1;
            }
            Ok(())
        },
    )?;

    let vocabulary: Vec<_> = vocabulary.into_iter().collect();
    // Use a separate, canonical pool serialization for the vocabulary fingerprint.
    let mut vocabulary_pool = super::tables::Pool::default();
    for &word in &vocabulary {
        vocabulary_pool.intern(word)?;
        let offset = lex.pool.intern(word)?;
        append(&mut lex.auxiliary, [offset]);
    }
    lex.vocabulary_crc = vocabulary_pool.crc();

    let word_id = |word: &str| {
        vocabulary
            .binary_search_by(|candidate| candidate.cmp(&word))
            .map_err(|_| String::from("missing vocabulary word"))
            .and_then(size)
    };
    let mut main = Index::new();
    for (reading, word, mut frequency, is_person_name, whole_input_only) in lexemes {
        let id = word_id(word)?;
        if packed_person_names {
            frequency = (frequency & !CHINESE_PERSON_FLAGS)
                | (u32::from(is_person_name) * CHINESE_PERSON_FLAG)
                | (u32::from(whole_input_only) * CHINESE_WHOLE_INPUT_FLAG);
        }
        main.push(reading, [id, frequency]);
    }
    main.sort(&lex.pool);
    let mut secondary = Index::new();
    let mut initials = Vec::new();
    for (i, (phonetic_key, [_, score])) in main.0.iter().enumerate() {
        if packed_person_names && score & CHINESE_WHOLE_INPUT_FLAG != 0 {
            continue;
        }
        initials.clear();
        for &code in lex.pool.get(*phonetic_key).as_chunks::<2>().0 {
            let id = SyllableId::from_raw(u16::from_le_bytes(code)).ok_or("invalid syllable ID")?;
            initials.push(initial_sound(id).as_bytes()[0]);
        }
        secondary.push(lex.pool.intern(&initials)?, [size(i)?, *phonetic_key]);
    }
    secondary.sort(&lex.pool);
    lex.main = main.emit()?;
    lex.secondary = secondary.emit()?;

    let mut bigram = Tables {
        vocabulary_crc: lex.vocabulary_crc,
        ..Tables::default()
    };
    let mut scores = pairs
        .into_iter()
        .map(|(previous, next, count)| Ok::<_, String>([word_id(previous)?, word_id(next)?, count]))
        .collect::<Result<Vec<_>, _>>()?;
    scores.sort_unstable_by_key(|row| (row[0], row[1]));
    if scores.windows(2).any(|rows| rows[0][..2] == rows[1][..2]) {
        return Err(format!("{}: duplicate bigram", bigrams.name));
    }
    for row in scores {
        append(&mut bigram.main.rows, row);
    }
    let bigram = if let Some(model) = word_model {
        bigram.secondary.rows = std::mem::take(&mut bigram.main.rows);
        let stats = compile_chinese_word_model(&mut bigram, model, word_id, vocabulary.len())?;
        bigram.finish_chinese_word_model(
            &[bigrams, lexicon, model],
            json!({
                "model": "witten-bell", "minimum_count": stats.minimum_count,
                "bigram_rows": stats.pairs, "predecessors": stats.contexts,
                "unigram_tokens": stats.tokens, "legacy_bigram_rows": bigram_rows,
            }),
        )?
    } else {
        bigram.finish(
            Kind::ChineseBigram,
            &[bigrams, lexicon],
            json!({"bigram_rows": bigram_rows}),
        )?
    };
    Ok([
        lex.finish(Kind::Chinese, &[lexicon, bigrams], json!({
            "lexicon_rows": lexicon_rows, "vocabulary_words": vocabulary.len(),
            "skipped_reading_rows": skipped, "unknown_syllables": unknown, "alias_occurrences": aliases,
            "packed_person_names": packed_person_names,
        }))?,
        bigram,
    ])
}

#[derive(Default)]
struct ChineseModelStats {
    pairs: usize,
    contexts: usize,
    tokens: u32,
    minimum_count: u32,
}

fn compile_chinese_word_model(
    tables: &mut Tables,
    input: &Input,
    word_id: impl Fn(&str) -> Result<u32, String>,
    vocabulary_size: usize,
) -> Result<ChineseModelStats, String> {
    let mut unigrams = vec![0u32; vocabulary_size];
    let mut pairs = Vec::new();
    let mut stats = ChineseModelStats::default();
    input.rows(["previous", "next", "count"], |[previous, next, count]| {
        let next = word_id(next)?;
        let count = parse::<u32>(count)?;
        if count == 0 {
            return Err("Chinese word model count must be positive".into());
        }
        if previous.is_empty() {
            let slot = &mut unigrams[next as usize];
            if *slot != 0 {
                return Err("duplicate unigram".into());
            }
            *slot = count;
            stats.tokens = stats
                .tokens
                .checked_add(count)
                .ok_or("unigram total exceeds u32")?;
        } else {
            pairs.push([word_id(previous)?, next, count]);
        }
        Ok(())
    })?;
    pairs.sort_unstable();
    if pairs.windows(2).any(|rows| rows[0][..2] == rows[1][..2]) {
        return Err(format!("{}: duplicate word bigram", input.name));
    }
    if stats.tokens == 0 {
        return Err(format!("{}: missing unigrams", input.name));
    }
    append(&mut tables.auxiliary, [stats.tokens]);
    append(&mut tables.auxiliary, unigrams.iter().copied());
    stats.pairs = pairs.len();
    stats.minimum_count = pairs.iter().map(|row| row[2]).min().unwrap_or(0);
    let mut offset = 0;
    for group in pairs.chunk_by(|a, b| a[0] == b[0]) {
        let previous = group[0][0];
        let mut total = 0u32;
        for &[_previous, next, count] in group {
            if count > unigrams[next as usize] {
                return Err(format!(
                    "{}: pair count exceeds successor unigram",
                    input.name
                ));
            }
            total = total.checked_add(count).ok_or("bigram total exceeds u32")?;
            append(&mut tables.main.rows, [next, count]);
        }
        if total > unigrams[previous as usize] {
            return Err(format!(
                "{}: pair total exceeds predecessor unigram",
                input.name
            ));
        }
        append(&mut tables.main.keys, [previous, size(offset)?, total]);
        offset += group.len();
        stats.contexts += 1;
    }
    Ok(stats)
}

pub(super) fn bigrams(input: &Input, kind: Kind) -> Result<Compiled, String> {
    let mut pairs = Vec::new();
    let mut totals = HashMap::<&str, u32>::new();
    let count = input.rows(["previous", "next", "count"], |[previous, next, count]| {
        nonempty(previous)?;
        nonempty(next)?;
        let count = parse::<u32>(count)?;
        if count < 3 {
            return Err("bigram count must be at least 3".into());
        }
        let total = totals.entry(previous).or_default();
        *total = total.checked_add(count).ok_or("bigram total exceeds u32")?;
        pairs.push((previous, next, count));
        Ok(())
    })?;
    pairs.sort_unstable();
    if pairs
        .windows(2)
        .any(|rows| (rows[0].0, rows[0].1) == (rows[1].0, rows[1].1))
    {
        return Err(format!("{}: duplicate bigram", input.name));
    }
    pairs.sort_unstable_by_key(|&(previous, next, count)| (previous, Reverse(count), next));
    let mut tables = Tables::default();
    let mut index = Index::new();
    for (previous, next, count) in pairs {
        let key = tables.pool.intern(previous)?;
        let word = tables.pool.intern(next)?;
        index.push(key, [word, count, totals[previous]]);
    }
    tables.main = index.emit()?;
    tables.finish(
        kind,
        &[input],
        json!({"bigram_rows": count, "predecessors": totals.len()}),
    )
}

pub(super) fn japanese(input: &JapaneseInput<'_>) -> Result<Compiled, String> {
    let mut tables = Tables::default();
    let mut index = Index::new();
    let mut features = HashMap::<[u32; 3], u16>::new();
    let mut packed_person_names = false;
    let count = input.rows(
        |[
            surface,
            reading,
            pos,
            conjugation_type,
            conjugation_form,
            lemma,
            _,
        ],
         cost,
         rank_cost| {
            nonempty(surface)?;
            nonempty(reading)?;
            if reading.contains(JAPANESE_PERSON_PREFIX) {
                return Err("Japanese reading contains the reserved person-name prefix".into());
            }
            let reading = if pos == JAPANESE_PERSON_POS {
                packed_person_names = true;
                tables
                    .pool
                    .intern(format!("{JAPANESE_PERSON_PREFIX}{reading}"))?
            } else {
                tables.pool.intern(reading)?
            };
            let lemma = if lemma == surface {
                u32::MAX
            } else {
                tables.pool.intern(lemma)?
            };
            let surface = tables.pool.intern(surface)?;
            let fields = [
                tables.pool.intern(pos)?,
                tables.pool.intern(conjugation_type)?,
                tables.pool.intern(conjugation_form)?,
            ];
            let next_feature = features.len();
            let feature = match features.entry(fields) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let id = u16::try_from(next_feature)
                        .map_err(|_| "too many Japanese feature combinations")?;
                    append(&mut tables.auxiliary, fields);
                    *entry.insert(id)
                }
            };
            let tag_and_cost = u32::from(feature) | (u32::from(cost as u16) << 16);
            index.push(reading, [surface, lemma, tag_and_cost, rank_cost as u32]);
            Ok(())
        },
    )?;
    index.sort(&tables.pool);
    let mut loose = Index::new();
    let mut previous_reading = None;
    let mut alias = None;
    for (row, &(reading, _)) in index.0.iter().enumerate() {
        if previous_reading != Some(reading) {
            let kana = std::str::from_utf8(tables.pool.get(reading)).map_err(|e| e.to_string())?;
            let key = romaji::loose_key(kana);
            alias = if !kana.starts_with(JAPANESE_PERSON_PREFIX) && !key.is_empty() && key != kana {
                Some(tables.pool.intern(key)?)
            } else {
                None
            };
            previous_reading = Some(reading);
        }
        if let Some(key) = alias {
            loose.push(key, [reading, size(row)?]);
        }
    }
    loose.sort(&tables.pool);
    let loose_rows = loose.0.len();
    tables.main = index.emit()?;
    tables.secondary = loose.emit()?;
    tables.finish(
        Kind::Japanese,
        &input.sources(),
        json!({
            "rows": count, "loose_rows": loose_rows, "corpus_rank_cost": input.frequency.is_some(),
            "packed_person_names": packed_person_names,
        }),
    )
}

pub(super) struct JapaneseInput<'a> {
    lexicon: &'a Input,
    frequency: Option<&'a Input>,
    rank_costs: Vec<i32>,
}

impl<'a> JapaneseInput<'a> {
    pub fn new(lexicon: &'a Input, frequency: Option<&'a Input>) -> Result<Self, String> {
        let mut rank_costs = Vec::new();
        if let Some(frequency) = frequency {
            let mut lexicon_lines = lexicon.tsv.lines().skip(1);
            frequency.rows(
                [
                    "surface",
                    "reading",
                    "lemma",
                    "form_count",
                    "lemma_count",
                    "rank_cost",
                    "pos",
                    "conjugation_type",
                    "conjugation_form",
                    "sudachi_cost",
                ],
                |[
                    surface,
                    reading,
                    lemma,
                    _,
                    _,
                    rank_cost,
                    pos,
                    kind,
                    form,
                    cost,
                ]| {
                    let expected = [surface, reading, pos, kind, form, lemma, cost];
                    if !lexicon_lines
                        .next()
                        .is_some_and(|line| line.split('\t').eq(expected))
                    {
                        return Err(format!("row does not match {}", lexicon.name));
                    }
                    rank_costs.push(parse::<i32>(rank_cost)?);
                    Ok(())
                },
            )?;
            if lexicon_lines.next().is_some() {
                return Err(format!(
                    "{}: fewer rows than {}",
                    frequency.name, lexicon.name
                ));
            }
        }
        Ok(Self {
            lexicon,
            frequency,
            rank_costs,
        })
    }

    pub fn sources(&self) -> Vec<&'a Input> {
        std::iter::once(self.lexicon)
            .chain(self.frequency)
            .collect()
    }

    pub fn rows(
        &self,
        mut read: impl FnMut([&'a str; 7], i16, i32) -> Result<(), String>,
    ) -> Result<usize, String> {
        let mut rank_costs = self.rank_costs.iter().copied();
        self.lexicon.rows(
            [
                "surface",
                "reading",
                "pos",
                "conjugation_type",
                "conjugation_form",
                "lemma",
                "cost",
            ],
            |fields| {
                let cost = parse::<i16>(fields[6])?;
                // Offset the signed Sudachi cost so it never counts as corpus evidence.
                let rank_cost = rank_costs.next().unwrap_or(i32::from(cost) + 32_768);
                read(fields, cost, rank_cost)
            },
        )
    }
}

pub(super) fn kanji(input: &Input) -> Result<Compiled, String> {
    let mut tables = Tables::default();
    let mut index = Index::new();
    let mut unknown = BTreeMap::new();
    let mut empty = 0;
    let mut aliases = 0;
    let mut readings = Vec::new();
    let count = input.rows(
        ["kanji", "mandarin", "reading_source"],
        |[hanzi, pinyin, _]| {
            single_character(hanzi)?;
            readings.clear();
            for spelling in pinyin.split_ascii_whitespace() {
                match syllable_id(spelling, &mut aliases) {
                    Some(id) => readings.extend_from_slice(&id.raw().to_le_bytes()),
                    None => *unknown.entry(spelling).or_insert(0) += 1,
                }
            }
            empty += usize::from(readings.is_empty());
            index.push(tables.pool.intern(hanzi)?, [tables.pool.intern(&readings)?]);
            Ok(())
        },
    )?;
    index.sort(&tables.pool);
    tables.main = index.emit_inline()?;
    tables.finish(
        Kind::KanjiMandarin,
        &[input],
        json!({
            "rows": count, "empty_supported_readings": empty, "unknown_syllables": unknown,
            "alias_occurrences": aliases,
        }),
    )
}

pub(super) fn loanwords(unidic: Option<&Input>, wold: Option<&Input>) -> Result<Compiled, String> {
    let mut tables = Tables::default();
    let mut aliases = Index::new();
    let mut reverse = Index::new();
    let mut primary = HashSet::new();
    let mut wold_entries = Vec::new();
    let mut wold_languages = HashMap::new();
    let wold_rows = if let Some(input) = wold {
        input.rows(
            ["katakana", "language", "original", "wasei_eigo", "source"],
            |[kana, language, original, wasei, _]| {
                wold_entries.push([kana, "", original, "", "", language, wasei]);
                if !language.is_empty() && !original.is_empty() {
                    wold_languages
                        .entry((kana, original.to_lowercase()))
                        .or_insert(language);
                }
                Ok(())
            },
        )?
    } else {
        0
    };
    let mut supplemented = 0;
    let mut variant_count = 0;
    let mut filtered_variants = 0;
    let mut add_entry = |[kana, variants, original, note, pos, language, wasei]: [&str; 7]| {
        nonempty(kana)?;
        let id = size(tables.auxiliary.len() / 28)?;
        let kept: Vec<_> = variants
            .split('|')
            .filter(|v| !v.is_empty())
            .filter(|variant| {
                variant_count += 1;
                let valid = variant.chars().all(modern_kana);
                filtered_variants += usize::from(!valid);
                valid
            })
            .collect();
        let variants = kept.join("|");
        for field in [kana, &variants, original, note, pos, language, wasei] {
            append(&mut tables.auxiliary, [tables.pool.intern(field)?]);
        }

        let mut keys: BTreeSet<_> = kept.into_iter().map(romaji::loose_key).collect();
        if kana.chars().all(modern_kana) {
            keys.insert(romaji::loose_key(kana));
        }
        for key in keys.into_iter().filter(|key| !key.is_empty()) {
            aliases.push(tables.pool.intern(key)?, [id]);
        }
        if !original.is_empty() {
            reverse.push(tables.pool.intern(original.to_lowercase())?, [id]);
        }
        Ok(())
    };
    let unidic_rows = if let Some(input) = unidic {
        input.rows(
            [
                "katakana",
                "variants",
                "original",
                "original_note",
                "pos",
                "language",
                "wasei_eigo",
                "language_evidence",
            ],
            |[kana, variants, original, note, pos, language, wasei, _]| {
                let key = (kana, original.to_lowercase());
                let language = if matches!(language, "" | "eng?") {
                    wold_languages.get(&key).copied().unwrap_or(language)
                } else {
                    language
                };
                primary.insert(key);
                add_entry([kana, variants, original, note, pos, language, wasei])
            },
        )?
    } else {
        0
    };
    for entry @ [kana, _, original, ..] in wold_entries {
        if !primary.contains(&(kana, original.to_lowercase())) {
            add_entry(entry)?;
            supplemented += 1;
        }
    }
    aliases.sort(&tables.pool);
    reverse.sort(&tables.pool);
    tables.main = aliases.emit()?;
    tables.secondary = reverse.emit()?;
    let sources: Vec<_> = unidic.into_iter().chain(wold).collect();
    tables.finish(
        Kind::Loanwords,
        &sources,
        json!({
            "unidic_rows": unidic_rows, "wold_rows": wold_rows, "wold_added": supplemented,
            "variants": variant_count, "filtered_variants": filtered_variants,
        }),
    )
}

fn modern_kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヶ' | 'ー') && !matches!(c, 'ゐ' | 'ゑ' | 'ヰ' | 'ヱ')
}

pub(super) fn english(input: &Input, names: Option<&Input>) -> Result<Compiled, String> {
    let mut tables = Tables::default();
    let mut words = Index::new();
    let count = input.rows(["word", "frequency"], |[word, frequency]| {
        nonempty(word)?;
        if word.contains(ENGLISH_PERSON_SEPARATOR) {
            return Err("English word contains the reserved person-name separator".into());
        }
        words.push(tables.pool.intern(word)?, [parse::<u32>(frequency)?]);
        Ok(())
    })?;
    let mut statistics = json!({"rows": count});
    if let Some(names) = names {
        let count = names.rows(["keys", "name", "sitelinks"], |[keys, name, sitelinks]| {
            if keys.len() < 2 || !keys.bytes().all(|key| key.is_ascii_lowercase()) {
                return Err(format!("invalid English name keys {keys:?}"));
            }
            nonempty(name)?;
            let separator = ENGLISH_PERSON_SEPARATOR;
            if name.contains(separator) {
                return Err("English person name contains the reserved separator".into());
            }
            // Ordinary text searches cannot enter this part of the v1 index.
            let encoded = format!("{separator}{keys}{separator}{name}");
            words.push(tables.pool.intern(encoded)?, [parse::<u32>(sitelinks)?]);
            Ok(())
        })?;
        statistics["famous_people"] = json!(count);
        statistics["packed_person_names"] = json!(count > 0);
    }
    words.sort(&tables.pool);
    tables.main = words.emit_inline()?;
    tables.finish(
        Kind::English,
        &std::iter::once(input).chain(names).collect::<Vec<_>>(),
        statistics,
    )
}

pub(super) fn auxiliary(input: &Input) -> Result<Compiled, String> {
    single_index(
        Kind::Auxiliary,
        input,
        ["hanzi", "radical_number", "radical", "aux_code"],
        |[hanzi, _, _, code], tables| {
            single_character(hanzi)?;
            nonempty(code)?;
            Ok((tables.pool.intern(hanzi)?, tables.pool.intern(code)?))
        },
    )
}

fn single_index<const N: usize>(
    kind: Kind,
    input: &Input,
    header: [&str; N],
    mut entry: impl FnMut([&str; N], &mut Tables) -> Result<(u32, u32), String>,
) -> Result<Compiled, String> {
    let mut tables = Tables::default();
    let mut index = Index::new();
    let count = input.rows(header, |fields| {
        let (key, value) = entry(fields, &mut tables)?;
        index.push(key, [value]);
        Ok(())
    })?;
    index.sort(&tables.pool);
    tables.main = index.emit_inline()?;
    tables.finish(kind, &[input], json!({"rows": count}))
}

fn parse<T: std::str::FromStr>(field: &str) -> Result<T, String> {
    field
        .parse()
        .map_err(|_| format!("invalid number {field:?}"))
}

fn nonempty(field: &str) -> Result<(), String> {
    if field.is_empty() {
        Err("empty required field".into())
    } else {
        Ok(())
    }
}

fn single_character(field: &str) -> Result<(), String> {
    if field.chars().count() == 1 {
        Ok(())
    } else {
        Err(format!("expected one Unicode character, got {field:?}"))
    }
}

pub(super) fn syllable_id(spelling: &str, aliases: &mut usize) -> Option<SyllableId> {
    let standard = match spelling {
        "lue" => "lve",
        "nue" => "nve",
        _ => spelling,
    };
    *aliases += usize::from(standard != spelling);
    SyllableId::from_spelling(standard)
}
