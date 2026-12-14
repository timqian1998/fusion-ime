//! Prune compiled tables while retaining the desktop file format and source scores.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs,
    path::Path,
};

use fusion_core::{
    Engine, Settings,
    dictionary::{
        Dictionary, DictionarySet, Kind,
        format::{
            self, CHINESE_PERSON_FLAG, CHINESE_PERSON_FLAGS, CHINESE_WHOLE_INPUT_FLAG,
            ENGLISH_PERSON_SEPARATOR,
        },
    },
};
use serde_json::{Value, json};

use super::{
    path_error,
    tables::{Index, Pool, Tables, append, size},
    verify_bytes,
};

const MAX_BYTES: usize = 22_000_000;
const MAX_FILE_BYTES: usize = 20_000_000;
const MAX_ZH_LEXICON_BYTES: usize = 12_000_000;
const ZH_WORDS: usize = 185_000;
const ZH_PEOPLE: usize = 25_000;
const ZH_WORD_MIN_COUNT: u32 = 2;
const WEB_ZH_MODEL_BYTES: usize = 5_150_000;
const WEB_ZH_MODEL_HEADER_RESERVE: usize = 32_000;
// The full pack uses the 王 + 菲 count (7) to rank 王菲 ahead of 王妃.
const ZH_LEGACY_MIN_COUNT: u32 = 7;
const ZH_COMMON: &str = include_str!("../../../../data/zh_common_words.tsv");
const PEOPLE: &str = "data/famous_people.tsv";
// This weak whole-input reading is in the full pack's first four for zhongguo.
const ZH_WHOLE_INPUT_KEEP: &[&str] = &["种果"];
const JA_ROWS: usize = 27_000;
const MIXED_ROWS: usize = 28_000;
const EN_ROWS: usize = 45_000;
// Keep common demo readings, including the lower-frequency spelling variants
// and loanword compounds that are displayed in the desktop's first four slots.
const JA_KEEP: &[&str] = &["津波", "津浪", "海嘯", "アルバイト所得", "アルバイト代"];
const MIXED_KEEP: &[&str] = &["咲く", "効く", "承り", "抛る", "繕う"];

pub fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    if matches!(args.as_slice(), [option] if option == "--help" || option == "-h") {
        println!(
            "Usage: fusion-cli web-dict FULL_DIR OUT_DIR [--people TSV]\n\nDefaults to data/famous_people.tsv in the source checkout."
        );
        return Ok(());
    }
    let (source, destination, people) = match args.as_slice() {
        [source, destination] => (
            source,
            destination,
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(PEOPLE),
        ),
        [source, destination, flag, people] if flag == "--people" => {
            (source, destination, people.into())
        }
        _ => return Err("expected FULL_DIR OUT_DIR [--people TSV]".into()),
    };
    build(Path::new(source), Path::new(destination), &people)
}

fn build(source: &Path, destination: &Path, people_path: &Path) -> Result<(), String> {
    // The input files stay untouched even if a caller selects the full pack as output.
    fs::create_dir_all(destination).map_err(|err| path_error(destination, err))?;
    let resolved = |path: &Path| path.canonicalize().map_err(|err| path_error(path, err));
    if resolved(source)? == resolved(destination)? {
        return Err("output directory must differ from the input pack".into());
    }

    let people = fs::read_to_string(people_path).map_err(|err| path_error(people_path, err))?;
    let people = person_records(&people).map_err(|err| path_error(people_path, err))?;
    let ChinesePack {
        files,
        removed_english,
    } = build_chinese(source, &people)?;
    let mut output = Vec::from(files);
    // After-commit prediction uses the optional Japanese/English models. It
    // is disabled by default, so these two files are unnecessary for the web.
    for kind in Kind::ALL
        .into_iter()
        .filter(|kind| !kind.is_optional() && !matches!(kind, Kind::Chinese | Kind::ChineseBigram))
    {
        let path = source.join(kind.file_name());
        let bytes = fs::read(&path).map_err(|err| path_error(&path, err))?;
        verify_bytes(&path, kind, &bytes)?;
        let sections = Sections::new(&bytes);
        let filtered = match kind {
            Kind::Japanese => sections.japanese()?,
            Kind::JapaneseMixed => sections.mixed()?,
            Kind::English => sections.english(&removed_english)?,
            _ => bytes,
        };
        output.push((kind, filtered));
    }
    for (kind, bytes) in &output {
        let limit = if *kind == Kind::Chinese {
            MAX_ZH_LEXICON_BYTES
        } else {
            MAX_FILE_BYTES
        };
        if bytes.len() > limit {
            return Err(format!(
                "{} exceeds the {limit} byte limit",
                kind.file_name()
            ));
        }
    }
    let total: usize = output.iter().map(|(_, bytes)| bytes.len()).sum();
    if total > MAX_BYTES {
        return Err(format!(
            "dictionary pack exceeds the {MAX_BYTES} byte limit: {total} bytes"
        ));
    }

    let mut entries = Vec::new();
    for (kind, bytes) in output {
        let path = destination.join(kind.file_name());
        let dict = verify_bytes(&path, kind, &bytes)?;
        fs::write(&path, &bytes).map_err(|err| path_error(&path, err))?;
        entries.push(json!({
            "kind": kind as u16, "file": kind.file_name(),
            "entries": dict.entry_count(), "bytes": bytes.len(),
        }));
    }
    println!("{}", json!(entries));
    Ok(())
}

