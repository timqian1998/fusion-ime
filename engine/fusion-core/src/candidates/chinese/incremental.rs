use std::{borrow::Cow, collections::VecDeque, mem::size_of_val};

use crate::{
    dictionary::WordId,
    pinyin::{EdgeKind, FuzzyGroups},
};

use super::{Opening, Phonetics, Position, WordGraph, learned::Phrase};

pub(crate) const MIN_KEYS: usize = 24;
const TAIL_KEYS: usize = 12;
const CHECKPOINT_INTERVAL: usize = 8;
const MAX_BYTES: usize = 384 * 1024;
const BRANCH_BYTES: usize = 128 * 1024;

/// Every lattice offset and suffix-cost entry touched before a checkpoint.
#[derive(Clone, Copy, Default)]
pub(super) struct Dependencies {
    pub inspected: usize,
    pub end: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Gates<'a> {
    pub cheapest: &'a [usize],
    pub max_cost: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Allowance {
    Unreachable,
    OverBudget,
    Cost(usize),
}

impl Gates<'_> {
    fn allowances(self, end: usize) -> impl Iterator<Item = Allowance> {
        self.cheapest[..=end].iter().map(move |&cost| {
            if cost == usize::MAX {
                Allowance::Unreachable
            } else if self.max_cost == usize::MAX {
                Allowance::Cost(usize::MAX)
            } else if let Some(limit) = self.max_cost.checked_sub(cost) {
                Allowance::Cost(limit)
            } else {
                Allowance::OverBudget
            }
        })
    }
}

impl Dependencies {
    pub(super) fn include(&mut self, other: Self) {
        self.inspected = self.inspected.max(other.inspected);
        self.end = self.end.max(other.end);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Mode {
    quality: usize,
    previous_word: Option<WordId>,
    beam: usize,
    alternatives: bool,
    openings: bool,
    model: super::sentence::Scoring,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct EdgeDependency {
    syllable: &'static str,
    fuzzy_groups: FuzzyGroups,
    start: u16,
    end: u16,
    next: u16,
    kind: EdgeKind,
    auxiliary: bool,
}

struct Checkpoint<'d> {
    offset: usize,
    dependencies: Dependencies,
    mode: Mode,
    bytes: usize,
    keys: String,
    edges: Vec<EdgeDependency>,
    allowances: Vec<Allowance>,
    learned: Vec<Phrase>,
    frontier: Vec<Position<'d>>,
    prefixes: Vec<Opening<'d>>,
}

fn edges<'a>(
    graph: &'a WordGraph<'_, '_, '_>,
    inspected: usize,
) -> impl Iterator<Item = EdgeDependency> + 'a {
    (0..inspected).flat_map(|offset| {
        graph
            .lattice
            .edges_from(offset)
            .iter()
            .filter(|edge| Phonetics::edge(graph.lattice, edge).quality <= graph.max_quality)
            .map(|edge| EdgeDependency {
                syllable: edge.syllable,
                fuzzy_groups: edge.fuzzy_groups,
                // Compositions are limited to 128 keys, with at most one
                // expanded spelling per typed key in the correction lattice.
                start: edge.start.try_into().expect("checkpoint edge start"),
                end: edge.end.try_into().expect("checkpoint edge end"),
                next: graph
                    .lattice
                    .next_offset(edge)
                    .try_into()
                    .expect("checkpoint edge advance"),
                kind: edge.kind,
                auxiliary: edge.auxiliary.is_some(),
            })
    })
}

fn learned_before<'a>(graph: &'a WordGraph<'_, '_, '_>, mode: Mode, offset: usize) -> &'a [Phrase] {
    if mode.quality != 0 {
        return &[];
    }
    &graph.learned[..graph
        .learned
        .partition_point(|phrase| phrase.start < offset)]
}

#[derive(Default)]
struct Checkpoints<'d> {
    entries: VecDeque<Checkpoint<'d>>,
    bytes: usize,
}

