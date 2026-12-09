use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    ops::Range,
    path::Path,
};

use fusion_core::{Engine, dictionary::Dictionary, pinyin::EdgeKind};
use serde::Serialize;

use crate::eval::path_error;

use super::{SCHEMES, settings};

pub(super) const FLORES: &str = "zh_sentences_flores";
pub(super) const TATOEBA: &str = "zh_sentences_tatoeba";

#[derive(Debug, Serialize)]
pub(super) struct Sentence {
    pub dataset: String,
    pub id: String,
    pub text: String,
    pub keys: [String; 3],
    #[serde(skip)]
    pub syllables: [Vec<String>; 3],
}

pub(super) fn text_span(text: &str, range: Range<usize>) -> &str {
    let offset = |position| {
        text.char_indices()
            .nth(position)
            .map_or(text.len(), |(i, _)| i)
    };
    &text[offset(range.start)..offset(range.end)]
}

impl Sentence {
    pub fn span_keys(&self, scheme: usize, range: Range<usize>) -> &str {
        let keys = &self.keys[scheme];
        let mut offset = 0;
        let spans: Vec<_> = self.syllables[scheme]
            .iter()
            .map(|part| {
                let start = offset;
                let end = start + part.len();
                offset = end + usize::from(keys.as_bytes().get(end) == Some(&b'\''));
                start..end
            })
            .collect();
        &keys[spans[range.start].start..spans[range.end - 1].end]
    }

    pub fn segment(&self, range: Range<usize>) -> Self {
        Self {
            dataset: self.dataset.clone(),
            id: self.id.clone(),
            text: text_span(&self.text, range.clone()).into(),
            keys: std::array::from_fn(|i| self.span_keys(i, range.clone()).into()),
            syllables: std::array::from_fn(|i| self.syllables[i][range.clone()].to_vec()),
        }
    }
}

pub(super) fn load(path: &Path, holdout: &str) -> Result<Vec<Sentence>, String> {
    let read = |path: &Path| fs::read_to_string(path).map_err(|err| path_error(path, err));
    let metadata_path = path.with_file_name("prepared.json");
    let metadata: serde_json::Value = serde_json::from_str(&read(&metadata_path)?)
        .map_err(|err| path_error(&metadata_path, err))?;
    if metadata["split"].as_str() != Some(holdout) {
        return Err(path_error(
            &metadata_path,
            "development and dictionary holdout IDs differ",
        ));
    }
    let mut rows = BTreeMap::new();
    for (index, line) in read(path)?.lines().enumerate() {
        let error = |message| path_error(path, format!("line {}: {message}", index + 1));
        let fields: Vec<_> = line.split('\t').collect();
        let [dataset, id, scheme, keys, expected] = fields[..] else {
            return Err(error("expected five development TSV fields"));
        };
        let valid_id = match dataset {
            FLORES => id.strip_prefix("flores-200:dev:"),
            TATOEBA => id.strip_prefix("tatoeba-cmn:"),
            _ => None,
        };
        if !valid_id.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            || !(4..=7).contains(&expected.chars().count())
            || !expected
                .chars()
                .all(|ch| matches!(ch, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'))
            || keys.is_empty()
            || keys.len() > fusion_session::MAX_KEYS
            || !keys
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b"';".contains(&b))
        {
            return Err(error("invalid development sentence"));
        }
        let mode = SCHEMES
            .iter()
            .position(|candidate| *candidate == scheme)
            .ok_or_else(|| error("invalid scheme"))?;
        let sentence = rows
            .entry((dataset.to_owned(), id.to_owned()))
            .or_insert_with(|| Sentence {
                dataset: dataset.into(),
                id: id.into(),
                text: expected.into(),
                keys: Default::default(),
                syllables: Default::default(),
            });
        if sentence.text != expected || !sentence.keys[mode].is_empty() {
            return Err(error("duplicate scheme or inconsistent target"));
        }
        sentence.keys[mode] = keys.into();
    }
    let mut sentences: Vec<_> = rows.into_values().collect();
    let counts = sentences.iter().fold([0; 2], |mut counts, row| {
        counts[usize::from(row.dataset == TATOEBA)] += 1;
        counts
    });
    if counts != [400, 100]
        || sentences
            .iter()
            .map(|row| &row.text)
            .collect::<BTreeSet<_>>()
            .len()
            != 500
    {
        return Err(path_error(
            path,
            "expected 400 distinct FLORES dev and 100 distinct Tatoeba dev sentences",
        ));
    }
    let engines = SCHEMES.map(|scheme| Engine::new(settings(scheme)));
    for sentence in &mut sentences {
        sentence.syllables = syllables(sentence, &engines)
            .map_err(|err| path_error(path, format!("{}: {err}", sentence.id)))?;
    }
    Ok(sentences)
}

/// Disambiguate full pinyin against both two-key encodings of the same reading.
fn syllables(
    sentence: &Sentence,
    engines: &[Engine<'_>; 3],
) -> Result<[Vec<String>; 3], &'static str> {
    let count = sentence.text.chars().count();
    let [full, xiaohe, weiruan] = &sentence.keys;
    if xiaohe.len() != count * 2 || weiruan.len() != count * 2 {
        return Err("expected two keys per shuangpin syllable");
    }
    let full_lattice = engines[0]
        .parse_pinyin(full)
        .map_err(|_| "cannot parse full pinyin")?;
    let mut full_parts = Vec::new();
    let mut offset = 0;
    for index in 0..count {
        let span = index * 2..index * 2 + 2;
        let xiaohe = engines[1]
            .parse_pinyin(&xiaohe[span.clone()])
            .map_err(|_| "cannot parse Xiaohe")?;
        let weiruan = engines[2]
            .parse_pinyin(&weiruan[span])
            .map_err(|_| "cannot parse Microsoft")?;
        let matches = |lattice: &fusion_core::pinyin::Lattice<'_>, syllable| {
            lattice.edges_from(0).iter().any(|edge| {
                edge.kind == EdgeKind::Exact && edge.end == 2 && edge.syllable == syllable
            })
        };
        let mut choices = full_lattice.edges_from(offset).iter().filter(|edge| {
            edge.kind == EdgeKind::Exact
                && matches(&xiaohe, edge.syllable)
                && matches(&weiruan, edge.syllable)
        });
        let edge = choices.next().ok_or("no matching full pinyin syllable")?;
        if choices.next().is_some() {
            return Err("ambiguous full pinyin syllable");
        }
        full_parts.push(full[offset..edge.end].to_owned());
        offset = full_lattice.next_offset(edge);
    }
    if offset != full.len() {
        return Err("incomplete full pinyin coverage");
    }
    let pairs = |keys: &str| {
        (0..count)
            .map(|i| keys[i * 2..i * 2 + 2].to_owned())
            .collect()
    };
    Ok([full_parts, pairs(xiaohe), pairs(weiruan)])
}

