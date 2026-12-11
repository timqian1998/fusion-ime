use std::{collections::HashMap, sync::LazyLock};

use crate::{
    dictionary::{Dictionary, WordId, ZhFollowers, ZhWord, ZhWordContext, ZhWordModel},
    pinyin::{EdgeKind, Lattice},
};

pub(super) const WORD_COST: f32 = 1.5;
pub(super) const LOW_EVIDENCE_COST: f32 = 0.5;
const VERB_OBJECT_BONUS: f32 = 2.1;
const UNIGRAM_MASS: f32 = 2500.0;
const BIGRAM_WEIGHT: f32 = 0.5;
const CHARACTER_WEIGHT: f32 = 0.5;
const WITTEN_BELL_WEIGHT: f32 = 0.75;
const UNIGRAM_ALPHA: f32 = 0.1;

// Consecutive fixed-width Han words, sorted on each line. See zh_word_roles.py.
static WORD_ROLES: LazyLock<[&[u8]; 4]> = LazyLock::new(|| {
    let mut lines = include_bytes!("../../../../../data/zh_word_roles.txt")
        .split(|&byte| byte == b'\n')
        .skip(1);
    std::array::from_fn(|_| lines.next().expect("Chinese word role table"))
});

pub(super) fn is_verb(text: &str) -> bool {
    match text.len() {
        3 => has_role::<3>(text, WORD_ROLES[0]),
        6 => has_role::<6>(text, WORD_ROLES[1]),
        _ => false,
    }
}

fn is_noun(text: &str) -> bool {
    match text.len() {
        3 => has_role::<3>(text, WORD_ROLES[2]),
        6 => has_role::<6>(text, WORD_ROLES[3]),
        _ => false,
    }
}

pub(super) fn object_slot_bonus<'a>(objects: impl Iterator<Item = (&'a str, f32)>) -> f32 {
    let mut best = f32::NEG_INFINITY;
    let mut noun = f32::NEG_INFINITY;
    for (word, score) in objects {
        best = best.max(score);
        if is_noun(word) {
            noun = noun.max(score);
        }
    }
    // Use the best nominal reading as evidence for the verb. Give every
    // object of that verb the same lift, preserving their language-model order.
    if noun.is_finite() {
        (VERB_OBJECT_BONUS - (best - noun)).max(0.0)
    } else {
        0.0
    }
}

fn has_role<const WIDTH: usize>(text: &str, table: &[u8]) -> bool {
    table
        .as_chunks::<WIDTH>()
        .0
        .binary_search_by(|word| word.as_slice().cmp(text.as_bytes()))
        .is_ok()
}

pub(super) fn exact_syllables(lattice: &Lattice<'_>) -> usize {
    let end = lattice.keys().len();
    let mut counts = vec![usize::MAX; end + 1];
    counts[end] = 0;
    for start in (0..end).rev() {
        counts[start] = lattice
            .edges_from(start)
            .iter()
            .filter(|edge| edge.kind == EdgeKind::Exact && edge.auxiliary.is_none())
            .map(|edge| counts[lattice.next_offset(edge)].saturating_add(1))
            .min()
            .unwrap_or(usize::MAX);
    }
    if counts[0] == usize::MAX {
        0
    } else {
        counts[0]
    }
}

pub(super) struct Model<'a> {
    lexicon: Dictionary<'a>,
    bigram: Option<Dictionary<'a>>,
    characters: HashMap<char, Option<WordId>>,
    contexts: HashMap<WordId, Context<'a>>,
    followers: HashMap<WordId, Followers<'a>>,
    word_model: Option<ZhWordModel<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct Followers<'a> {
    rows: ZhFollowers<'a>,
    word_discount: f32,
    character_discount: f32,
}

#[derive(Clone, Copy, Default)]
pub(super) enum Context<'a> {
    #[default]
    Empty,
    Legacy {
        word: Followers<'a>,
        character: Option<Followers<'a>>,
    },
    WittenBell {
        model: ZhWordModel<'a>,
        context: Option<ZhWordContext<'a>>,
        denominator: f32,
        evidence: ZhFollowers<'a>,
    },
}

