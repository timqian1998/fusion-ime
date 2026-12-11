//! Turns keystrokes into a lattice of Mandarin syllable readings.

mod data;
mod fuzzy;

use std::fmt;

use crate::{FuzzyPair, InputMode, Settings};

pub use self::data::SyllableId;
pub(crate) use self::data::matching_syllables;
pub(crate) use self::data::xiaohe_readings;
use self::data::{ShuangpinIndex, Syllable};
pub(crate) use self::fuzzy::FuzzyGroups;

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub struct AuxiliaryOptions {
    pub enabled: bool,
    pub guide: char,
    pub scheme: crate::auxiliary::Scheme,
    pub show_shape_codes: bool,
}

impl Default for AuxiliaryOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            guide: '[',
            scheme: crate::auxiliary::Scheme::Radical,
            show_shape_codes: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct PinyinOptions {
    pub expand_retroflex_initials: bool,
    pub auxiliary: AuxiliaryOptions,
}

impl Default for PinyinOptions {
    fn default() -> Self {
        Self {
            expand_retroflex_initials: true,
            auxiliary: AuxiliaryOptions::default(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    UnknownScheme(String),
    InvalidAuxiliaryGuide(char),
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownScheme(id) => write!(formatter, "unknown shuangpin scheme: {id}"),
            Self::InvalidAuxiliaryGuide(key) => {
                write!(formatter, "invalid or occupied auxiliary guide: {key:?}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Exact,
    Fuzzy,
    Initial,
    Incomplete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuxiliaryCode<'a> {
    /// Byte offset at which the phonetic code ends (the guide, if present, starts here).
    pub phonetic_end: usize,
    pub keys: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge<'a> {
    pub start: usize,
    pub end: usize,
    /// Full spelling, or just the initial for `EdgeKind::Initial`.
    pub syllable: &'static str,
    pub kind: EdgeKind,
    pub auxiliary: Option<AuxiliaryCode<'a>>,
    pub(crate) fuzzy_groups: FuzzyGroups,
}

impl Edge<'_> {
    pub fn cost(&self) -> usize {
        let reading_cost = match self.kind {
            EdgeKind::Exact => 0,
            EdgeKind::Fuzzy => 1,
            EdgeKind::Initial => 3,
            EdgeKind::Incomplete => 4,
        };
        reading_cost + usize::from(self.auxiliary.is_some())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Segmentation<'a> {
    pub edges: Vec<Edge<'a>>,
    pub cost: usize,
}

#[derive(Debug)]
pub struct Lattice<'a> {
    keys: &'a str,
    edges: Vec<Vec<Edge<'a>>>,
    separates: bool,
}

#[derive(Clone, Copy, Default)]
struct PathStep {
    cost: usize,
    edge_count: usize,
    edge_index: usize,
    next_offset: usize,
    next_rank: usize,
}

impl<'a> Lattice<'a> {
    pub fn keys(&self) -> &'a str {
        self.keys
    }

    pub fn edges_from(&self, start: usize) -> &[Edge<'a>] {
        self.edges.get(start).map_or(&[], Vec::as_slice)
    }

    /// Advances past a full-pinyin apostrophe following an edge.
    pub fn next_offset(&self, edge: &Edge<'a>) -> usize {
        edge.end + usize::from(self.separates && self.keys.as_bytes().get(edge.end) == Some(&b'\''))
    }

    pub(crate) fn unfinished_syllable(&self, edge: &Edge<'_>) -> bool {
        if !self.separates || edge.kind != EdgeKind::Incomplete || edge.end - edge.start < 2 {
            return false;
        }
        let typed = &self.keys[edge.start..edge.end];
        let inventory = data::syllables();
        inventory.find(typed).is_none()
            && !inventory.initials.contains(typed)
            && !matches!(typed, "lue" | "nue")
    }

    /// Complete readings compatible with an initial typed after full syllables.
    /// This lattice is for Chinese display order only.
    pub(crate) fn with_next_initial(&self, allow_vowel: bool) -> Option<(Self, usize)> {
        let end = self.keys.len();
        if end < 3 || !self.keys.is_ascii() {
            return None;
        }
        let mut tail = end - 1;
        if self.separates {
            let last = self.keys.as_bytes()[tail];
            if last == b'h' && matches!(self.keys.as_bytes()[tail - 1], b'z' | b'c' | b's') {
                tail -= 1;
            }
            let typed = &self.keys[tail..];
            if !data::syllables().initials.contains(typed)
                && !(allow_vowel && matches!(typed, "a" | "e" | "o"))
            {
                return None;
            }
        }
        let typed = &self.keys[tail..];
        let endings: Vec<_> = if self.separates && matches!(typed, "a" | "e" | "o") {
            // The ordinary lattice treats a delimited vowel as a literal
            // syllable. Also look up longer readings for the display preview.
            data::syllables()
                .completions(typed)
                .map(|syllable| Edge {
                    start: tail,
                    end,
                    syllable: syllable.text,
                    kind: EdgeKind::Exact,
                    auxiliary: None,
                    fuzzy_groups: FuzzyGroups::NONE,
                })
                .collect()
        } else {
            self.edges_from(tail)
                .iter()
                .filter(|edge| edge.kind == EdgeKind::Incomplete && edge.end == end)
                .map(|&edge| Edge {
                    kind: EdgeKind::Exact,
                    ..edge
                })
                .collect()
        };
        if endings.is_empty() {
            return None;
        }
        let mut edges = vec![Vec::new(); end];
        edges[tail] = endings;
        for start in (0..tail).rev() {
            edges[start] = self
                .edges_from(start)
                .iter()
                .filter(|edge| {
                    let next = self.next_offset(edge);
                    edge.kind == EdgeKind::Exact
                        && edge.auxiliary.is_none()
                        && next <= tail
                        && !edges[next].is_empty()
                })
                .copied()
                .collect();
        }
        (!edges[0].is_empty()).then_some((
            Self {
                keys: self.keys,
                edges,
                separates: self.separates,
            },
            tail,
        ))
    }

    /// Returns the cheapest paths covering the input, including any incomplete final reading.
    pub fn top_paths(&self, limit: usize) -> Vec<Segmentation<'a>> {
        let len = self.keys.len();
        if len == 0 || limit == 0 {
            return Vec::new();
        }

        // Keep at most `limit` ranked suffixes at each position. A preceding edge
        // adds the same cost to all of these suffixes, so discarded ones cannot win.
        let mut best = vec![Vec::new(); len + 1];
        best[len].push(PathStep::default());
        for start in (0..len).rev() {
            let mut steps = Vec::new();
            for (edge_index, edge) in self.edges_from(start).iter().enumerate() {
                let next_offset = self.next_offset(edge);
                for (next_rank, tail) in best[next_offset].iter().enumerate() {
                    steps.push(PathStep {
                        cost: edge.cost() + tail.cost,
                        edge_count: 1 + tail.edge_count,
                        edge_index,
                        next_offset,
                        next_rank,
                    });
                }
            }
            steps.sort_by_key(|step| (step.cost, step.edge_count));
            steps.truncate(limit);
            best[start] = steps;
        }

        best[0]
            .iter()
            .map(|first| {
                let mut edges = Vec::with_capacity(first.edge_count);
                let mut step = first;
                let mut offset = 0;
                while offset < len {
                    edges.push(self.edges[offset][step.edge_index]);
                    offset = step.next_offset;
                    step = &best[offset][step.next_rank];
                }
                Segmentation {
                    edges,
                    cost: first.cost,
                }
            })
            .collect()
    }

    fn insert(&mut self, edge: Edge<'a>) {
        let edges = &mut self.edges[edge.start];
        let existing = edges.iter_mut().find(|existing| {
            existing.end == edge.end
                && existing.syllable == edge.syllable
                && existing.auxiliary == edge.auxiliary
        });
        if let Some(existing) = existing {
            if edge.cost() < existing.cost() {
                *existing = edge;
            }
        } else {
            edges.push(edge);
        }
    }

    fn add_syllable(&mut self, edge: Edge<'a>, syllable: &Syllable, enabled: &[FuzzyPair]) {
        self.insert(edge);
        fuzzy::expand(syllable, enabled, |text, fuzzy_groups| {
            self.insert(Edge {
                syllable: text,
                kind: EdgeKind::Fuzzy,
                fuzzy_groups,
                ..edge
            });
        });
    }

    fn add_exact(
        &mut self,
        start: usize,
        end: usize,
        syllable: &Syllable,
        auxiliary: Option<AuxiliaryCode<'a>>,
        enabled: &[FuzzyPair],
    ) {
        let edge = Edge {
            start,
            end,
            syllable: syllable.text,
            kind: EdgeKind::Exact,
            auxiliary: None,
            fuzzy_groups: FuzzyGroups::NONE,
        };
        self.add_syllable(edge, syllable, enabled);
        if let Some(code) = auxiliary {
            self.add_syllable(
                Edge {
                    end: self.keys.len(),
                    auxiliary: Some(code),
                    ..edge
                },
                syllable,
                enabled,
            );
        }
    }
}

fn retroflex(initial: &str) -> Option<&'static str> {
    match initial {
        "z" => Some("zh"),
        "c" => Some("ch"),
        "s" => Some("sh"),
        _ => None,
    }
}

fn auxiliary_code(keys: &str, phonetic_end: usize) -> Option<AuxiliaryCode<'_>> {
    ((1..=2).contains(&keys.len()) && keys.bytes().all(|key| key.is_ascii_lowercase()))
        .then_some(AuxiliaryCode { phonetic_end, keys })
}