#[derive(Serialize)]
pub(super) struct Pair {
    pub a: usize,
    pub b: usize,
    pub shared_word: Option<String>,
}

// FNV-1a fixes the order independently of Rust's hash-map implementation.
pub(super) fn order(label: &str, id: &str) -> u64 {
    label
        .bytes()
        .chain([0])
        .chain(id.bytes())
        .fold(0xcbf29ce484222325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        })
}

pub(super) fn partition(
    rows: &[Sentence],
    dictionary: Dictionary<'_>,
) -> Result<Vec<Pair>, String> {
    let mut pairs = Vec::new();
    for dataset in [FLORES, TATOEBA] {
        let mut ids: Vec<_> = (0..rows.len())
            .filter(|&i| rows[i].dataset == dataset)
            .collect();
        ids.sort_by_key(|&i| (order("T37:pair", &rows[i].id), i));
        let mut words = BTreeMap::<_, Vec<_>>::new();
        for (position, &index) in ids.iter().enumerate() {
            let text = &rows[index].text;
            let boundaries: Vec<_> = text
                .char_indices()
                .map(|(offset, _)| offset)
                .chain([text.len()])
                .collect();
            let mut seen = BTreeSet::new();
            for (start, &first) in boundaries.iter().enumerate() {
                for &end in boundaries.iter().skip(start + 2) {
                    let word = &text[first..end];
                    if seen.insert(word)
                        && dictionary
                            .zh_word_id(word)
                            .map_err(|err| err.to_string())?
                            .is_some()
                    {
                        words.entry(word).or_default().push(position);
                    }
                }
            }
        }
        let mut edges = Vec::new();
        for (word, users) in words {
            for (position, &first) in users.iter().enumerate() {
                for &second in &users[position + 1..] {
                    edges.push((std::cmp::Reverse(word.chars().count()), first, second, word));
                }
            }
        }
        edges.sort_unstable();
        let mut used = vec![false; ids.len()];
        for (_, first, second, word) in edges {
            if !used[first] && !used[second] {
                used[first] = true;
                used[second] = true;
                pairs.push(Pair {
                    a: ids[first],
                    b: ids[second],
                    shared_word: Some(word.into()),
                });
            }
        }
        let remaining: Vec<_> = ids
            .into_iter()
            .zip(used)
            .filter_map(|(i, used)| (!used).then_some(i))
            .collect();
        for &[a, b] in remaining.as_chunks::<2>().0 {
            pairs.push(Pair {
                a,
                b,
                shared_word: None,
            });
        }
    }
    Ok(pairs)
}
