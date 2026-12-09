use crate::{
    Settings,
    dictionary::{Dictionary, ZhWord},
    pinyin::{Edge, EdgeKind, Lattice, SyllableId},
    ranking::RankingMemory,
};

#[derive(Clone, PartialEq)]
pub(in crate::candidates) struct Phrase {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) text: Arc<str>,
    pub(super) reading: Arc<[u8]>,
    pub(super) strength: f32,
}

fn exact(edge: &&Edge<'_>) -> bool {
    edge.kind == EdgeKind::Exact && edge.auxiliary.is_none()
}

impl Phrase {
    pub(in crate::candidates) fn matching(
        lattice: &Lattice<'_>,
        settings: &Settings,
        memory: &RankingMemory,
    ) -> Vec<Self> {
        let keys = lattice.keys();
        let mut phrases = Vec::new();
        memory.visit_phrases(settings, keys, |part, text, reading, strength| {
            let Some(syllables) = reading
                .split_whitespace()
                .map(SyllableId::from_spelling)
                .collect::<Option<Vec<_>>>()
            else {
                return;
            };
            if syllables.len() != text.chars().count() {
                return;
            }
            let mut form = None;
            for (start, window) in keys.as_bytes().windows(part.len()).enumerate() {
                if window != part.as_bytes() {
                    continue;
                }
                let spelled_end = start + part.len();
                let end = syllables.iter().try_fold(start, |position, syllable| {
                    lattice
                        .edges_from(position)
                        .iter()
                        .filter(exact)
                        .find(|edge| {
                            edge.syllable == syllable.spelling() && edge.end <= spelled_end
                        })
                        .map(|edge| lattice.next_offset(edge))
                });
                // A final apostrophe may belong to the surrounding sentence.
                if let Some(end) = end.filter(|&end| end >= spelled_end) {
                    // Repeated occurrences and checkpoints share the spelling.
                    let (text, reading): &(Arc<str>, Arc<[u8]>) = form.get_or_insert_with(|| {
                        (
                            text.into(),
                            syllables
                                .iter()
                                .flat_map(|s| s.raw().to_le_bytes())
                                .collect(),
                        )
                    });
                    phrases.push(Self {
                        start,
                        end,
                        text: Arc::clone(text),
                        reading: Arc::clone(reading),
                        strength,
                    });
                }
            }
        });
        if phrases.is_empty() {
            return phrases;
        }

        // A phrase must sit on a complete exact reading of the surrounding keys.
        let end = keys.len();
        let mut prefix = vec![false; end + 1];
        let mut suffix = vec![false; end + 1];
        prefix[0] = true;
        suffix[end] = true;
        for start in 0..end {
            if prefix[start] {
                for edge in lattice.edges_from(start).iter().filter(exact) {
                    prefix[lattice.next_offset(edge)] = true;
                }
            }
        }
        for start in (0..end).rev() {
            suffix[start] = lattice
                .edges_from(start)
                .iter()
                .filter(exact)
                .any(|edge| suffix[lattice.next_offset(edge)]);
        }
        phrases.retain(|phrase| {
            prefix[phrase.start] && suffix[phrase.end] && (phrase.start != 0 || phrase.end != end)
        });
        phrases.sort_unstable_by(|a, b| {
            (a.start, a.end, &a.text, &a.reading)
                .cmp(&(b.start, b.end, &b.text, &b.reading))
                .then_with(|| b.strength.total_cmp(&a.strength))
        });
        phrases.dedup_by(|a, b| {
            (a.start, a.end, &a.text, &a.reading) == (b.start, b.end, &b.text, &b.reading)
        });
        phrases
    }

    pub(super) fn dictionary_word<'d>(&self, lexicon: Dictionary<'d>) -> Option<ZhWord<'d>> {
        let id = lexicon.zh_word_id(&self.text).ok()??;
        let reading = self
            .reading
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&bytes| SyllableId::from_raw(u16::from_le_bytes(bytes)))
            .collect::<Option<Vec<_>>>()?;
        lexicon
            .zh_exact(&reading)
            .ok()?
            .filter_map(Result::ok)
            .find(|entry| entry.id == id)
    }

    pub(super) fn score(&self, word: Option<&ZhWord<'_>>) -> f32 {
        // A confirmed user phrase gets a prior even when it is missing from
        // the lexicon. Keep its bonus bounded so the other words still compete.
        let prior = word.map_or(0.0003, |word| word.frequency.max(0.001));
        prior.ln() + 1.0 + self.strength.ln_1p()
    }
}
use std::sync::Arc;
