use crate::{
    Candidate, CandidateSource, InputMode, Language, Query, Settings,
    ranking::{PlacementReason, RankedCandidates, WinnerReason},
};

use super::{CandidateLanes, candidate};

const TABLE: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/abbreviations.rs"));

pub(crate) struct Abbreviation {
    expansion: Option<Candidate>,
    literal: Candidate,
}

impl Abbreviation {
    pub(crate) fn lookup(settings: &Settings, query: Query<'_>) -> Option<Self> {
        let keys = query.keys;
        if query.limit == 0
            || keys.len() < 2
            || !keys.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return None;
        }
        let index = TABLE
            .binary_search_by(|(key, _)| {
                key.bytes()
                    .cmp(keys.bytes().map(|byte| byte.to_ascii_lowercase()))
            })
            .ok()?;
        let expansion = TABLE[index].1;
        // Raw abbreviation spellings remain available in automatic mode.
        let literal_language = if settings.languages.english {
            Language::English
        } else {
            Language::Other
        };
        let make = |text, language| {
            candidate(
                text,
                language,
                keys,
                CandidateSource::Abbreviation,
                0.0,
                keys.len(),
            )
        };
        Some(Self {
            expansion: (keys.len() > 2 && !expansion.is_empty())
                .then(|| make(expansion, Language::Chinese)),
            literal: make(keys, literal_language),
        })
    }

    pub(crate) fn place_in_lanes(
        &self,
        lanes: &mut CandidateLanes,
        competitor: Option<&Candidate>,
        page_size: usize,
        limit: usize,
    ) {
        if let Some(expansion) = &self.expansion {
            if let Some(word) = competitor {
                place(&mut lanes.zh, None, word, 0, limit);
            }
            place(
                &mut lanes.zh,
                None,
                expansion,
                usize::from(competitor.is_some()),
                limit,
            );
        }
        if self.literal.language == Language::English {
            place(
                &mut lanes.en,
                None,
                &self.literal,
                self.literal_position(page_size, limit),
                limit,
            );
        }
    }

    pub(crate) fn can_follow_dictionary_word(&self, settings: &Settings) -> bool {
        self.expansion.is_some() && matches!(settings.input_mode, InputMode::Shuangpin { .. })
    }

    pub(crate) fn place_ranked(
        &self,
        ranked: &mut RankedCandidates,
        force: Option<Language>,
        strong_pinyin: bool,
        competitor: Option<&Candidate>,
        page_size: usize,
        limit: usize,
    ) {
        let explanation = &mut ranked.explanation;
        let remembered = explanation.winner_reason == WinnerReason::SelectionHistory
            || explanation.placements.first() == Some(&PlacementReason::UserDictionary);
        let mut word_first = false;
        if let Some(expansion) = &self.expansion
            && force.is_none_or(|language| language == Language::Chinese)
        {
            if let Some(word) = competitor.filter(|_| !remembered) {
                word_first = true;
                if ranked
                    .candidates
                    .first()
                    .is_none_or(|first| first.text != word.text)
                {
                    place(
                        &mut ranked.candidates,
                        Some(&mut explanation.placements),
                        word,
                        0,
                        limit,
                    );
                    explanation.placements[0] = PlacementReason::SameLanguage;
                    explanation
                        .language_order
                        .retain(|&lane| lane != Language::Chinese);
                    explanation.language_order.insert(0, Language::Chinese);
                }
            }
            place(
                &mut ranked.candidates,
                Some(&mut explanation.placements),
                expansion,
                usize::from(remembered || word_first),
                limit,
            );
        } else if strong_pinyin
            && self.literal.text.len() > 2
            && force.is_none()
            && !remembered
            && ranked
                .candidates
                .first()
                .is_some_and(|entry| entry.language != Language::Chinese)
            && let Some(chinese) = ranked.lanes.zh.iter().find(|entry| {
                entry.covered_keys == self.literal.covered_keys
                    && entry.source == CandidateSource::Dictionary
            })
        {
            // Respect a supported Chinese reading when the abbreviation is also a valid pinyin input.
            place(
                &mut ranked.candidates,
                Some(&mut explanation.placements),
                chinese,
                0,
                limit,
            );
        }
        if force.is_none() || force == Some(self.literal.language) {
            place(
                &mut ranked.candidates,
                Some(&mut explanation.placements),
                &self.literal,
                self.literal_position(page_size, limit)
                    .max(2 * usize::from(word_first)),
                limit,
            );
        }
        if !remembered && explanation.placements.first() == Some(&PlacementReason::Abbreviation) {
            let language = ranked.candidates[0].language;
            explanation.winner_reason = WinnerReason::Abbreviation;
            explanation.language_order.retain(|&lane| lane != language);
            explanation.language_order.insert(0, language);
        }
        self.place_in_lanes(&mut ranked.lanes, competitor, page_size, limit);
    }

    fn literal_position(&self, page_size: usize, limit: usize) -> usize {
        let last = page_size.min(limit).saturating_sub(1).max(1);
        if self.expansion.is_some() || self.literal.text.len() == 2 {
            last
        } else {
            last.min(2)
        }
    }
}

fn place(
    entries: &mut Vec<Candidate>,
    mut placements: Option<&mut Vec<PlacementReason>>,
    candidate: &Candidate,
    latest: usize,
    limit: usize,
) {
    let mut candidate = candidate.clone();
    if let Some(index) = entries
        .iter()
        .position(|entry| entry.text == candidate.text)
    {
        let entry = &mut entries[index];
        if index <= latest && entry.covered_keys == candidate.covered_keys {
            if candidate.source == CandidateSource::Abbreviation
                && (candidate.language == Language::Chinese
                    || entry.source == CandidateSource::RawInput)
            {
                candidate.merge_origins(entry);
                *entry = candidate;
            } else {
                entry.merge_origins(&candidate);
            }
            return;
        }
        let old = entries.remove(index);
        if let Some(positions) = &mut placements {
            positions.remove(index);
        }
        candidate.merge_origins(&old);
    }
    let regular =
        entries.partition_point(|entry| entry.source != CandidateSource::RareMixedReading);
    let index = latest.min(regular);
    if index < limit {
        entries.insert(index, candidate);
        entries.truncate(limit);
        if let Some(positions) = placements {
            positions.insert(index, PlacementReason::Abbreviation);
            positions.truncate(limit);
        }
    }
}