impl<'d> Checkpoints<'d> {
    fn remove(&mut self, index: usize) -> Checkpoint<'d> {
        let entry = self
            .entries
            .remove(index)
            .expect("selected checkpoint exists");
        self.bytes -= entry.bytes;
        entry
    }

    fn insert(&mut self, checkpoint: Checkpoint<'d>, budget: usize) {
        while self.bytes + checkpoint.bytes > budget || self.entries.len() >= 24 {
            self.bytes -= self
                .entries
                .pop_front()
                .expect("checkpoint budget exceeded")
                .bytes;
        }
        self.bytes += checkpoint.bytes;
        self.entries.push_back(checkpoint);
    }

    fn discard_stale_learned(&mut self, graph: &WordGraph<'_, '_, 'd>, mode: Mode, offset: usize) {
        self.entries.retain(|entry| {
            // Keep alternate spellings and other decoder modes. On the same
            // spelling, snapshots with outdated learned scores cannot replay.
            let stale = entry.mode == mode
                && entry.offset <= offset
                && !entry.learned.is_empty()
                && graph.lattice.keys().starts_with(&entry.keys)
                && learned_before(graph, mode, entry.offset) != entry.learned;
            if stale {
                self.bytes -= entry.bytes;
            }
            !stale
        });
    }
}

pub(crate) struct Cache<'d> {
    recent: Checkpoints<'d>,
    branches: Option<Checkpoints<'d>>,
    #[cfg(test)]
    pub(super) word_model_replays: usize,
}

impl<'d> Cache<'d> {
    pub(crate) fn new() -> Self {
        Self {
            recent: Checkpoints::default(),
            branches: None,
            #[cfg(test)]
            word_model_replays: 0,
        }
    }

    pub(crate) fn for_corrections() -> Self {
        Self {
            branches: Some(Checkpoints::default()),
            ..Self::new()
        }
    }

    fn recent_budget(&self) -> usize {
        if self.branches.is_some() {
            2 * MAX_BYTES
        } else {
            MAX_BYTES
        }
    }

    pub(crate) fn matching_prefix(&self, keys: &str) -> usize {
        self.recent
            .entries
            .iter()
            .chain(self.branches.iter().flat_map(|group| &group.entries))
            .filter(|entry| entry.dependencies.end < keys.len() && keys.starts_with(&entry.keys))
            .map(|entry| entry.offset)
            .max()
            .unwrap_or(0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn replay<'a, 'k>(
        &'a mut self,
        graph: &'a WordGraph<'a, 'k, 'd>,
        gates: Gates<'a>,
        beam: usize,
        alternatives: bool,
        openings: bool,
        model: super::sentence::Scoring,
        positions: &mut [Position<'d>],
        prefixes: &mut Vec<Opening<'d>>,
    ) -> Replay<'a, 'k, 'd> {
        let mode = Mode {
            quality: graph.max_quality,
            previous_word: graph.previous_word,
            beam,
            alternatives,
            openings,
            model,
        };
        let end = graph.lattice.keys().len();
        let mut best = None;
        let mut offset = 0;
        for (recent, group) in std::iter::once((true, &self.recent))
            .chain(self.branches.iter().map(|group| (false, group)))
        {
            for (index, saved) in group.entries.iter().enumerate().rev() {
                if saved.offset > offset
                    && saved.mode == mode
                    && saved.dependencies.end < end
                    && graph.lattice.keys().starts_with(&saved.keys)
                    && gates
                        .allowances(saved.dependencies.end)
                        .eq(saved.allowances.iter().copied())
                    && edges(graph, saved.dependencies.inspected).eq(saved.edges.iter().copied())
                    && learned_before(graph, mode, saved.offset) == saved.learned
                {
                    best = Some((recent, index));
                    offset = saved.offset;
                }
            }
        }
        let mut dependencies = Dependencies::default();
        let mut supersede_recent = false;
        if let Some((recent, index)) = best {
            #[cfg(test)]
            if mode.model == super::sentence::Scoring::WittenBell {
                self.word_model_replays += 1;
            }
            let (group, budget) = self.group(recent);
            let checkpoint = group.remove(index);
            dependencies = checkpoint.dependencies;
            positions[offset..offset + checkpoint.frontier.len()]
                .clone_from_slice(&checkpoint.frontier);
            prefixes.clone_from(&checkpoint.prefixes);
            group.insert(checkpoint, budget);
            supersede_recent = recent;
        }
        Replay {
            cache: self,
            graph,
            gates,
            mode,
            offset,
            dependencies,
            target: (end - TAIL_KEYS) / CHECKPOINT_INTERVAL * CHECKPOINT_INTERVAL,
            supersede_recent,
        }
    }

    fn group(&mut self, recent: bool) -> (&mut Checkpoints<'d>, usize) {
        if recent {
            let budget = self.recent_budget();
            (&mut self.recent, budget)
        } else {
            (
                self.branches.as_mut().expect("branch cache enabled"),
                BRANCH_BYTES,
            )
        }
    }
}

pub(super) struct Replay<'a, 'k, 'd> {
    cache: &'a mut Cache<'d>,
    graph: &'a WordGraph<'a, 'k, 'd>,
    gates: Gates<'a>,
    mode: Mode,
    offset: usize,
    dependencies: Dependencies,
    target: usize,
    supersede_recent: bool,
}

impl<'d> Replay<'_, '_, 'd> {
    pub(super) fn offset(&self) -> usize {
        self.offset
    }