type EnglishNames<'a> = HashSet<(&'a str, &'a str)>;

struct ChinesePack<'a> {
    files: [(Kind, Vec<u8>); 2],
    removed_english: EnglishNames<'a>,
}

fn build_chinese<'a>(
    source: &Path,
    people: &[PersonRecord<'a>],
) -> Result<ChinesePack<'a>, String> {
    let lex_path = source.join(Kind::Chinese.file_name());
    let bigram_path = source.join(Kind::ChineseBigram.file_name());
    let lex_bytes = fs::read(&lex_path).map_err(|err| path_error(&lex_path, err))?;
    let bigram_bytes = fs::read(&bigram_path).map_err(|err| path_error(&bigram_path, err))?;
    let lex = verify_bytes(&lex_path, Kind::Chinese, &lex_bytes)?;
    let bigram = verify_bytes(&bigram_path, Kind::ChineseBigram, &bigram_bytes)?;
    DictionarySet::new([lex, bigram]).map_err(|err| path_error(source, err))?;

    let priorities = person_priorities(people);
    let ChineseLexicon {
        bytes: lexicon,
        ids,
    } = Sections::new(&lex_bytes).chinese(
        lex.metadata().contains("\"packed_person_names\":true"),
        u16::from_le_bytes(lex_bytes[8..10].try_into().unwrap()) == 2,
        &priorities,
    )?;
    let removed_english = removed_english_names(people, lex, &ids)?;
    let lex = Dictionary::from_bytes(&lexicon).map_err(|err| path_error(&lex_path, err))?;
    let crc = lex.vocabulary_crc().expect("Chinese vocabulary");
    let model = Sections::new(&bigram_bytes).chinese_bigram(bigram, &ids, crc)?;
    let bigram = Dictionary::from_bytes(&model).map_err(|err| path_error(&bigram_path, err))?;
    DictionarySet::new([lex, bigram]).map_err(|err| path_error(source, err))?;
    Ok(ChinesePack {
        files: [(Kind::Chinese, lexicon), (Kind::ChineseBigram, model)],
        removed_english,
    })
}

struct PersonRecord<'a> {
    english: bool,
    name: &'a str,
    reading: &'a str,
    sitelinks: u32,
    qid: &'a str,
    source: &'a str,
}

fn person_records(people: &str) -> Result<Vec<PersonRecord<'_>>, String> {
    let mut lines = people.lines();
    if lines.next() != Some("language\tname\treading\tsitelinks\tqid\treading_source") {
        return Err("invalid famous-people header".into());
    }
    let mut records = Vec::new();
    for (index, line) in lines.enumerate() {
        if !line.starts_with("zh\t") && !line.starts_with("en\t") {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        let [language, name, reading, sitelinks, qid, source] = fields.as_slice() else {
            return Err(format!("invalid famous-people row {}", index + 2));
        };
        records.push(PersonRecord {
            english: *language == "en",
            name,
            reading,
            sitelinks: sitelinks
                .parse()
                .map_err(|_| format!("invalid sitelinks on row {}", index + 2))?,
            qid,
            source,
        });
    }
    Ok(records)
}

type PersonPriorities<'a> = HashMap<&'a [u8], (bool, u32)>;

fn compact_reading(reading: &str) -> String {
    reading.split_ascii_whitespace().collect()
}

fn person_priorities<'a>(people: &[PersonRecord<'a>]) -> PersonPriorities<'a> {
    let labels: HashSet<_> = people
        .iter()
        .filter(|person| person.english && matches!(person.source, "label" | "label:mul"))
        .map(|person| (person.qid, person.reading))
        .collect();
    let mut priorities = PersonPriorities::new();
    for person in people.iter().filter(|person| !person.english) {
        // The same full name used in both languages is evidence for a Mandarin
        // name, independent of the person's overall Wikidata popularity.
        let pinyin_label = labels.contains(&(person.qid, compact_reading(person.reading).as_str()));
        let rank = priorities.entry(person.name.as_bytes()).or_default();
        *rank = (*rank).max((pinyin_label, person.sitelinks));
    }
    priorities
}

