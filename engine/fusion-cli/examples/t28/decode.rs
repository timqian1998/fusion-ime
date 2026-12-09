use std::collections::{HashMap, HashSet};

use fusion_core::{
    Engine,
    dictionary::{Dictionary, Error},
    pinyin::{EdgeKind, SyllableId},
};
use serde::Serialize;

use crate::model::{Config, EMPTY, Model};

include!("../../../../data/han_variants.rs");

const BEAM: usize = 12;
const RESULTS: usize = 5;

#[derive(Clone, Copy)]
struct Word<'a> {
    end: usize,
    id: u32,
    text: &'a str,
    first: Option<u32>,
    last: Option<u32>,
    frequency: f32,
    log_frequency: f32,
}

pub struct Graph<'a>(Vec<Vec<Word<'a>>>);

fn traditional(ch: char) -> bool {
    HAN_VARIANTS
        .binary_search_by_key(&ch, |row| row.0)
        .is_ok_and(|index| HAN_VARIANTS[index].2)
}

impl<'a> Graph<'a> {
    pub fn new(
        keys: &str,
        engine: &Engine<'_>,
        lexicon: Dictionary<'a>,
        longest: usize,
    ) -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let lattice = engine.parse_pinyin(keys)?;
        let end = keys.len();
        let mut shortest = vec![usize::MAX; end + 1];
        let mut exact = vec![vec![]; end + 1];
        shortest[end] = 0;
        for start in (0..end).rev() {
            for edge in lattice.edges_from(start) {
                let next = lattice.next_offset(edge);
                if edge.kind == EdgeKind::Exact
                    && edge.auxiliary.is_none()
                    && shortest[next] != usize::MAX
                    && let Some(syllable) = SyllableId::from_spelling(edge.syllable)
                {
                    shortest[start] = shortest[start].min(shortest[next] + 1);
                    exact[start].push((next, syllable));
                }
            }
        }
        if !(4..=7).contains(&shortest[0]) {
            return Ok(None);
        }
        let mut matches = vec![vec![]; end + 1];
        let mut characters = HashMap::new();
        let mut reachable = vec![false; end + 1];
        reachable[0] = true;
        for start in 0..end {
            if !reachable[start] {
                continue;
            }
            let mut seen = HashSet::new();
            walk_readings(
                &exact,
                start,
                &mut Vec::new(),
                longest,
                &mut |next, reading| {
                    for word in lexicon.zh_exact(reading)? {
                        let word = word?;
                        if word.word.chars().any(traditional)
                            || !seen.insert((next, word.id, word.frequency.to_bits()))
                        {
                            continue;
                        }
                        let mut id = |ch: char| {
                            *characters.entry(ch).or_insert_with(|| {
                                let mut buffer = [0; 4];
                                lexicon
                                    .zh_word_id(ch.encode_utf8(&mut buffer))
                                    .ok()
                                    .flatten()
                            })
                        };
                        matches[start].push(Word {
                            end: next,
                            id: word.id,
                            text: word.word,
                            first: word.word.chars().next().and_then(&mut id),
                            last: word.word.chars().next_back().and_then(&mut id),
                            frequency: word.frequency,
                            log_frequency: word.frequency.max(f32::MIN_POSITIVE).ln(),
                        });
                        reachable[next] = true;
                    }
                    Ok(())
                },
            )?;
            if start == 0 && reachable[end] {
                // Full dictionary entries retain the normal engine's result.
                return Ok(None);
            }
        }
        Ok(reachable[end].then_some(Self(matches)))
    }

    pub fn search(&self, model: &Model, config: &Config, target: Option<&str>) -> Vec<Hypothesis> {
        let end = self.0.len() - 1;
        let mut chart = vec![vec![]; self.0.len()];
        chart[0].push(Hypothesis::default());
        for (start, words) in self.0[..end].iter().enumerate() {
            let mut active = std::mem::take(&mut chart[start]);
            if target.is_none() {
                prune(&mut active, false, config);
            }
            for previous in active {
                for word in words {
                    if target.is_some_and(|s| !s[previous.text.len()..].starts_with(word.text)) {
                        continue;
                    }
                    let history_start = if previous.words[1] == EMPTY {
                        2
                    } else if previous.words[0] == EMPTY || config.order == 2 {
                        1
                    } else {
                        0
                    };
                    let word_delta = model.word_lift(
                        &previous.words[history_start..],
                        previous.last.zip(word.first),
                        word.id,
                        word.frequency,
                    );
                    let mut window = previous.window;
                    let char_delta = model.character_lift(&mut window, word.text);
                    let score = previous.score + word.log_frequency - config.word_cost
                        + config.word_weight * word_delta
                        + config.char_weight * char_delta;
                    let next = &mut chart[word.end];
                    let mut text = previous.text.clone();
                    text.push_str(word.text);
                    let mut segments = previous.segments.clone();
                    segments.push(word.text.chars().count());
                    next.push(Hypothesis {
                        text,
                        score,
                        segments,
                        last: word.last,
                        words: [previous.words[1], word.id],
                        window,
                        low_frequency: previous.low_frequency || word.frequency < 0.00001,
                    });
                    if target.is_none() && next.len() >= BEAM * 8 {
                        prune(next, word.end == end, config);
                    }
                }
            }
        }
        let mut result = chart.pop().unwrap();
        if let Some(target) = target {
            result.retain(|path| path.text == target);
        }
        prune(&mut result, true, config);
        result
    }
}