    pub(super) fn dependencies(&self) -> Dependencies {
        self.dependencies
    }

    pub(super) fn save(
        &mut self,
        offset: usize,
        dependencies: Dependencies,
        positions: &[Position<'d>],
        prefixes: &[Opening<'d>],
    ) {
        // Terminal edges/direct words receive special treatment by the decoder.
        // A checkpoint cannot contain any work from that part of the lattice.
        let recent = offset == self.target;
        // Keep earlier common prefixes of corrected readings even when
        // their near-tail checkpoints are evicted by other spellings.
        let branch = self.cache.branches.is_some()
            && offset % (2 * CHECKPOINT_INTERVAL) == CHECKPOINT_INTERVAL
            && offset < self.target;
        if !(recent || branch)
            || offset <= self.offset
            || dependencies.end >= self.graph.lattice.keys().len()
            || dependencies.end < offset
        {
            return;
        }
        let frontier = &positions[offset..=dependencies.end];
        let edge_count = edges(self.graph, dependencies.inspected).count();
        let learned = learned_before(self.graph, self.mode, offset);
        let bytes = size_of_val(frontier)
            + size_of_val(prefixes)
            + dependencies.end
            + edge_count * size_of::<EdgeDependency>()
            + (dependencies.end + 1) * size_of::<Allowance>()
            + size_of_val(learned)
            + learned
                .iter()
                .map(|phrase| phrase.text.len() + phrase.reading.len())
                .sum::<usize>()
            + frontier
                .iter()
                .map(|position| {
                    size_of_val(position.paths.as_slice())
                        + position
                            .paths
                            .iter()
                            .map(|path| {
                                let text = match &path.text {
                                    Cow::Owned(text) => text.len(),
                                    Cow::Borrowed(_) => 0,
                                };
                                let reading = match &path.reading {
                                    Cow::Owned(reading) => reading.len(),
                                    Cow::Borrowed(_) => 0,
                                };
                                text + reading
                            })
                            .sum::<usize>()
                })
                .sum::<usize>();
        let primary = self.cache.branches.is_none();
        let (group, budget) = self.cache.group(recent);
        if bytes > budget {
            return;
        }
        if recent && self.supersede_recent {
            // A later checkpoint on the same path supersedes the one we just
            // moved to the back of the queue.
            group.remove(group.entries.len() - 1);
        }
        if primary && self.mode.quality == 0 && !learned.is_empty() {
            group.discard_stale_learned(self.graph, self.mode, offset);
        }
        let mut stored_edges = Vec::with_capacity(edge_count);
        stored_edges.extend(edges(self.graph, dependencies.inspected));
        group.insert(
            Checkpoint {
                offset,
                dependencies,
                mode: self.mode,
                bytes,
                keys: self.graph.lattice.keys()[..dependencies.end].to_owned(),
                edges: stored_edges,
                allowances: self.gates.allowances(dependencies.end).collect(),
                learned: learned.to_vec(),
                frontier: frontier.to_vec(),
                prefixes: prefixes.to_vec(),
            },
            budget,
        );
    }
}
