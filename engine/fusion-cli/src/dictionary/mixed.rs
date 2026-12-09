use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use fusion_core::{
    dictionary::{Kind, format::JAPANESE_PERSON_POS},
    pinyin::SyllableId,
    romaji::katakana_to_hiragana,
};
use serde_json::json;

use super::{
    Input,
    compile::{JapaneseInput, syllable_id},
    tables::{Compiled, Index, Tables},
};

const MAX_RARE_SURFACE_CHARS: usize = 3;
const MAX_ALIGNED_KANJI: usize = 3;
type Mandarin = HashMap<char, BTreeMap<u16, bool>>;
type KanjiReadings<'a> = HashMap<char, HashSet<&'a str>>;

pub(super) fn compile(
    lexicon: &JapaneseInput<'_>,
    kanji: &Input,
    rare: Option<&Input>,
) -> Result<Compiled, String> {
    let mut pronunciations = Mandarin::new();
    let mut aliases = 0;
    for (input, is_rare) in std::iter::once((kanji, false)).chain(rare.map(|input| (input, true))) {
        input.rows(
            ["kanji", "mandarin", "reading_source"],
            |[kanji, mandarin, _]| {
                let character = kanji.chars().next().ok_or("empty kanji")?;
                let readings = pronunciations.entry(character).or_default();
                for id in mandarin
                    .split_ascii_whitespace()
                    .filter_map(|reading| syllable_id(reading, &mut aliases))
                    .map(SyllableId::raw)
                {
                    readings.entry(id).or_insert(is_rare);
                }
                Ok(())
            },
        )?;
    }

    let mut words = BTreeMap::new();
    let mut kanji_readings = KanjiReadings::new();
    lexicon.rows(|[surface, reading, pos, ..], cost, rank_cost| {
        if pos == JAPANESE_PERSON_POS {
            return Ok(());
        }
        let mut kanji = surface.match_indices(is_kanji);
        if let Some((offset, written)) = kanji.next() {
            let next = kanji.next();
            if next.is_none()
                && let Some(span) = reading
                    .strip_prefix(&katakana_to_hiragana(&surface[..offset]))
                    .and_then(|tail| {
                        tail.strip_suffix(&katakana_to_hiragana(&surface[offset + written.len()..]))
                    })
                && !span.is_empty()
                && span.chars().all(is_kana)
            {
                kanji_readings
                    .entry(written.chars().next().expect("matched one kanji"))
                    .or_default()
                    .insert(span);
            }
            let aligned =
                next.is_some() && matches!(pos.split(',').next(), Some("動詞" | "形容詞"));
            let costs = (rank_cost, cost, aligned);
            let existing = words
                .entry(surface)
                .or_insert_with(BTreeMap::new)
                .entry(reading)
                .or_insert(costs);
            let best = (existing.0, existing.1).min((rank_cost, cost));
            *existing = (best.0, best.1, existing.2 || aligned);
        }
        Ok(())
    })?;

    let mut tables = Tables::default();
    let mut index = Index::new();
    let mut indexed_surfaces = 0;
    let mut indexed_words = 0;
    let mut unindexed_words = 0;
    let mut distinct_surface_keys = 0;
    let mut rare_entries = 0;
    let mut aligned_entries = 0;
    let mut missing = BTreeSet::new();
    for (surface, readings) in words {
        let written = katakana_to_hiragana(surface);
        let keys = keys_for(&written, &pronunciations, &mut missing).unwrap_or_default();
        let units = readings
            .values()
            .any(|costs| costs.2)
            .then(|| units(&written))
            .flatten();
        let mut surface_id = None;
        let mut surface_keys = BTreeSet::new();
        for (reading, (rank_cost, cost, aligned)) in readings {
            let extra = if aligned {
                units
                    .as_deref()
                    .and_then(|units| align(units, reading, &kanji_readings))
                    .map(|parts| aligned_keys(&parts, &pronunciations))
                    .unwrap_or_default()
            } else {
                BTreeSet::new()
            };
            if keys.is_empty() && extra.is_empty() {
                unindexed_words += 1;
                continue;
            }
            let surface_id = match surface_id {
                Some(id) => id,
                None => *surface_id.insert(tables.pool.intern(surface)?),
            };
            indexed_words += 1;
            let reading = tables.pool.intern(reading)?;
            for (key, flags) in keys
                .iter()
                .map(|(key, rare)| (key, u32::from(*rare)))
                .chain(extra.iter().map(|key| (key, 2)))
            {
                let key = tables.pool.intern(key)?;
                surface_keys.insert(key);
                rare_entries += usize::from(flags == 1);
                aligned_entries += usize::from(flags == 2);
                index.push(
                    key,
                    [
                        surface_id,
                        reading,
                        u32::from(cost as u16) | (flags << 16),
                        rank_cost as u32,
                    ],
                );
            }
        }
        if surface_id.is_none() {
            continue;
        }
        indexed_surfaces += 1;
        distinct_surface_keys += surface_keys.len();
    }
    let entries = index.0.len();
    index.sort(&tables.pool);
    tables.main = index.emit()?;
    let mut sources = lexicon.sources();
    sources.push(kanji);
    sources.extend(rare);
    tables.finish(
        Kind::JapaneseMixed,
        &sources,
        json!({
            "entries": entries,
            "rare_reading_entries": rare_entries,
            "aligned_reading_entries": aligned_entries,
            "indexed_surfaces": indexed_surfaces,
            "indexed_words": indexed_words,
            "distinct_surface_keys": distinct_surface_keys,
            "keys_per_surface": distinct_surface_keys as f64 / indexed_surfaces.max(1) as f64,
            "keys_per_word": entries as f64 / indexed_words.max(1) as f64,
            "unindexed_words": unindexed_words,
            "unsupported_characters": missing,
        }),
    )
}