fn full_pinyin(lattice: &mut Lattice<'_>, settings: &Settings) {
    let keys = lattice.keys;
    let options = &settings.pinyin;
    let inventory = data::syllables();
    let (phonetic, auxiliary) = match keys
        .split_once(options.auxiliary.guide)
        .filter(|_| options.auxiliary.enabled)
    {
        Some((phonetic, suffix)) => (phonetic, auxiliary_code(suffix, phonetic.len())),
        None => (keys, None),
    };
    if phonetic.starts_with('\'') || phonetic.contains("''") {
        return;
    }

    let mut start = 0;
    for segment in phonetic.split_terminator('\'') {
        let end = start + segment.len();
        let final_segment = end == phonetic.len();
        let segment_aux = auxiliary.filter(|_| final_segment);
        // An explicitly delimited literal syllable does not need initial or prefix fallbacks.
        let allow_partial = phonetic.len() == segment.len() || inventory.find(segment).is_none();
        for offset in start..end {
            for stop in (offset + 1)..=end.min(offset + inventory.max_len) {
                let text = &keys[offset..stop];
                let code = segment_aux.filter(|_| stop == end);
                let spelling = match text {
                    "lue" => "lve",
                    "nue" => "nve",
                    _ => text,
                };
                if let Some(syllable) = inventory.find(spelling) {
                    lattice.add_exact(offset, stop, syllable, code, &settings.fuzzy_pairs);
                } else {
                    fuzzy::expand_nonstandard_initial(
                        text,
                        &settings.fuzzy_pairs,
                        |syllable, fuzzy_groups| {
                            let edge = Edge {
                                start: offset,
                                end: stop,
                                syllable,
                                kind: EdgeKind::Fuzzy,
                                auxiliary: None,
                                fuzzy_groups,
                            };
                            lattice.insert(edge);
                            if code.is_some() {
                                lattice.insert(Edge {
                                    end: keys.len(),
                                    auxiliary: code,
                                    ..edge
                                });
                            }
                        },
                    );
                }
                if allow_partial && let Some(&initial) = inventory.initials.get(text) {
                    let edge = Edge {
                        start: offset,
                        end: stop,
                        syllable: initial,
                        kind: EdgeKind::Initial,
                        auxiliary: None,
                        fuzzy_groups: FuzzyGroups::NONE,
                    };
                    lattice.insert(edge);
                    if options.expand_retroflex_initials
                        && let Some(syllable) = retroflex(initial)
                    {
                        lattice.insert(Edge { syllable, ..edge });
                    }
                }
            }
            if allow_partial && end == keys.len() {
                for completion in inventory.completions(&keys[offset..end]) {
                    lattice.insert(Edge {
                        start: offset,
                        end,
                        syllable: completion.text,
                        kind: EdgeKind::Incomplete,
                        auxiliary: None,
                        fuzzy_groups: FuzzyGroups::NONE,
                    });
                }
            }
        }
        start = end + 1;
    }
}

