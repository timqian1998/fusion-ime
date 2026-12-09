use std::{collections::HashSet, fmt::Write};

use fusion_core::{
    CandidateSource, Engine, Language,
    candidates::{is_deferred_chinese_character, page_range},
    dictionary::Dictionary,
    pinyin::SyllableId,
    ranking::RankingOptions,
};
use serde::{Deserialize, Serialize};

use super::cases::Case;

// Keep the evaluation cutoff fixed for comparisons across engine versions.
const COMMON_FREQUENCY: f32 = 0.000_002;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Stats {
    cases: usize,
    compositions_in_first_five_pages: usize,
    compositions_containing_rare_characters: usize,
    common_characters: usize,
    common_characters_missing: usize,
    common_characters_first_page: usize,
    common_characters_first_three_pages: usize,
    common_character_rank_sum: usize,
    worst_common_character_rank: usize,
    #[serde(default)]
    chinese_character_ranks: CharacterRanks,
}

#[derive(Default, Serialize, Deserialize)]
struct CharacterRanks {
    found: usize,
    missing: usize,
    rank_sum: usize,
    worst_rank: usize,
}

impl CharacterRanks {
    fn add(&mut self, rank: Option<usize>) {
        if let Some(rank) = rank {
            self.found += 1;
            self.rank_sum += rank;
            self.worst_rank = self.worst_rank.max(rank);
        } else {
            self.missing += 1;
        }
    }
}

impl Stats {
    pub(super) fn add(
        &mut self,
        case: &Case,
        engine: &Engine<'_>,
        dict: Dictionary<'_>,
        ranking: RankingOptions<'_>,
    ) -> Result<(), String> {
        if case.private() || case.language != Some(Language::Chinese) {
            return Ok(());
        }
        let Ok(lattice) = engine.parse_pinyin(&case.keys) else {
            return Ok(());
        };
        let paths = lattice.top_paths(1);
        let Some(path) = paths
            .first()
            .filter(|path| path.cost == 0 && (2..=6).contains(&path.edges.len()))
        else {
            return Ok(());
        };
        let first = path.edges[0].syllable;
        let page_size = engine.settings().ranking.page_size;
        let candidates = engine
            .candidate_list(&case.keys, &case.group.context, ranking)
            .candidates;
        let third_page = page_range(&candidates, 2, page_size).end;
        let fifth_page = page_range(&candidates, 4, page_size).end;
        self.cases += 1;
        for candidate in &candidates[..fifth_page] {
            if candidate.language != Language::Chinese
                || !matches!(
                    candidate.source,
                    CandidateSource::Dictionary | CandidateSource::Autocorrect
                )
                || candidate.covered_keys != case.keys.len()
                || candidate.text.chars().nth(1).is_none()
                || dict
                    .zh_word_id(&candidate.text)
                    .map_err(|e| e.to_string())?
                    .is_some()
            {
                continue;
            }
            self.compositions_in_first_five_pages += 1;
            // Measure low-frequency characters anywhere in the surface. Older
            // engines do not expose the segmentation used by their decoder.
            let mut rare = false;
            for (ch, syllable) in candidate
                .text
                .chars()
                .zip(candidate.reading.split_ascii_whitespace())
            {
                rare |= !common_characters(dict, syllable)?.any(|word| word.word.starts_with(ch));
                if rare {
                    break;
                }
            }
            self.compositions_containing_rare_characters += usize::from(rare);
        }
        let mut words = common_characters(dict, first)?.collect::<Vec<_>>();
        words.sort_unstable_by(|a, b| {
            b.frequency
                .total_cmp(&a.frequency)
                .then_with(|| a.word.cmp(b.word))
        });
        let mut seen = HashSet::new();
        let mut chinese_count = 0;
        for (i, word) in words
            .into_iter()
            .filter(|word| seen.insert(word.word))
            .enumerate()
        {
            let rank = candidates
                .iter()
                .position(|c| c.text == word.word)
                .map(|i| i + 1);
            if i < 10 {
                self.common_characters += 1;
                if let Some(rank) = rank {
                    self.common_characters_first_page += usize::from(rank <= page_size);
                    self.common_characters_first_three_pages += usize::from(rank <= third_page);
                    self.common_character_rank_sum += rank;
                    self.worst_common_character_rank = self.worst_common_character_rank.max(rank);
                } else {
                    self.common_characters_missing += 1;
                }
            }
            if !word.word.chars().any(is_deferred_chinese_character) {
                chinese_count += 1;
                self.chinese_character_ranks.add(rank);
                if chinese_count == 10 {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) fn markdown(&self, output: &mut String) {
        let found = self.common_characters - self.common_characters_missing;
        let average = self.common_character_rank_sum as f64 / found.max(1) as f64;
        let _ = writeln!(
            output,
            "\nZH composition sample: {} queries covering two to six exact syllables. In the first five pages, {} assembled sentences, {} with low-frequency characters. First-syllable top-ten characters: {}/{} on page one, {}/{} in the first three pages, {} missing. Mean rank for found characters {:.2}, worst {}.",
            self.cases,
            self.compositions_in_first_five_pages,
            self.compositions_containing_rare_characters,
            self.common_characters_first_page,
            self.common_characters,
            self.common_characters_first_three_pages,
            self.common_characters,
            self.common_characters_missing,
            average,
            self.worst_common_character_rank,
        );
        let chinese = &self.chinese_character_ranks;
        let average = chinese.rank_sum as f64 / chinese.found.max(1) as f64;
        let _ = writeln!(
            output,
            "First-syllable top-ten Chinese characters excluding deferred forms and radicals: {:.2} mean rank, {} worst, {} missing.",
            average, chinese.worst_rank, chinese.missing,
        );
    }
}

fn common_characters<'a>(
    dict: Dictionary<'a>,
    syllable: &str,
) -> Result<impl Iterator<Item = fusion_core::dictionary::ZhWord<'a>> + use<'a>, String> {
    let id = SyllableId::from_spelling(syllable)
        .map(|id| dict.zh_exact(&[id]).map_err(|e| e.to_string()))
        .transpose()?;
    Ok(id
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|word| word.frequency >= COMMON_FREQUENCY && word.word.chars().count() == 1))
}