#[derive(Default)]
struct ChineseCoverage {
    any_kept: bool,
    by_reading: HashMap<String, bool>,
}

fn removed_english_names<'a>(
    people: &[PersonRecord<'a>],
    source: Dictionary<'_>,
    ids: &[Option<u32>],
) -> Result<EnglishNames<'a>, String> {
    let english_ids: HashSet<_> = people
        .iter()
        .filter(|person| person.english)
        .map(|person| person.qid)
        .collect();
    let mut chinese = HashMap::<_, ChineseCoverage>::new();
    for person in people
        .iter()
        .filter(|person| !person.english && english_ids.contains(person.qid))
    {
        if let Some(id) = source
            .zh_word_id(person.name)
            .map_err(|err| err.to_string())?
        {
            let kept = remap(ids, id)?.is_some();
            let coverage = chinese.entry(person.qid).or_default();
            coverage.any_kept |= kept;
            *coverage
                .by_reading
                .entry(compact_reading(person.reading))
                .or_default() |= kept;
        }
    }
    let engine = Engine::new(Settings::default());
    let mut coverage = HashMap::<_, bool>::new();
    for person in people.iter().filter(|person| person.english) {
        let keep = chinese.get(person.qid).is_none_or(|chinese| {
            chinese
                .by_reading
                .get(person.reading)
                .copied()
                .unwrap_or(chinese.any_kept)
        });
        *coverage.entry((person.reading, person.name)).or_default() |= keep;
    }
    Ok(coverage
        .into_iter()
        .filter_map(|(name, keep)| (!keep && is_full_pinyin(&engine, name.0)).then_some(name))
        .collect())
}

fn is_full_pinyin(engine: &Engine<'_>, keys: &str) -> bool {
    keys.bytes().all(|key| key.is_ascii_lowercase())
        && engine.parse_pinyin(keys).is_ok_and(|lattice| {
            lattice
                .top_paths(1)
                .first()
                .is_some_and(|path| path.cost == 0)
        })
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ChineseWord {
    WholeInput,
    Person,
    Ordinary,
}

struct ChineseLexicon {
    bytes: Vec<u8>,
    ids: Vec<Option<u32>>,
}

fn chinese_row(row: &[u8; 8], legacy_flags: bool) -> (u32, u32) {
    let (id, score) = (word(row, 0), word(row, 4));
    if !legacy_flags {
        return (id, score);
    }
    // The old v2 lexicon stored flags in the high bits of the ID and score.
    const OLD_FLAG: u32 = 1 << 31;
    (
        id & !OLD_FLAG,
        (score & !(OLD_FLAG | CHINESE_PERSON_FLAGS))
            | (u32::from(score & OLD_FLAG != 0) * CHINESE_PERSON_FLAG)
            | (u32::from(id & OLD_FLAG != 0) * CHINESE_WHOLE_INPUT_FLAG),
    )
}

fn remap(ids: &[Option<u32>], old: u32) -> Result<Option<u32>, String> {
    ids.get(old as usize)
        .copied()
        .ok_or_else(|| format!("invalid Chinese word ID {old}"))
}

struct Sections<'a> {
    metadata: &'a [u8],
    pool: &'a [u8],
    keys: &'a [u8],
    rows: &'a [u8],
    alias_keys: &'a [u8],
    alias_rows: &'a [u8],
    aux: &'a [u8],
}