fn shuangpin(lattice: &mut Lattice<'_>, index: &ShuangpinIndex, settings: &Settings) {
    let keys = lattice.keys;
    for (start, pair) in keys.as_bytes().windows(2).enumerate() {
        let code = [pair[0], pair[1]];
        if let Some(readings) = index.exact.get(&code) {
            let end = start + 2;
            let auxiliary = if settings.pinyin.auxiliary.enabled {
                auxiliary_code(&keys[end..], end)
            } else {
                None
            };
            for syllable in readings {
                lattice.add_exact(start, end, syllable, auxiliary, &settings.fuzzy_pairs);
            }
        }
    }
    if let Some(&last) = keys.as_bytes().last()
        && let Some(completions) = index.prefixes.get(&last)
    {
        for syllable in completions {
            lattice.insert(Edge {
                start: keys.len() - 1,
                end: keys.len(),
                syllable: syllable.text,
                kind: EdgeKind::Incomplete,
                auxiliary: None,
                fuzzy_groups: FuzzyGroups::NONE,
            });
        }
    }
}

/// Check the selected scheme and auxiliary guide without parsing input.
pub fn validate_settings(settings: &Settings) -> Result<(), ParseError> {
    checked_index(settings).map(|_| ())
}

fn checked_index(settings: &Settings) -> Result<Option<&'static ShuangpinIndex>, ParseError> {
    let index = match &settings.input_mode {
        InputMode::FullPinyin => None,
        InputMode::Shuangpin { scheme_id } => Some(
            scheme_index(scheme_id).ok_or_else(|| ParseError::UnknownScheme(scheme_id.clone()))?,
        ),
    };
    let auxiliary = &settings.pinyin.auxiliary;
    let guide = auxiliary.guide;
    if auxiliary.enabled
        && (!guide.is_ascii_graphic()
            || guide == '\''
            || index.map_or_else(
                || guide.is_ascii_alphabetic(),
                |index| index.occupied.contains(&(guide as u8)),
            ))
    {
        return Err(ParseError::InvalidAuxiliaryGuide(guide));
    }
    Ok(index)
}

fn scheme_index(scheme_id: &str) -> Option<&'static ShuangpinIndex> {
    data::schemes()
        .iter()
        .find(|scheme| scheme.id == scheme_id)
        .map(data::Scheme::index)
}

pub fn shuangpin_uses_key(scheme_id: &str, key: char) -> bool {
    key.is_ascii()
        && scheme_index(scheme_id).is_some_and(|index| index.occupied.contains(&(key as u8)))
}

pub(crate) fn parse<'a>(keys: &'a str, settings: &Settings) -> Result<Lattice<'a>, ParseError> {
    let index = checked_index(settings)?;
    let mut lattice = Lattice {
        keys,
        edges: vec![Vec::new(); keys.len()],
        separates: index.is_none(),
    };
    if keys.is_ascii() {
        match index {
            Some(index) => shuangpin(&mut lattice, index, settings),
            None => full_pinyin(&mut lattice, settings),
        }
    }
    Ok(lattice)
}
