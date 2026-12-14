use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use crate::{
    Candidate, CandidateSource, ChineseScript, Language, Settings,
    dictionary::{Dictionary, DictionarySet, Kind},
    pinyin::{self, Edge, EdgeKind, SyllableId},
};

use super::candidate;

// Adjacent physical letter keys, including diagonals on a staggered QWERTY board.
const NEIGHBORS: [&[u8]; 26] = [
    b"qwsz", b"vghn", b"xdfv", b"ersfcx", b"wsdr", b"rtdgvc", b"tyfhbv", b"yugjnb", b"ujko",
    b"uihkmn", b"iojlm", b"opk", b"njk", b"bhjm", b"iklp", b"ol", b"wa", b"edft", b"weadzx",
    b"rfgy", b"yhji", b"cfgb", b"qeas", b"zsdc", b"tghu", b"asx",
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Edit {
    Exact,
    FullFinal,
    Common,
    Swap,
    Other,
}

fn edits(keys: &str, swaps_only: bool, mut visit: impl FnMut(&str, Edit)) {
    let original = keys.as_bytes();
    let mut bytes = original.to_vec();
    let mut emit = |bytes: &[u8], edit| visit(str::from_utf8(bytes).expect("ASCII edit"), edit);
    for i in 1..bytes.len() {
        if bytes[i - 1] != bytes[i] {
            bytes.swap(i - 1, i);
            emit(&bytes, Edit::Swap);
            bytes.swap(i - 1, i);
        }
    }
    if swaps_only {
        return;
    }
    for (i, &original) in original.iter().enumerate() {
        for &key in NEIGHBORS[usize::from(original - b'a')] {
            bytes[i] = key;
            emit(&bytes, Edit::Other);
        }
        bytes[i] = original;
        bytes.remove(i);
        emit(&bytes, Edit::Other);
        bytes.insert(i, original);
    }
    for i in 0..=original.len() {
        bytes.insert(i, b'a');
        for key in b'a'..=b'z' {
            bytes[i] = key;
            emit(&bytes, Edit::Other);
        }
        bytes.remove(i);
    }
}

fn letters(keys: &str) -> bool {
    keys.bytes().all(|key| key.is_ascii_lowercase())
}

pub(super) fn english(keys: &str, lexicon: Dictionary<'_>, limit: usize) -> Vec<Candidate> {
    if keys.len() < 3
        || !letters(keys)
        || lexicon
            .en_exact(keys)
            .is_ok_and(|mut hits| hits.next().is_some())
    {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let mut seen = HashSet::new();
    edits(keys, keys.len() == 3, |spelling, _| {
        if let Ok(words) = lexicon.en_exact(spelling) {
            for word in words.flatten() {
                if seen.insert(word.word) {
                    hits.push(word);
                }
            }
        }
    });
    hits.sort_unstable_by_key(|hit| (Reverse(hit.frequency), hit.word));
    hits.into_iter()
        .take(limit)
        .map(|word| {
            corrected(
                word.word,
                Language::English,
                word.word,
                word.frequency as f32,
                keys,
                format!("纠错 {keys} → {}", word.word),
            )
        })
        .collect()
}

const MAX_TYPO_LEN: usize = 7;
const EDIT_BITS: u32 = 3;
const VALUE_BITS: u32 = u16::BITS + EDIT_BITS;

// A spelling needs at most 35 bits (seven ASCII letters, five bits each).
// The low bits keep targets in their original syllable-ID order for each typo.
fn typo_key(spelling: &str) -> u64 {
    debug_assert!(spelling.len() <= MAX_TYPO_LEN && letters(spelling));
    spelling
        .bytes()
        .fold(0, |key, ch| (key << 5) | u64::from(ch - b'a' + 1))
        << VALUE_BITS
}

fn pinyin_edits() -> &'static [u64] {
    static INDEX: OnceLock<Box<[u64]>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = Vec::new();
        let mut variants = HashMap::new();
        for id in (0..).map(SyllableId::from_raw).map_while(|id| id) {
            let syllable = id.spelling();
            if !letters(syllable) {
                continue;
            }
            edits(syllable, false, |typo, edit| {
                if (2..=MAX_TYPO_LEN).contains(&typo.len()) {
                    variants.entry(typo_key(typo)).or_insert(edit);
                }
            });
            for (standard, variant, edit) in [
                ("ng", "gn", Edit::Common),
                ("ng", "mg", Edit::Common),
                ("ing", "ign", Edit::Common),
                ("ui", "uei", Edit::FullFinal),
                ("iu", "iou", Edit::FullFinal),
                ("un", "uen", Edit::FullFinal),
            ] {
                if let Some(initial) = syllable.strip_suffix(standard) {
                    // Only expand contracted finals, not the standalone syllables.
                    if (edit != Edit::FullFinal || !initial.is_empty())
                        && initial.len() + variant.len() <= MAX_TYPO_LEN
                    {
                        variants.insert(typo_key(&format!("{initial}{variant}")), edit);
                    }
                }
            }
            index.extend(
                variants
                    .drain()
                    .map(|(key, edit)| key | (u64::from(id.raw()) << EDIT_BITS) | edit as u64),
            );
        }
        index.sort_unstable();
        index.into_boxed_slice()
    })
}