#[derive(Clone, Copy)]
enum Unit<'a> {
    Kana(&'a str),
    Kanji { character: char, adjacent: bool },
}

fn units(surface: &str) -> Option<Vec<Unit<'_>>> {
    let count = surface.chars().filter(|&ch| is_kanji(ch)).count();
    if !(2..=MAX_ALIGNED_KANJI).contains(&count) {
        return None;
    }
    let mut result = Vec::new();
    let mut chars = surface.char_indices().peekable();
    let mut previous_kanji = false;
    while let Some((start, character)) = chars.next() {
        if is_kanji(character) {
            let adjacent = previous_kanji || chars.peek().is_some_and(|&(_, ch)| is_kanji(ch));
            result.push(Unit::Kanji {
                character,
                adjacent,
            });
            previous_kanji = true;
        } else if is_kana(character) {
            while chars.next_if(|&(_, ch)| is_kana(ch)).is_some() {}
            let end = chars.peek().map_or(surface.len(), |&(end, _)| end);
            result.push(Unit::Kana(&surface[start..end]));
            previous_kanji = false;
        } else {
            return None;
        }
    }
    Some(result)
}

type AlignedPart<'a> = (Option<char>, &'a str);

fn align<'a>(
    units: &[Unit<'_>],
    reading: &'a str,
    known: &KanjiReadings<'_>,
) -> Option<Vec<AlignedPart<'a>>> {
    fn search<'a>(
        units: &[Unit<'_>],
        reading: &'a str,
        known: &KanjiReadings<'_>,
        parts: &mut Vec<AlignedPart<'a>>,
        found: &mut Option<Vec<AlignedPart<'a>>>,
    ) -> bool {
        let Some((&unit, rest)) = units.split_first() else {
            if !reading.is_empty() {
                return true;
            }
            if found.is_some() {
                return false;
            }
            *found = Some(parts.clone());
            return true;
        };
        match unit {
            Unit::Kana(kana) => {
                if let Some(tail) = reading.strip_prefix(kana) {
                    parts.push((None, &reading[..kana.len()]));
                    let unique = search(rest, tail, known, parts, found);
                    parts.pop();
                    return unique;
                }
            }
            Unit::Kanji {
                character,
                adjacent,
            } => {
                // Okurigana fixes the boundary for an isolated kanji. Inside a
                // run of kanji, require readings attested by single-kanji words.
                for (end, ch) in reading
                    .char_indices()
                    .skip(1)
                    .chain([(reading.len(), '\0')])
                {
                    let (span, tail) = reading.split_at(end);
                    if span.is_empty()
                        || matches!(
                            ch,
                            'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'ゃ' | 'ゅ' | 'ょ' | 'ゎ'
                        )
                        || adjacent
                            && !known
                                .get(&character)
                                .is_some_and(|values| values.contains(span))
                    {
                        continue;
                    }
                    parts.push((Some(character), span));
                    let unique = search(rest, tail, known, parts, found);
                    parts.pop();
                    if !unique {
                        return false;
                    }
                }
            }
        }
        true
    }

    let mut found = None;
    (reading.chars().all(is_kana) && search(units, reading, known, &mut Vec::new(), &mut found))
        .then_some(found)
        .flatten()
}