fn walk_readings(
    exact: &[Vec<(usize, SyllableId)>],
    start: usize,
    reading: &mut Vec<SyllableId>,
    longest: usize,
    collect: &mut impl FnMut(usize, &[SyllableId]) -> Result<(), Error>,
) -> Result<(), Error> {
    if reading.len() < longest {
        for &(end, syllable) in &exact[start] {
            reading.push(syllable);
            collect(end, reading)?;
            walk_readings(exact, end, reading, longest, collect)?;
            reading.pop();
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct Hypothesis {
    pub text: String,
    pub score: f32,
    pub segments: Vec<usize>,
    pub low_frequency: bool,
    #[serde(skip)]
    last: Option<u32>,
    #[serde(skip)]
    words: [u32; 2],
    #[serde(skip)]
    window: [u32; 3],
}

impl Default for Hypothesis {
    fn default() -> Self {
        Self {
            text: String::new(),
            score: 0.0,
            segments: Vec::new(),
            low_frequency: false,
            last: None,
            words: [EMPTY; 2],
            window: [EMPTY; 3],
        }
    }
}

fn prune(paths: &mut Vec<Hypothesis>, end: bool, config: &Config) {
    paths.sort_unstable_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.text.cmp(&b.text))
            .then_with(|| a.segments.cmp(&b.segments))
    });
    let selected = {
        let mut seen = HashSet::new();
        let mut counts = HashMap::new();
        let mut selected = Vec::with_capacity(BEAM);
        let limit = if end { RESULTS } else { BEAM };
        for (index, path) in paths.iter().enumerate() {
            let history = if end {
                ([EMPTY; 2], [EMPTY; 3])
            } else {
                (
                    [
                        if config.order == 2 {
                            EMPTY
                        } else {
                            path.words[0]
                        },
                        path.words[1],
                    ],
                    if config.char_weight == 0.0 {
                        [EMPTY; 3]
                    } else {
                        path.window
                    },
                )
            };
            let count = counts.entry(history).or_insert(0);
            if (!end && *count == RESULTS) || !seen.insert((history, path.text.as_str())) {
                continue;
            }
            *count += 1;
            selected.push(index);
            if selected.len() == limit {
                break;
            }
        }
        selected
    };
    for (to, from) in selected.iter().copied().enumerate() {
        paths.swap(to, from);
    }
    paths.truncate(selected.len());
}