impl Context<'_> {
    // The legacy count serves language evidence. Use either actual word-pair
    // count for composition alternatives; backoff affects the score alone.
    pub(super) fn score(self, next: &ZhWord<'_>, first: Option<WordId>) -> (u32, f32, u32) {
        match self {
            Self::Empty => (0, 0.0, 0),
            Self::WittenBell {
                model,
                context,
                denominator,
                evidence,
            } => {
                let (count, score) = context.map_or((0, 0.0), |context| {
                    let (count, total, types) = context.counts(next.id);
                    let unigram =
                        (model.unigram_count(next.id) as f32 + UNIGRAM_ALPHA) / denominator;
                    (count, witten_bell_lift(unigram, count, total, types))
                });
                let legacy = evidence.count(next.id);
                (legacy, score, count.max(legacy))
            }
            Self::Legacy { word, character } => {
                let count = word.rows.count(next.id);
                if count != 0 {
                    return (
                        count,
                        lift(count as f32, next.frequency) - word.word_discount,
                        count,
                    );
                }
                // Back off across word boundaries when the corpus used a different
                // segmentation. Only actual word counts serve as language evidence.
                let score = character.zip(first).map_or(0.0, |(context, first)| {
                    let count = CHARACTER_WEIGHT * context.rows.count(first) as f32;
                    lift(count, next.frequency) - context.character_discount
                });
                (0, score, 0)
            }
        }
    }
}

impl<'a> Model<'a> {
    pub(super) fn new(
        lexicon: Dictionary<'a>,
        bigram: Option<Dictionary<'a>>,
        use_word_model: bool,
    ) -> Self {
        Self {
            lexicon,
            bigram,
            characters: HashMap::new(),
            contexts: HashMap::new(),
            followers: HashMap::new(),
            word_model: bigram
                .filter(|_| use_word_model)
                .and_then(Dictionary::zh_word_model),
        }
    }

    pub(super) fn context(&mut self, last: Option<WordId>) -> Context<'a> {
        let (Some(dict), Some(last)) = (self.bigram, last) else {
            return Context::default();
        };
        if let Some(context) = self.contexts.get(&last) {
            return *context;
        }
        let context = if let Some(model) = self.word_model {
            Context::WittenBell {
                model,
                context: model.context(last),
                denominator: model.unigram_denominator(UNIGRAM_ALPHA),
                evidence: dict.zh_follower_rows(last),
            }
        } else {
            let word = self.followers(dict, last);
            let character = self
                .lexicon
                .zh_word(last)
                .ok()
                .flatten()
                .and_then(|text| text.chars().next_back())
                .and_then(|ch| self.character(ch))
                .map(|id| self.followers(dict, id));
            Context::Legacy { word, character }
        };
        self.contexts.insert(last, context);
        context
    }

    pub(super) fn first_character(&mut self, word: &str) -> Option<WordId> {
        if self.word_model.is_some() {
            return None;
        }
        word.chars().next().and_then(|ch| self.character(ch))
    }

    fn character(&mut self, ch: char) -> Option<WordId> {
        *self.characters.entry(ch).or_insert_with(|| {
            let mut utf8 = [0; 4];
            self.lexicon
                .zh_word_id(ch.encode_utf8(&mut utf8))
                .ok()
                .flatten()
        })
    }

    fn followers(&mut self, dict: Dictionary<'a>, word: WordId) -> Followers<'a> {
        *self.followers.entry(word).or_insert_with(|| {
            let rows = dict.zh_follower_rows(word);
            let total = rows.iter().map(|(_, count)| u64::from(count)).sum::<u64>();
            Followers {
                rows,
                word_discount: discount(total as f32),
                character_discount: discount(CHARACTER_WEIGHT * total as f32),
            }
        })
    }
}

fn witten_bell_lift(unigram: f32, count: u32, total: u32, types: usize) -> f32 {
    let types = types as f32;
    let probability = (count as f32 + types * unigram) / (total as f32 + types);
    WITTEN_BELL_WEIGHT * (probability / unigram).ln()
}

fn lift(count: f32, frequency: f32) -> f32 {
    // log P(next | previous) - log P(next), with a unigram prior. The
    // decoder already counted log P(next), so apply only the weighted delta.
    if count == 0.0 {
        0.0
    } else {
        let prior = UNIGRAM_MASS * frequency.max(1e-12);
        BIGRAM_WEIGHT * (count / prior).ln_1p()
    }
}

pub(super) fn short_pair_lift(
    context: Option<ZhWordContext<'_>>,
    next: &ZhWord<'_>,
    legacy_count: u32,
) -> f32 {
    let Some(context) = context.filter(|_| legacy_count == 0) else {
        return 0.0;
    };
    let (count, _, _) = context.counts(next.id);
    // Short compositions still use the legacy model. Recover the evidence in
    // modern counts below its cutoff, with the same unigram prior.
    lift(count as f32, next.frequency) * 1.25
}