fn corrected_syllables<'a>(
    index: &'a [u64],
    spelling: &str,
) -> impl Iterator<Item = (&'static str, Edit)> + use<'a> {
    let key = typo_key(spelling);
    let start = index.partition_point(|&entry| entry < key);
    index[start..]
        .iter()
        .copied()
        .take_while(move |entry| entry >> VALUE_BITS == key >> VALUE_BITS)
        .map(|entry| {
            let id = SyllableId::from_raw((entry >> EDIT_BITS) as u16).expect("indexed syllable");
            let edit = match entry & ((1 << EDIT_BITS) - 1) {
                value if value == Edit::FullFinal as u64 => Edit::FullFinal,
                value if value == Edit::Common as u64 => Edit::Common,
                value if value == Edit::Swap as u64 => Edit::Swap,
                _ => Edit::Other,
            };
            (id.spelling(), edit)
        })
}

#[derive(Clone, Copy)]
struct Step {
    edge: Edge<'static>,
    next: usize,
    edit: Edit,
}

struct ChineseSearch<'a, 'd> {
    keys: &'a str,
    lexicon: Dictionary<'d>,
    settings: &'a Settings,
    steps: Vec<Vec<Step>>,
    remaining_edits: Vec<usize>,
    budget: usize,
    complete: bool,
    hits: Vec<ChineseHit>,
}

#[derive(Clone)]
pub(super) struct ChineseHit {
    candidate: Candidate,
    full_final: bool,
    composition: Option<bool>,
}

pub(super) fn chinese<'d>(
    keys: &str,
    dicts: DictionarySet<'d>,
    settings: &Settings,
    complete: bool,
    allow_composition: bool,
    selected_prefix: &str,
    incremental: Option<&mut super::SentenceCache<'d>>,
) -> Vec<ChineseHit> {
    if keys.len() < 4
        || !keys
            .split('\'')
            .all(|part| !part.is_empty() && letters(part))
    {
        return Vec::new();
    }
    let Some(lexicon) = dicts.get(Kind::Chinese) else {
        return Vec::new();
    };
    let budget = (keys.bytes().filter(u8::is_ascii_lowercase).count() / 4).clamp(1, 2);
    let mut steps = vec![Vec::new(); keys.len()];
    let mut remaining_edits = vec![usize::MAX; keys.len() + 1];
    remaining_edits[keys.len()] = 0;
    let index = pinyin_edits();
    for start in (0..keys.len()).rev() {
        for end in start + 1..=keys.len().min(start + MAX_TYPO_LEN) {
            let spelling = &keys[start..end];
            if !letters(spelling) {
                break;
            }
            let next = end + usize::from(keys.as_bytes().get(end) == Some(&b'\''));
            let exact = SyllableId::from_spelling(spelling).map(|id| (id.spelling(), Edit::Exact));
            let corrected = corrected_syllables(index, spelling);
            for (syllable, edit) in exact.into_iter().chain(corrected) {
                let cost = usize::from(edit != Edit::Exact);
                if remaining_edits[next].saturating_add(cost) > budget {
                    continue;
                }
                steps[start].push(Step {
                    edge: Edge {
                        start,
                        end,
                        syllable,
                        kind: EdgeKind::Exact,
                        auxiliary: None,
                        fuzzy_groups: Default::default(),
                    },
                    next,
                    edit,
                });
                remaining_edits[start] = remaining_edits[start].min(remaining_edits[next] + cost);
            }
        }
    }
    let mut search = ChineseSearch {
        keys,
        lexicon,
        settings,
        steps,
        remaining_edits,
        budget,
        complete,
        hits: Vec::new(),
    };
    search.visit(0, &mut Vec::new(), &mut Vec::new());
    if allow_composition && !complete && search.hits.is_empty() && keys.len() >= 8 {
        search.compose(dicts, selected_prefix, incremental);
    }
    search.hits.sort_unstable_by(|a, b| {
        b.full_final.cmp(&a.full_final).then_with(|| {
            b.candidate
                .score
                .total_cmp(&a.candidate.score)
                .then_with(|| a.candidate.text.cmp(&b.candidate.text))
                .then_with(|| a.candidate.reading.cmp(&b.candidate.reading))
        })
    });
    search.hits
}