impl<'a> Sections<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        let [metadata, pool, keys, rows, alias_keys, alias_rows, aux] = std::array::from_fn(|i| {
            let offset = word(bytes, 24 + 8 * i) as usize;
            &bytes[offset..offset + word(bytes, 28 + 8 * i) as usize]
        });
        Self {
            metadata,
            pool,
            keys,
            rows,
            alias_keys,
            alias_rows,
            aux,
        }
    }

    fn metadata(&self, statistics: Value) -> Result<Vec<u8>, String> {
        serde_json::to_vec(&self.metadata_value(statistics)?).map_err(|err| err.to_string())
    }

    fn metadata_value(&self, statistics: Value) -> Result<Value, String> {
        let mut metadata: Value =
            serde_json::from_slice(self.metadata).map_err(|err| err.to_string())?;
        metadata["web_pruning"] = statistics;
        Ok(metadata)
    }

    fn value(&self, offset: u32) -> Result<&'a [u8], String> {
        let offset = offset as usize;
        let len = self
            .pool
            .get(offset..offset + 2)
            .ok_or("invalid pool offset")?;
        let len = u16::from_le_bytes(len.try_into().unwrap()) as usize;
        self.pool
            .get(offset + 2..offset + 2 + len)
            .ok_or_else(|| "invalid pool length".into())
    }

    fn groups(
        keys: &'a [u8],
        width: usize,
        row_count: usize,
    ) -> impl Iterator<Item = (&'a [u8], std::ops::Range<usize>)> {
        keys.chunks_exact(width).enumerate().map(move |(i, key)| {
            let start = word(key, 4) as usize;
            let end = keys
                .get((i + 1) * width..(i + 2) * width)
                .map_or(row_count, |next| word(next, 4) as usize);
            (key, start..end)
        })
    }

    fn select_chinese_words(
        &self,
        packed_flags: bool,
        legacy_flags: bool,
        priorities: &PersonPriorities<'_>,
    ) -> Result<(Vec<bool>, Value), String> {
        let mut ranks = vec![None; self.aux.len() / 4];
        let mut corpus_people = vec![false; ranks.len()];
        let rows = self.rows.as_chunks::<8>().0;
        let flags = packed_flags || legacy_flags;
        for row in rows {
            let (id, score) = chinese_row(row, legacy_flags);
            let rank = ranks
                .get_mut(id as usize)
                .ok_or("invalid Chinese word ID")?;
            let (kind, corpus_person) = match if flags {
                score & CHINESE_PERSON_FLAGS
            } else {
                0
            } {
                CHINESE_PERSON_FLAGS => (ChineseWord::Person, false),
                CHINESE_WHOLE_INPUT_FLAG => (ChineseWord::WholeInput, false),
                CHINESE_PERSON_FLAG => (ChineseWord::Ordinary, true),
                _ => (ChineseWord::Ordinary, false),
            };
            corpus_people[id as usize] |= corpus_person;
            let frequency = if flags {
                score & !CHINESE_PERSON_FLAGS
            } else {
                score
            };
            *rank = (*rank).max(Some((kind, frequency)));
        }

        let common: HashSet<_> = ZH_COMMON
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let word = fields.next()?;
                // Alias rows in the TSV instruct the full compiler to remove the alias.
                (fields.nth(1)? != "alias").then_some(word.as_bytes())
            })
            .collect();
        let mut ordinary = Vec::new();
        let mut people = Vec::new();
        let mut kept = vec![false; ranks.len()];
        let mut common_count = 0;
        let mut whole_input_count = 0;
        for (id, (&offset, rank)) in self.aux.as_chunks::<4>().0.iter().zip(ranks).enumerate() {
            let Some((kind, frequency)) = rank else {
                continue;
            };
            let surface = self.value(u32::from_le_bytes(offset))?;
            if common.contains(surface) {
                kept[id] = true;
                common_count += 1;
                continue;
            }
            match kind {
                ChineseWord::Ordinary => ordinary.push((Reverse(frequency), id)),
                ChineseWord::Person => {
                    let priority = priorities.get(surface).copied().unwrap_or_default();
                    people.push((Reverse(priority), Reverse(frequency), id));
                }
                ChineseWord::WholeInput
                    if ZH_WHOLE_INPUT_KEEP
                        .iter()
                        .any(|word| word.as_bytes() == surface) =>
                {
                    kept[id] = true;
                    whole_input_count += 1;
                }
                ChineseWord::WholeInput => {}
            }
        }
        ordinary.sort_unstable();
        people.sort_unstable();
        let ordinary_count = ordinary.len().min(ZH_WORDS);
        let person_count = people.len().min(ZH_PEOPLE);
        for id in ordinary
            .into_iter()
            .take(ordinary_count)
            .map(|(_, id)| id)
            .chain(people.into_iter().take(person_count).map(|(_, _, id)| id))
        {
            kept[id] = true;
        }

        let statistics = json!({
            "vocabulary_words": common_count + ordinary_count + person_count + whole_input_count,
            "common_words": common_count,
            "frequency_words": ordinary_count,
            "person_names": person_count,
            "corpus_person_names": kept.iter().zip(corpus_people).filter(|&(&keep, person)| keep && person).count(),
            "whole_input_words": whole_input_count,
        });
        Ok((kept, statistics))
    }

    fn chinese(
        &self,
        packed_flags: bool,
        legacy_flags: bool,
        priorities: &PersonPriorities<'_>,
    ) -> Result<ChineseLexicon, String> {
        let (kept, statistics) =
            self.select_chinese_words(packed_flags, legacy_flags, priorities)?;
        let mut tables = Tables::default();
        let mut vocabulary = Pool::default();
        let mut ids = vec![None; kept.len()];
        for (id, offset) in self.aux.as_chunks::<4>().0.iter().enumerate() {
            if kept[id] {
                let surface = self.value(u32::from_le_bytes(*offset))?;
                ids[id] = Some(size(tables.auxiliary.len() / 4)?);
                vocabulary.intern(surface)?;
                append(&mut tables.auxiliary, [tables.pool.intern(surface)?]);
            }
        }
        tables.vocabulary_crc = vocabulary.crc();

        let mut index = Index::new();
        let rows = self.rows.as_chunks::<8>().0;
        let mut row_ids = vec![None; rows.len()];
        for (key, range) in Self::groups(self.keys, 8, rows.len()) {
            let start = range.start;
            for (i, row) in rows
                .get(range)
                .ok_or("invalid Chinese reading range")?
                .iter()
                .enumerate()
            {
                let (old, score) = chinese_row(row, legacy_flags);
                if let Some(id) = ids[old as usize] {
                    let reading = tables.pool.intern(self.value(word(key, 0))?)?;
                    row_ids[start + i] = Some(size(index.0.len())?);
                    index.push(reading, [id, score]);
                }
            }
        }
        let mut aliases = Index::new();
        let alias_rows = self.alias_rows.as_chunks::<8>().0;
        for (key, range) in Self::groups(self.alias_keys, 8, alias_rows.len()) {
            for row in alias_rows
                .get(range)
                .ok_or("invalid Chinese initials range")?
            {
                let old = word(row, 0) as usize;
                if let Some(id) = *row_ids.get(old).ok_or("invalid Chinese initials row ID")? {
                    let initials = tables.pool.intern(self.value(word(key, 0))?)?;
                    let reading = tables.pool.intern(self.value(word(row, 4))?)?;
                    aliases.push(initials, [id, reading]);
                }
            }
        }
        tables.main = index.emit()?;
        tables.secondary = aliases.emit()?;
        let mut metadata = self.metadata_value(statistics)?;
        if legacy_flags {
            metadata["statistics"]["packed_person_names"] = json!(true);
        }
        let metadata = serde_json::to_vec(&metadata).map_err(|err| err.to_string())?;
        Ok(ChineseLexicon {
            bytes: tables.encode(Kind::Chinese, &metadata, false)?.bytes,
            ids,
        })
    }

    fn chinese_bigram(
        &self,
        dict: Dictionary<'_>,
        ids: &[Option<u32>],
        crc: u32,
    ) -> Result<Vec<u8>, String> {
        let mut contexts = Vec::new();
        let mut pairs = Vec::new();
        let mut legacy = Vec::new();
        let legacy_source = if dict.is_legacy_chinese_bigram() {
            self.rows
        } else {
            self.alias_rows
        };
        for pair in legacy_source.as_chunks::<12>().0.iter() {
            let (previous, next, count) = (word(pair, 0), word(pair, 4), word(pair, 8));
            if count >= ZH_LEGACY_MIN_COUNT
                && let (Some(previous), Some(next)) = (remap(ids, previous)?, remap(ids, next)?)
            {
                append(&mut legacy, [previous, next, count]);
            }
        }
        if dict.is_legacy_chinese_bigram() {
            let metadata = self.metadata(json!({"legacy_min_count": ZH_LEGACY_MIN_COUNT}))?;
            return format::encode(
                Kind::ChineseBigram,
                crc,
                [&metadata, &[], &[], &legacy, &[], &[], &[]],
            )
            .map_err(|err| err.to_string());
        }
        let mut retained = Vec::new();
        for (context, range) in Self::groups(self.keys, 12, self.rows.len() / 8) {
            let Some(previous) = remap(ids, word(context, 0))? else {
                continue;
            };
            for index in range {
                let row = self
                    .rows
                    .get(index * 8..index * 8 + 8)
                    .ok_or("invalid bigram row")?;
                let count = word(row, 4);
                if count >= ZH_WORD_MIN_COUNT
                    && let Some(next) = remap(ids, word(row, 0))?
                {
                    retained.push([previous, next, count]);
                }
            }
        }
        let mut unigrams = vec![0; 4];
        let mut tokens = 0u32;
        // The first source value is the total. Keep retained counts in their
        // original order and recompute the denominator over the new vocabulary.
        for (id, count) in ids.iter().zip(self.aux.as_chunks::<4>().0.iter().skip(1)) {
            if id.is_some() {
                tokens = tokens
                    .checked_add(u32::from_le_bytes(*count))
                    .ok_or("unigram total exceeds u32")?;
                unigrams.extend_from_slice(count);
            }
        }
        if tokens == 0 {
            return Err("pruned Chinese word model has no unigram counts".into());
        }
        unigrams[..4].copy_from_slice(&tokens.to_le_bytes());
        let context_bytes = retained.chunk_by(|a, b| a[0] == b[0]).count() * 12;
        let pair_limit = WEB_ZH_MODEL_BYTES
            .checked_sub(
                WEB_ZH_MODEL_HEADER_RESERVE + legacy.len() + unigrams.len() + context_bytes,
            )
            .ok_or("Chinese web model exceeds its budget before adding word pairs")?
            / 8;
        if retained.len() > pair_limit {
            retained.select_nth_unstable_by_key(pair_limit, |&[from, to, count]| {
                (Reverse(count), from, to)
            });
            retained.truncate(pair_limit);
            retained.sort_unstable_by_key(|&[from, to, _]| (from, to));
        }
        for group in retained.chunk_by(|a, b| a[0] == b[0]) {
            let start = pairs.len() / 8;
            let mut total = 0u32;
            for &[_, next, count] in group {
                append(&mut pairs, [next, count]);
                total = total.checked_add(count).ok_or("bigram total exceeds u32")?;
            }
            append(&mut contexts, [group[0][0], size(start)?, total]);
        }
        let metadata = self.metadata(json!({
            "word_min_count": ZH_WORD_MIN_COUNT, "legacy_min_count": ZH_LEGACY_MIN_COUNT,
            "word_bigrams": pairs.len() / 8, "unigram_tokens": tokens,
        }))?;
        format::encode_chinese_word_model(
            crc,
            [&metadata, &[], &contexts, &pairs, &[], &legacy, &unigrams],
        )
        .map_err(|err| err.to_string())
    }

    fn japanese(&self) -> Result<Vec<u8>, String> {
        let mut tables = Tables::default();
        let mut index = Index::new();
        let mut aliases = Index::new();
        let mut remapped = vec![None; self.rows.len() / 16];
        let kept = keep_rows(
            self.rows.as_chunks::<16>().0,
            JA_ROWS,
            |row| (false, word(row, 12) as i32, (word(row, 8) >> 16) as i16),
            |row| self.is_pinned(row, JA_KEEP),
        )?;

        for (key, range) in Self::groups(self.keys, 8, remapped.len()) {
            for i in range.filter(|&i| kept.get(i).copied().unwrap_or(false)) {
                let row = &self.rows[i * 16..i * 16 + 16];
                let reading = tables.pool.intern(self.value(word(key, 0))?)?;
                let surface = tables.pool.intern(self.value(word(row, 0))?)?;
                let original_lemma = word(row, 4);
                let lemma = if original_lemma == u32::MAX {
                    u32::MAX
                } else {
                    tables.pool.intern(self.value(original_lemma)?)?
                };
                remapped[i] = Some(size(index.0.len())?);
                index.push(reading, [surface, lemma, word(row, 8), word(row, 12)]);
            }
        }
        for (key, range) in Self::groups(self.alias_keys, 8, self.alias_rows.len() / 8) {
            for i in range {
                let row = self
                    .alias_rows
                    .get(i * 8..i * 8 + 8)
                    .ok_or("invalid alias row")?;
                if let Some(&Some(new_id)) = remapped.get(word(row, 4) as usize) {
                    let alias = tables.pool.intern(self.value(word(key, 0))?)?;
                    let reading = tables.pool.intern(self.value(word(row, 0))?)?;
                    aliases.push(alias, [reading, new_id]);
                }
            }
        }
        // Preserve Japanese feature IDs and remap their string offsets.
        for offset in self.aux.as_chunks::<4>().0 {
            append(
                &mut tables.auxiliary,
                [tables.pool.intern(self.value(word(offset, 0))?)?],
            );
        }
        tables.main = index.emit()?;
        tables.secondary = aliases.emit()?;
        self.encode(
            Kind::Japanese,
            tables,
            json!({"frequency_rows": JA_ROWS, "kept_spellings": JA_KEEP}),
        )
    }

    fn mixed(&self) -> Result<Vec<u8>, String> {
        let mut tables = Tables::default();
        let mut index = Index::new();
        let kept = keep_rows(
            self.rows.as_chunks::<16>().0,
            MIXED_ROWS,
            |row| {
                let flags = word(row, 8);
                (flags & (1 << 16) != 0, word(row, 12) as i32, flags as i16)
            },
            |row| self.is_pinned(row, MIXED_KEEP),
        )?;
        for (key, range) in Self::groups(self.keys, 8, kept.len()) {
            for i in range.filter(|&i| kept.get(i).copied().unwrap_or(false)) {
                let row = &self.rows[i * 16..i * 16 + 16];
                let key = tables.pool.intern(self.value(word(key, 0))?)?;
                let surface = tables.pool.intern(self.value(word(row, 0))?)?;
                let reading = tables.pool.intern(self.value(word(row, 4))?)?;
                index.push(key, [surface, reading, word(row, 8), word(row, 12)]);
            }
        }
        tables.main = index.emit()?;
        self.encode(
            Kind::JapaneseMixed,
            tables,
            json!({"frequency_rows": MIXED_ROWS, "kept_spellings": MIXED_KEEP}),
        )
    }

    fn english(&self, removed_names: &EnglishNames<'_>) -> Result<Vec<u8>, String> {
        let mut removed_count = 0;
        let mut rows = Vec::new();
        for (i, row) in self.keys.as_chunks::<8>().0.iter().enumerate() {
            let key = self.value(word(row, 0))?;
            if let Some(encoded) = key.strip_prefix(&[ENGLISH_PERSON_SEPARATOR as u8]) {
                let (reading, name) = std::str::from_utf8(encoded)
                    .ok()
                    .and_then(|encoded| encoded.split_once(ENGLISH_PERSON_SEPARATOR))
                    .ok_or("invalid English person name")?;
                if removed_names.contains(&(reading, name)) {
                    removed_count += 1;
                    continue;
                }
            }
            rows.push((i, key, word(row, 4)));
        }
        rows.sort_unstable_by_key(|&(i, _, frequency)| (Reverse(frequency), i));
        rows.truncate(EN_ROWS);
        rows.sort_unstable_by_key(|&(i, _, _)| i);
        let mut tables = Tables::default();
        let mut index = Index::new();
        for (_, key, frequency) in rows {
            index.push(tables.pool.intern(key)?, [frequency]);
        }
        tables.main = index.emit_inline()?;
        self.encode(
            Kind::English,
            tables,
            json!({"frequency_rows": EN_ROWS, "removed_pinyin_names": removed_count}),
        )
    }

    fn is_pinned(&self, row: &[u8], spellings: &[&str]) -> Result<bool, String> {
        let surface = self.value(word(row, 0))?;
        Ok(spellings.iter().any(|word| surface == word.as_bytes()))
    }

    fn encode(&self, kind: Kind, tables: Tables, statistics: Value) -> Result<Vec<u8>, String> {
        let metadata = self.metadata(statistics)?;
        Ok(tables.encode(kind, &metadata, false)?.bytes)
    }
}