fn discount(total: f32) -> f32 {
    BIGRAM_WEIGHT * (total / UNIGRAM_MASS).ln_1p()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Settings, dictionary::format, pinyin};

    #[test]
    fn exact_syllables_uses_the_shortest_complete_reading() {
        let settings = Settings::default();
        for (keys, expected) in [
            ("xian", 1),
            ("xi'an", 2),
            ("wo'yao'an'pai", 4),
            ("wo'yao'an'p", 0),
        ] {
            let lattice = pinyin::parse(keys, &settings).unwrap();
            assert_eq!(exact_syllables(&lattice), expected, "{keys}");
        }
    }

    #[test]
    fn backs_off_to_boundary_counts_without_using_them_as_word_evidence() {
        let rows: Vec<_> = [0u32, 1, 20, 2, 3, 40, 2, 4, 500]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let bytes = format::encode(
            format::Kind::ChineseBigram,
            0,
            [b"{}", &[], &[], &rows, &[], &[], &[]],
        )
        .unwrap();
        let dict = Dictionary::from_bytes(&bytes).unwrap();
        let context = Context::Legacy {
            word: Followers {
                rows: dict.zh_follower_rows(0),
                word_discount: discount(20.0),
                character_discount: discount(10.0),
            },
            character: Some(Followers {
                rows: dict.zh_follower_rows(2),
                word_discount: discount(540.0),
                character_discount: discount(270.0),
            }),
        };
        let mut next = ZhWord {
            id: 1,
            word: "及时",
            frequency: 0.001,
            is_person_name: false,
            whole_input_only: false,
        };
        let (count, direct, observed) = context.score(&next, Some(4));
        assert_eq!(count, 20);
        assert_eq!(observed, 20);
        assert_eq!(direct, lift(20.0, next.frequency) - discount(20.0));

        next.id = 5;
        let (count, fallback, observed) = context.score(&next, Some(3));
        assert_eq!(count, 0);
        assert_eq!(observed, 0);
        assert_eq!(fallback, lift(20.0, next.frequency) - discount(270.0));
        let (_, unseen, _) = context.score(&next, Some(9));
        assert!(fallback > 0.0 && unseen < 0.0);
        assert_eq!(Context::default().score(&next, Some(3)), (0, 0.0, 0));
    }

    #[test]
    fn witten_bell_preserves_probability_mass_including_unseen_successors() {
        let probabilities = [(0.3, 3), (0.3, 1), (0.4, 0)].map(|(prior, count)| {
            let delta = witten_bell_lift(prior, count, 4, 2);
            prior * (delta / WITTEN_BELL_WEIGHT).exp()
        });
        assert!((probabilities.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!((probabilities[2] - 0.4 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn reads_word_counts_and_keeps_legacy_evidence_in_version_two() {
        fn bytes(values: &[u32]) -> Vec<u8> {
            values.iter().copied().flat_map(u32::to_le_bytes).collect()
        }

        let data = format::encode_chinese_word_model(
            0,
            [
                b"{}",
                &[],
                &bytes(&[0, 0, 4, 2, 2, 1]),
                &bytes(&[1, 3, 2, 1, 0, 1]),
                &[],
                &bytes(&[0, 1, 12]),
                &bytes(&[10, 4, 4, 2]),
            ],
        )
        .unwrap();
        let dict = Dictionary::from_bytes(&data).unwrap();
        let model = dict.zh_word_model().unwrap();
        assert_eq!(dict.entry_count(), 3);
        assert_eq!(model.context(0).unwrap().counts(2), (1, 4, 2));
        assert_eq!(model.context(2).unwrap().counts(0), (1, 1, 1));
        assert!(model.context(1).is_none());
        let denominator = model.unigram_denominator(UNIGRAM_ALPHA);
        let context = Context::WittenBell {
            model,
            context: model.context(0),
            denominator,
            evidence: dict.zh_follower_rows(0),
        };
        let score = |id| {
            context.score(
                &ZhWord {
                    id,
                    word: "",
                    frequency: 0.01,
                    is_person_name: false,
                    whole_input_only: false,
                },
                Some(1),
            )
        };
        assert_eq!(score(1).0, 12);
        assert_eq!(score(2).0, 0);
        assert!(score(1).1 > score(2).1 && score(2).1 > score(0).1);
        assert!(score(0).1 < 0.0);

        let word = |id| ZhWord {
            id,
            word: "",
            frequency: 0.01,
            is_person_name: false,
            whole_input_only: false,
        };
        let context = model.context(0).unwrap();
        assert!(short_pair_lift(Some(context), &word(2), 0) > 0.0);
        assert_eq!(short_pair_lift(Some(context), &word(0), 0), 0.0);
        assert_eq!(short_pair_lift(Some(context), &word(2), 1), 0.0);
    }
}