pub(super) fn filter_chinese_hits(
    mut hits: Vec<ChineseHit>,
    originals: &mut Vec<Candidate>,
    evidence: &mut crate::ranking::ChineseEvidence,
    key_count: usize,
    literal_chinese: bool,
    settings: &Settings,
) -> (Vec<Candidate>, usize) {
    if hits.is_empty() {
        return (Vec::new(), 0);
    }
    let mut seen = HashSet::new();
    hits.retain(|hit| {
        let entry = &hit.candidate;
        !seen.contains(&entry.text)
            && !originals.iter().any(|original| {
                original.text == entry.text
                    && (literal_chinese
                        || original.covered_keys == key_count
                        || original.covered_keys + 1 == key_count
                            && original.reading == entry.reading)
            })
            && seen.insert(entry.text.clone())
    });
    if hits.iter().any(|hit| hit.composition.is_some()) {
        let mut compositions: Vec<_> = evidence
            .compositions
            .iter()
            .filter_map(|&(index, eligible)| {
                originals
                    .get(index)
                    .map(|entry| (entry.score, false, index, eligible))
            })
            .chain(hits.iter().enumerate().filter_map(|(index, hit)| {
                hit.composition
                    .map(|eligible| (hit.candidate.score, true, index, eligible))
            }))
            .collect();
        // Corrections can provide the highest-scoring composition when the
        // literal reading needed an unfinished syllable or an initial.
        compositions.sort_unstable_by(|a, b| {
            (literal_chinese && a.1)
                .cmp(&(literal_chinese && b.1))
                .then_with(|| b.0.total_cmp(&a.0))
                .then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
        });
        let mut gate = super::chinese::CompositionLimit::new(&settings.ranking);
        let mut drop_original = Vec::new();
        let mut drop_hit = Vec::new();
        for (score, corrected, index, eligible) in compositions {
            if !gate.accept(score, eligible) {
                if corrected {
                    drop_hit.push(index);
                } else {
                    drop_original.push(index);
                }
            }
        }
        if !drop_original.is_empty() {
            evidence.protectable_candidates.retain_mut(|index| {
                if drop_original.contains(index) {
                    return false;
                }
                *index -= drop_original
                    .iter()
                    .filter(|&&removed| removed < *index)
                    .count();
                true
            });
            let mut index = 0;
            originals.retain(|entry| {
                let keep = !drop_original.contains(&index);
                if !keep {
                    evidence.weak_compositions.remove(&entry.text);
                }
                index += 1;
                keep
            });
        }
        let mut index = 0;
        hits.retain(|_| {
            let keep = !drop_hit.contains(&index);
            index += 1;
            keep
        });
    }
    let full_finals = hits.partition_point(|hit| hit.full_final);
    (
        hits.into_iter().map(|hit| hit.candidate).collect(),
        full_finals,
    )
}