fn keep_rows(
    rows: &[[u8; 16]],
    limit: usize,
    priority: impl Fn(&[u8]) -> (bool, i32, i16),
    pinned: impl Fn(&[u8]) -> Result<bool, String>,
) -> Result<Vec<bool>, String> {
    let mut kept = vec![false; rows.len()];
    let mut ranking = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        ranking.push((priority(row), i));
        kept[i] = pinned(row)?;
    }
    if ranking.len() > limit {
        ranking.select_nth_unstable(limit);
    }
    for (_, i) in ranking.into_iter().take(limit) {
        kept[i] = true;
    }
    Ok(kept)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use fusion_core::pinyin::SyllableId;

    use super::{
        super::{Input, compile},
        *,
    };

    fn input(name: &'static str, tsv: &str) -> Input {
        Input {
            name,
            tsv: tsv.to_owned(),
            summary: json!({}),
        }
    }

    #[test]
    fn corpus_people_use_the_word_quota_and_cut_pinyin_removes_only_the_linked_name() {
        let people = person_records(concat!(
            "language\tname\treading\tsitelinks\tqid\treading_source\n",
            "zh\t张三\tzhang san\t21\tQ1\tkMandarin\n",
            "zh\t张参\tzhang can\t21\tQ1\tkMandarin\n",
            "zh\t李四\tli si\t99\tQ2\tkMandarin\n",
            "en\tZhang San\tzhangsan\t21\tQ1\tlabel\n",
            "en\tZhang Can\tzhangcan\t21\tQ1\tlabel\n",
            "en\tJames\tjames\t21\tQ1\tlabel\n",
            "en\tJosh\tjosh\t99\tQ2\tlabel\n",
            "en\tOther Zhang\tzhangsan\t100\tQ3\tlabel\n",
        ))
        .unwrap();
        let priorities = person_priorities(&people);
        assert!(priorities["张三".as_bytes()] > priorities["李四".as_bytes()]);
        let lexicon = input(
            "lexicon",
            concat!(
                "word\tpinyin\tfrequency\tsource\n",
                "张三\tzhang san\t0.02\twikidata-famous-people\n",
                "张参\tzhang can\t0.01\taosp+wikidata-famous-people\n",
                "李四\tli si\t0.02\twikidata-famous-people\n",
                "家\tjia\t0.02\taosp\n",
            ),
        );
        let bigrams = input("bigrams", "previous\tnext\tcount\n家\t家\t8\n");
        let [original, _] = compile::chinese(&lexicon, &bigrams).unwrap();
        let full = Dictionary::from_bytes_verified(&original.bytes).unwrap();
        let sections = Sections::new(&original.bytes);
        let (_, stats) = sections
            .select_chinese_words(true, false, &priorities)
            .unwrap();
        assert_eq!(stats["frequency_words"], 2);
        assert_eq!(stats["corpus_person_names"], 1);
        assert_eq!(stats["person_names"], 2);

        let mut pruned = sections.chinese(true, false, &priorities).unwrap();
        for name in ["张三", "李四"] {
            let id = full.zh_word_id(name).unwrap().unwrap();
            pruned.ids[id as usize] = None;
        }
        let removed = removed_english_names(&people, full, &pruned.ids).unwrap();
        assert_eq!(removed, HashSet::from([("zhangsan", "Zhang San")]));
        let plain = input("words", "word\tfrequency\nzhangsan\t32\n");
        let names = input(
            "names",
            concat!(
                "keys\tname\tsitelinks\n",
                "zhangsan\tZhang San\t21\n",
                "zhangcan\tZhang Can\t21\n",
                "james\tJames\t21\n",
                "josh\tJosh\t99\n",
                "zhangsan\tOther Zhang\t100\n",
            ),
        );
        let full_english = compile::english(&plain, Some(&names)).unwrap();
        let english = Sections::new(&full_english.bytes)
            .english(&removed)
            .unwrap();
        let english = Sections::new(&english);
        let keys: Vec<_> = english
            .keys
            .as_chunks::<8>()
            .0
            .iter()
            .map(|row| std::str::from_utf8(english.value(word(row, 0)).unwrap()).unwrap())
            .collect();
        assert_eq!(
            keys,
            [
                "\0james\0James",
                "\0josh\0Josh",
                "\0zhangcan\0Zhang Can",
                "\0zhangsan\0Other Zhang",
                "zhangsan",
            ]
        );
    }

    #[test]
    fn chinese_pruning_remaps_readings_aliases_and_model_together() {
        let lexicon = input(
            "lexicon",
            concat!(
                "word\tpinyin\tfrequency\tsource\n",
                "丙\tbing\t0.02\ttest\n",
                "乙\tyi\t0.02\ttest;whole-input-only\n",
                "彳亍\tchi chu\t0.00000001\ttest;whole-input-only\n",
                "甲\tjia\t0.02\ttest\n",
                "甲\tga\t0.01\ttest\n",
            ),
        );
        let header = "previous\tnext\tcount\n";
        let legacy = input(
            "legacy",
            &format!("{header}丙\t乙\t30\n丙\t甲\t12\n丙\t彳亍\t7\n乙\t甲\t20\n甲\t丙\t6\n"),
        );
        let model = input(
            "model",
            &format!(
                concat!(
                    "{}\t丙\t100\n\t乙\t70\n\t彳亍\t30\n\t甲\t60\n",
                    "丙\t乙\t9\n丙\t彳亍\t1\n丙\t甲\t4\n乙\t甲\t9\n甲\t丙\t2\n",
                ),
                header
            ),
        );
        let [original_lex, original_model] =
            compile::chinese_with_model(&lexicon, &legacy, Some(&model)).unwrap();
        let old_model = Dictionary::from_bytes_verified(&original_model.bytes).unwrap();
        let lex = Sections::new(&original_lex.bytes)
            .chinese(true, false, &HashMap::new())
            .unwrap();
        assert_eq!(lex.ids, [Some(0), None, Some(1), Some(2)]);
        let dict = Dictionary::from_bytes_verified(&lex.bytes).unwrap();
        assert_eq!(dict.zh_word_id("乙").unwrap(), None);
        assert_eq!(dict.zh_word_id("彳亍").unwrap(), Some(1));
        for reading in ["jia", "ga"] {
            let syllable = SyllableId::from_spelling(reading).unwrap();
            let hit = dict.zh_exact(&[syllable]).unwrap().next().unwrap().unwrap();
            assert_eq!((hit.id, hit.word), (2, "甲"));
            let initial = &reading[..1];
            assert!(
                dict.zh_initials(&[initial], false)
                    .unwrap()
                    .any(|hit| hit.unwrap().id == 2)
            );
        }

        let new_model = Sections::new(&original_model.bytes)
            .chinese_bigram(old_model, &lex.ids, dict.vocabulary_crc().unwrap())
            .unwrap();
        let new_view = Dictionary::from_bytes_verified(&new_model).unwrap();
        assert!(DictionarySet::new([dict, old_model]).is_err());
        assert!(DictionarySet::new([dict, new_view]).is_ok());
        let sections = Sections::new(&new_model);
        let parse = |bytes: &[u8]| {
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes)
                .collect::<Vec<_>>()
        };
        assert_eq!(parse(sections.keys), [0, 0, 4, 2, 1, 2]);
        assert_eq!(parse(sections.rows), [2, 4, 0, 2]);
        assert_eq!(parse(sections.alias_rows), [0, 1, 7, 0, 2, 12]);
        assert_eq!(parse(sections.aux), [190, 100, 30, 60]);
    }
}