fn aligned_keys(parts: &[AlignedPart<'_>], pronunciations: &Mandarin) -> BTreeSet<Vec<u8>> {
    let count = parts
        .iter()
        .filter(|(character, _)| character.is_some())
        .count();
    let mut result = BTreeSet::new();
    // The existing indexes already cover the all-Mandarin and all-romaji masks.
    for mask in 1..(1 << count) - 1 {
        let mut keys = vec![Vec::new()];
        let mut bit = 1;
        for &(character, kana) in parts {
            if let Some(character) = character {
                let mandarin = mask & bit != 0;
                bit <<= 1;
                if mandarin {
                    let Some(options) = pronunciations.get(&character) else {
                        keys.clear();
                        break;
                    };
                    keys = keys
                        .into_iter()
                        .flat_map(|prefix| {
                            options
                                .iter()
                                .filter(|(_, rare)| !**rare)
                                .map(move |(&id, _)| {
                                    let mut key = prefix.clone();
                                    key.push(0);
                                    key.extend(id.to_le_bytes());
                                    key
                                })
                        })
                        .collect();
                    continue;
                }
            }
            for key in &mut keys {
                key.extend_from_slice(kana.as_bytes());
            }
        }
        result.extend(keys);
    }
    result
}

fn is_kana(ch: char) -> bool {
    matches!(ch, 'ぁ'..='ゖ' | 'ー') && !matches!(ch, 'ゐ' | 'ゑ')
}

fn keys_for(
    surface: &str,
    pronunciations: &Mandarin,
    missing: &mut BTreeSet<char>,
) -> Option<Vec<(Vec<u8>, bool)>> {
    let rare_limit = match surface {
        // The supported qiang+jing spelling uses two rare Unihan readings.
        "創氏" => 2,
        _ => usize::from(surface.chars().count() <= MAX_RARE_SURFACE_CHARS),
    };
    let mut keys = vec![(Vec::new(), 0)];
    let mut previous_kanji = None;
    let mut valid = true;
    for character in surface.chars() {
        let kanji = if character == '々' {
            previous_kanji
        } else {
            is_kanji(character).then_some(character)
        };
        previous_kanji = kanji;
        if let Some(readings) = kanji
            .and_then(|c| pronunciations.get(&c))
            .filter(|ids| !ids.is_empty())
        {
            if !valid {
                continue;
            }
            let prefixes = std::mem::take(&mut keys);
            for (prefix, rare_count) in prefixes {
                for (&id, &is_rare) in readings {
                    let count = rare_count + usize::from(is_rare);
                    if count > rare_limit {
                        continue;
                    }
                    let mut key = prefix.clone();
                    key.push(0);
                    key.extend(id.to_le_bytes());
                    keys.push((key, count));
                }
            }
        } else if is_kana(character) {
            let mut utf8 = [0; 4];
            let kana = character.encode_utf8(&mut utf8);
            for (key, _) in &mut keys {
                key.extend_from_slice(kana.as_bytes());
            }
        } else {
            missing.insert(kanji.unwrap_or(character));
            valid = false;
            keys.clear();
        }
    }
    (valid && !keys.is_empty()).then(|| {
        keys.into_iter()
            .map(|(key, count)| (key, count != 0))
            .collect()
    })
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_rejects_ambiguous_or_unattested_boundaries() {
        let separated = units("差し込む").unwrap();
        let mut known = KanjiReadings::new();
        assert_eq!(
            align(&separated, "さしこむ", &known).unwrap(),
            [
                (Some('差'), "さ"),
                (None, "し"),
                (Some('込'), "こ"),
                (None, "む")
            ]
        );
        assert!(align(&separated, "さししこむ", &known).is_none());
        let adjacent = units("見逃す").unwrap();
        assert!(align(&adjacent, "みのがす", &known).is_none());
        known.insert('見', HashSet::from(["み"]));
        known.insert('逃', HashSet::from(["のが"]));
        assert_eq!(
            align(&adjacent, "みのがす", &known).unwrap(),
            [(Some('見'), "み"), (Some('逃'), "のが"), (None, "す")]
        );
        assert!(units("取り引き受け直す").is_none());
    }
}