#[derive(Clone, Copy, Default)]
struct CorrectionPath {
    quality: (usize, usize),
    edits: usize,
    last_edit: Option<usize>,
    parent: (usize, usize),
    step: usize,
}

impl<'d> ChineseSearch<'_, 'd> {
    fn compose(
        &mut self,
        dicts: DictionarySet<'d>,
        selected_prefix: &str,
        mut incremental: Option<&mut super::SentenceCache<'d>>,
    ) {
        // Limit the additional sentence decoder calls on a missed whole word.
        const BEAM: usize = 8;
        let end = self.keys.len();
        let mut paths = vec![Vec::<CorrectionPath>::new(); end + 1];
        paths[0].push(CorrectionPath::default());
        for start in 0..end {
            for index in 0..paths[start].len() {
                let path = paths[start][index];
                for (step_index, &step) in self.steps[start].iter().enumerate() {
                    let changed = step.edit != Edit::Exact;
                    let edits = path.edits + usize::from(changed);
                    if edits + self.remaining_edits[step.next] > self.budget
                        || changed && path.last_edit.is_some_and(|old| start - old < 4)
                        || step.next == end && edits == 0
                    {
                        continue;
                    }
                    let next = CorrectionPath {
                        quality: (path.quality.0 + edit_cost(step.edit), path.quality.1 + 1),
                        edits,
                        last_edit: if changed { Some(start) } else { path.last_edit },
                        parent: (start, index),
                        step: step_index,
                    };
                    // Keep the same stable order as sorting every arrival at
                    // this offset. Previously processed beams are immutable.
                    let incoming = &mut paths[step.next];
                    let insertion = incoming.partition_point(|old| old.quality <= next.quality);
                    if insertion < BEAM {
                        if incoming.len() == BEAM {
                            incoming.pop();
                        }
                        incoming.insert(insertion, next);
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        let mut path = Vec::new();
        let mut readings = Vec::new();
        for &finished in &paths[end] {
            path.clear();
            let mut node = finished;
            for _ in 0..finished.quality.1 {
                let (start, index) = node.parent;
                path.push(self.steps[start][node.step]);
                node = paths[start][index];
            }
            path.reverse();
            let spelling = path
                .iter()
                .map(|step| step.edge.syllable)
                .collect::<Vec<_>>()
                .join("'");
            if !seen.insert(spelling.clone()) {
                continue;
            }
            let changed = path
                .iter()
                .copied()
                .filter(|step| step.edit != Edit::Exact)
                .collect::<Vec<_>>();
            readings.push((spelling, changed, Vec::new()));
        }
        let mut order = (0..readings.len()).collect::<Vec<_>>();
        if let Some(cache) = incremental.as_deref() {
            // Decode the readings that can use an existing checkpoint first,
            // before a newly decoded branch can evict it.
            order.sort_by_cached_key(|&index| {
                std::cmp::Reverse(cache.matching_prefix(&readings[index].0))
            });
        }
        let mut cache = super::chinese::WordCache::for_corrections();
        for index in order {
            let (spelling, changed, hits) = &mut readings[index];
            let Ok(lattice) = pinyin::parse(spelling, self.settings) else {
                continue;
            };
            let (words, evidence) = super::chinese::query(
                &lattice,
                &[],
                self.lexicon,
                dicts,
                crate::auxiliary::Lookup::Off,
                selected_prefix,
                super::Budget {
                    limit: 3,
                    paged: false,
                },
                self.settings,
                true,
                false,
                false,
                None,
                Some(&mut cache),
                incremental.as_deref_mut(),
            );
            if !evidence.strong(&self.settings.ranking) {
                continue;
            }
            let detail = self.detail(changed);
            let penalty = self.penalty(changed);
            for (word_index, word) in words
                .into_iter()
                .enumerate()
                .filter(|(_, word)| word.covered_keys == spelling.len())
            {
                hits.push(ChineseHit {
                    candidate: corrected(
                        &word.text,
                        Language::Chinese,
                        &word.reading,
                        word.score - penalty,
                        self.keys,
                        detail.clone(),
                    ),
                    full_final: false,
                    composition: evidence
                        .compositions
                        .iter()
                        .find_map(|&(index, eligible)| (index == word_index).then_some(eligible)),
                });
            }
        }
        // Preserve the original order before ranking and deduplication.
        self.hits
            .extend(readings.into_iter().flat_map(|(_, _, hits)| hits));
    }

    fn detail(&self, changed: &[Step]) -> String {
        let edits = changed
            .iter()
            .map(|step| {
                let edge = step.edge;
                format!("{} → {}", &self.keys[edge.start..edge.end], edge.syllable)
            })
            .collect::<Vec<_>>()
            .join("、");
        format!("纠错 {edits}")
    }

    fn penalty(&self, changed: &[Step]) -> f32 {
        let cost: usize = changed.iter().map(|step| edit_cost(step.edit)).sum();
        (cost as f32 / 64.0) * self.settings.ranking.chinese_autocorrect_penalty as f32 / 1024.0
    }

    fn visit(&mut self, start: usize, path: &mut Vec<Edge<'static>>, changed: &mut Vec<Step>) {
        for i in 0..self.steps[start].len() {
            let step = self.steps[start][i];
            let modified = step.edit != Edit::Exact;
            if self.remaining_edits[step.next] + changed.len() + usize::from(modified) > self.budget
                || modified
                    && changed
                        .last()
                        .is_some_and(|last| start - last.edge.start < 4)
            {
                continue;
            }
            path.push(step.edge);
            if modified {
                changed.push(step);
            }
            let end = step.next == self.keys.len();
            let full_final =
                !changed.is_empty() && changed.iter().all(|step| step.edit == Edit::FullFinal);
            let longer = self
                .lexicon
                .zh_pattern(path, end && !changed.is_empty(), |word, _| {
                    if word.low_evidence()
                        || word.frequency <= 0.0
                        || self.complete
                            && !full_final
                            && word.frequency * 1_000_000.0
                                < self.settings.ranking.chinese_common_per_million as f32
                        || self.settings.chinese_script == ChineseScript::Simplified
                            && word.word.chars().any(crate::variants::traditional_only)
                    {
                        return;
                    }
                    let reading = path
                        .iter()
                        .map(|edge| edge.syllable)
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.hits.push(ChineseHit {
                        candidate: corrected(
                            word.word,
                            Language::Chinese,
                            &reading,
                            word.frequency.ln() - self.penalty(changed),
                            self.keys,
                            self.detail(changed),
                        ),
                        full_final,
                        composition: None,
                    });
                });
            if !end && longer.unwrap_or(false) {
                self.visit(step.next, path, changed);
            }
            if modified {
                changed.pop();
            }
            path.pop();
        }
    }
}

fn edit_cost(edit: Edit) -> usize {
    match edit {
        Edit::Exact => 0,
        Edit::FullFinal => 1,
        Edit::Common => 16,
        Edit::Swap => 48,
        Edit::Other => 64,
    }
}

fn corrected(
    text: &str,
    language: Language,
    reading: &str,
    score: f32,
    keys: &str,
    detail: String,
) -> Candidate {
    let mut entry = candidate(
        text,
        language,
        reading,
        CandidateSource::Autocorrect,
        score,
        keys.len(),
    );
    entry.annotation = Some(detail);
    entry
}
