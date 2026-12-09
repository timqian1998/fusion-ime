use std::collections::HashMap;

use crate::{
    dictionary::{Dictionary, MixedWord},
    pinyin::{EdgeKind, Lattice, SyllableId},
    romaji,
};

use super::japanese::auxiliary::{self, Suffix};

pub(super) fn query<'a>(
    lattice: &Lattice<'_>,
    index: Dictionary<'a>,
    compose: bool,
    mut visit: impl FnMut(MixedWord<'a>, usize, bool),
    mut visit_auxiliary: impl FnMut(MixedWord<'a>, usize, bool, Suffix),
) {
    if !lattice.keys().is_ascii() {
        return;
    }
    let mut search = Search {
        lattice,
        index,
        kana: HashMap::new(),
        endings: HashMap::new(),
        visit: &mut visit,
        visit_auxiliary: &mut visit_auxiliary,
    };
    if compose {
        search.walk::<true>(0, &mut Vec::new(), 0, false, true);
    } else {
        search.walk::<false>(0, &mut Vec::new(), 0, false, true);
    }
}

struct Ending {
    stem: String,
    suffix: Suffix,
    cost: usize,
    strict: bool,
}

struct Search<'a, 'k, 'd, F, G> {
    lattice: &'a Lattice<'k>,
    index: Dictionary<'d>,
    kana: HashMap<usize, Vec<(usize, String, usize)>>,
    endings: HashMap<usize, Vec<Ending>>,
    visit: &'a mut F,
    visit_auxiliary: &'a mut G,
}

impl<'d, F, G> Search<'_, '_, 'd, F, G>
where
    F: FnMut(MixedWord<'d>, usize, bool),
    G: FnMut(MixedWord<'d>, usize, bool, Suffix),
{
    fn descend<const COMPOSE: bool>(
        &mut self,
        offset: usize,
        key: &mut Vec<u8>,
        cost: usize,
        after_kana: bool,
        exact_pinyin: bool,
    ) {
        if offset == self.lattice.keys().len() {
            // An exact lookup already checks the entire key at this point.
            if let Ok(hits) = self.index.ja_mixed_exact(key) {
                for hit in hits.flatten() {
                    (self.visit)(hit, cost, exact_pinyin);
                }
            }
        } else if self.index.mixed_has_prefix(key) {
            self.walk::<COMPOSE>(offset, key, cost, after_kana, exact_pinyin);
        }
    }

    fn walk<const COMPOSE: bool>(
        &mut self,
        offset: usize,
        key: &mut Vec<u8>,
        cost: usize,
        after_kana: bool,
        exact_pinyin: bool,
    ) {
        let previous_len = key.len();
        for edge in self.lattice.edges_from(offset) {
            if edge.auxiliary.is_some() || !matches!(edge.kind, EdgeKind::Exact | EdgeKind::Fuzzy) {
                continue;
            }
            let Some(id) = SyllableId::from_spelling(edge.syllable) else {
                continue;
            };
            key.push(0);
            key.extend(id.raw().to_le_bytes());
            self.descend::<COMPOSE>(
                self.lattice.next_offset(edge),
                key,
                cost + edge.cost(),
                false,
                exact_pinyin && edge.kind == EdgeKind::Exact,
            );
            key.truncate(previous_len);
        }

        // The compiler joins neighboring kana into one run. Prevent splits that
        // would give the romaji parser different n/nn or consonant boundaries.
        if after_kana {
            return;
        }
        key.push(0xe3); // All normalized kana bytes begin with E3.
        let allows_kana = self.index.mixed_has_prefix(key);
        key.pop();
        let keys = self.lattice.keys();
        if COMPOSE && previous_len != 0 {
            let endings = self.endings.entry(offset).or_insert_with(|| {
                let mut endings = Vec::new();
                for reading in kana_readings(&keys[offset..]) {
                    endings.extend(auxiliary::splits(&reading.hiragana).map(|(stem, suffix)| {
                        Ending {
                            stem: stem.to_owned(),
                            suffix,
                            cost: reading.cost,
                            strict: suffix.strict_romaji(&reading),
                        }
                    }));
                }
                endings
            });
            for ending in endings {
                // A kanji-only stem such as 見 consumes the whole suffix.
                if allows_kana || ending.stem.is_empty() {
                    key.extend(ending.stem.as_bytes());
                    if let Ok(hits) = self.index.ja_mixed_exact(key) {
                        for hit in hits.flatten() {
                            (self.visit_auxiliary)(
                                hit,
                                cost + ending.cost,
                                exact_pinyin && ending.strict,
                                ending.suffix,
                            );
                        }
                    }
                    key.truncate(previous_len);
                }
            }
        }
        if !allows_kana {
            return;
        }
        let count = self
            .kana
            .entry(offset)
            .or_insert_with(|| {
                let mut spans = Vec::new();
                for end in offset + 1..=keys.len() {
                    if let Ok(readings) = romaji::parse(&keys[offset..end]) {
                        spans.extend(
                            readings
                                .into_iter()
                                .filter(|reading| {
                                    !reading.hiragana.is_empty()
                                        && reading
                                            .kana_spans
                                            .last()
                                            .is_some_and(|span| span.end == end - offset)
                                })
                                .map(|reading| {
                                    // When Mandarin follows a kana run, small tsu
                                    // cannot borrow the next romaji consonant.
                                    let explicit_tsu = end < keys.len()
                                        && reading.hiragana.ends_with('っ')
                                        && reading.kana_spans.last().is_some_and(|span| {
                                            matches!(
                                                &keys[offset + span.start..end],
                                                "xtu" | "ltu" | "xtsu" | "ltsu"
                                            )
                                        });
                                    (
                                        end,
                                        reading.hiragana,
                                        reading.cost - usize::from(explicit_tsu),
                                    )
                                }),
                        );
                    }
                }
                spans
            })
            .len();
        for i in 0..count {
            let (end, kana, kana_cost) = &self.kana[&offset][i];
            key.extend(kana.as_bytes());
            let (end, cost) = (*end, cost + kana_cost);
            self.descend::<COMPOSE>(end, key, cost, true, exact_pinyin);
            key.truncate(previous_len);
        }
    }
}

fn kana_readings(keys: &str) -> impl Iterator<Item = romaji::Reading> {
    romaji::parse(keys)
        .unwrap_or_default()
        .into_iter()
        .filter(|reading| super::japanese::consumed(reading, keys))
}
