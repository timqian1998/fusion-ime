//! Whole-input Japanese romaji parsing, independent of Chinese input settings.

mod kana;
mod syllables;

#[cfg(test)]
mod tests;

pub use kana::{hiragana_to_katakana, katakana_to_hiragana, loose_key};

use std::{fmt, ops::Range};

use syllables::{is_consonant, is_vowel, lookup};

const ALIAS_COST: usize = 1;
const AMBIGUOUS_COST: usize = 2;
const INCOMPLETE_COST: usize = 4;
const DEFAULT_LIMIT: usize = 16;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    pub hiragana: String,
    /// One original UTF-8 byte range per character of hiragana, in order.
    /// Both characters of a yoon or loanword syllable share a range.
    pub kana_spans: Vec<Range<usize>>,
    /// Unfinished suffix, if any. Terminal n can also contribute a preview kana.
    pub incomplete: Option<Range<usize>>,
    pub cost: usize,
    /// At least one complete syllable used a nonstandard spelling.
    pub uses_alias: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError {
    pub offset: usize,
    pub character: char,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unreadable romaji at byte {} ({:?})",
            self.offset, self.character
        )
    }
}

impl std::error::Error for ParseError {}

#[derive(Clone, Copy)]
struct Step {
    len: usize,
    kana: &'static str,
    cost: usize,
    incomplete: bool,
}

impl Step {
    const fn new(len: usize, kana: &'static str, cost: usize) -> Self {
        Self {
            len,
            kana,
            cost,
            incomplete: false,
        }
    }

    const fn pending(len: usize, kana: &'static str) -> Self {
        Self {
            len,
            kana,
            cost: INCOMPLETE_COST,
            incomplete: true,
        }
    }
}

impl Reading {
    fn append(&mut self, start: usize, step: Step) -> usize {
        let end = start + step.len;
        self.hiragana.push_str(step.kana);
        for _ in step.kana.chars() {
            self.kana_spans.push(start..end);
        }
        if step.incomplete {
            self.incomplete = Some(start..end);
        }
        self.uses_alias |= step.cost == ALIAS_COST;
        end
    }
}

/// Parses up to 16 readings, ordered by increasing cost. Empty input yields no readings.
/// On failure, the offset is the furthest position reached by any parse.
pub fn parse(keys: &str) -> Result<Vec<Reading>, ParseError> {
    parse_with_limit(keys, DEFAULT_LIMIT)
}

/// Parses up to `limit` readings, ordered by increasing cost. Ties follow step order.
/// A zero limit still validates the input and yields no readings on success.
pub fn parse_with_limit(keys: &str, limit: usize) -> Result<Vec<Reading>, ParseError> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }

    let normalized = keys.to_ascii_lowercase();
    let mut graph = vec![[None; 2]; keys.len()];
    let mut reachable = vec![false; keys.len() + 1];
    reachable[0] = true;
    for (start, edges) in graph.iter_mut().enumerate() {
        if reachable[start] {
            *edges = steps(normalized.as_bytes(), start);
            for step in edges.iter().flatten() {
                reachable[start + step.len] = true;
            }
        }
    }
    if !reachable[keys.len()] {
        let offset = reachable.iter().rposition(|&seen| seen).unwrap_or(0);
        let character = keys[offset..].chars().next().expect("unreadable input");
        return Err(ParseError { offset, character });
    }

    if limit == 0 {
        return Ok(Vec::new());
    }

    let (paths, first_paths) = best_paths(&graph, limit);
    Ok(first_paths
        .map(|mut path_index| {
            let mut reading = Reading {
                cost: paths[path_index].cost,
                ..Reading::default()
            };
            let mut start = 0;
            while start < keys.len() {
                let path = &paths[path_index];
                let step = graph[start][path.edge].expect("ranked path has a step");
                start = reading.append(start, step);
                path_index = path.next;
            }
            reading
        })
        .collect())
}

struct Path {
    cost: usize,
    edge: usize,
    next: usize,
}

fn best_paths(graph: &[[Option<Step>; 2]], limit: usize) -> (Vec<Path>, Range<usize>) {
    // Each position owns a contiguous list of its best suffixes in the path arena.
    // The end of the input has exactly one suffix, the empty path.
    let mut paths = vec![Path {
        cost: 0,
        edge: 0,
        next: 0,
    }];
    let mut suffixes = vec![0..0; graph.len() + 1];
    suffixes[graph.len()] = 0..1;

    for (start, edges) in graph.iter().enumerate().rev() {
        let mut tails = edges.map(|step| match step {
            Some(step) => suffixes[start + step.len].clone(),
            None => 0..0,
        });
        let first_path = paths.len();
        // A step adds the same cost to every suffix. Merge the sorted lists and
        // take the first step on ties, matching the original depth-first order.
        for _ in 0..limit {
            let best = edges
                .iter()
                .zip(&tails)
                .enumerate()
                .filter_map(|(edge, (step, tail))| {
                    let step = step.as_ref()?;
                    let next = tail.clone().next()?;
                    Some(Path {
                        cost: step.cost + paths[next].cost,
                        edge,
                        next,
                    })
                })
                .min_by_key(|path| path.cost);
            let Some(path) = best else { break };
            tails[path.edge].start += 1;
            paths.push(path);
        }
        suffixes[start] = first_path..paths.len();
    }

    (paths, suffixes[0].clone())
}

fn steps(keys: &[u8], start: usize) -> [Option<Step>; 2] {
    let rest = &keys[start..];
    let nasal = Step::new(1, "ん", 0);
    let step = match rest {
        [b'-', ..] if start > 0 => Step::new(1, "ー", 0),
        [b'n'] => Step::pending(1, "ん"),
        [b'n', b'\'', ..] => Step::new(2, "ん", 0),
        [b'n', b'n', next, ..] if is_vowel(*next) || *next == b'y' => {
            return [Some(nasal), Some(Step::new(2, "ん", AMBIGUOUS_COST))];
        }
        [b'n', b'n', ..] => Step::new(2, "ん", 0),
        [b'n', b'y', ..] => {
            return [lookup(rest), Some(Step::new(1, "ん", AMBIGUOUS_COST))];
        }
        [b'n', next, ..] if !is_vowel(*next) => nasal,
        [first, second, ..] if first == second && is_consonant(*first) => Step::new(1, "っ", 0),
        [b't', b'c'] => Step::pending(2, ""),
        [b't', b'c', b'h', ..] => Step::new(1, "っ", 0),
        // Preview terminal tch as っち while ch still awaits a vowel.
        [b'c', b'h'] if start > 0 && keys[start - 1] == b't' => Step::pending(2, "ち"),
        _ => return [lookup(rest), None],
    };
    [Some(step), None]
}
