use std::{
    collections::{BTreeMap, BTreeSet, hash_map::DefaultHasher},
    fmt::Write as _,
    fs,
    hash::{Hash, Hasher},
    path::Path,
    time::Duration,
};

use fusion_core::{Candidate, Language};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::cases::{Case, Check, rank};

#[derive(Default)]
pub(super) struct Tally {
    cases: usize,
    expected_outputs: usize,
    hits: [usize; 3],
    language_cases: usize,
    language_hits: usize,
    zh_cases: usize,
    zh_interference: usize,
    no_candidate: usize,
    passed: usize,
    elapsed: Vec<f64>,
    fingerprints: Vec<u64>,
}

impl Tally {
    pub(super) fn add(
        &mut self,
        case: &Case,
        candidates: &[Candidate],
        elapsed: Duration,
        passed: bool,
    ) {
        self.cases += 1;
        self.passed += usize::from(passed);
        self.elapsed.push(elapsed.as_secs_f64() * 1000.0);
        let first = candidates.first().map(|candidate| candidate.language);
        self.no_candidate += usize::from(first.is_none());
        if !matches!(case.check, Check::Absent9) {
            self.expected_outputs += 1;
            if let Some(rank) = rank(candidates, &case.expected) {
                for (hits, limit) in self.hits.iter_mut().zip([1, 3, 5]) {
                    *hits += usize::from(rank <= limit);
                }
            }
            if let Some(expected) = case.language {
                self.language_cases += 1;
                self.language_hits += usize::from(first == Some(expected));
            }
        }
        if case.dataset.starts_with("zh_") {
            self.zh_cases += 1;
            self.zh_interference += usize::from(first != Some(Language::Chinese));
        }
        let mut identity = DefaultHasher::new();
        (&case.dataset, &case.id).hash(&mut identity);
        if !case.private() {
            (
                &case.keys,
                &case.expected,
                (
                    &case.group.fuzzy,
                    case.group.aux,
                    &case.group.context,
                    &case.group.force,
                    &case.group.dict,
                ),
                &case.source,
                case.check,
                case.language.map(|language| language as u8),
                case.lane.map(|language| language as u8),
            )
                .hash(&mut identity);
            // Retain the original fingerprint for sets using the default.
            if !case.group.autocorrect {
                "autocorrect=0".hash(&mut identity);
            }
        }
        self.fingerprints.push(identity.finish());
    }

    pub(super) fn finish(mut self) -> Metrics {
        self.elapsed.sort_unstable_by(f64::total_cmp);
        self.fingerprints.sort_unstable();
        let mut fingerprint = DefaultHasher::new();
        self.fingerprints.hash(&mut fingerprint);
        let rate = |hits, total| (total > 0).then(|| hits as f64 * 100.0 / total as f64);
        let [top1, top3, top5] = self.hits.map(|hits| rate(hits, self.expected_outputs));
        let count = self.elapsed.len();
        let median =
            (count > 0).then(|| (self.elapsed[(count - 1) / 2] + self.elapsed[count / 2]) / 2.0);
        let p95 = (count > 0).then(|| self.elapsed[(count * 95).div_ceil(100) - 1]);
        Metrics {
            cases: self.cases,
            expected_outputs: self.expected_outputs,
            language_cases: self.language_cases,
            zh_cases: self.zh_cases,
            no_candidate: self.no_candidate,
            passed: self.passed,
            fingerprint: format!("{:016x}", fingerprint.finish()),
            top1,
            top3,
            top5,
            language_accuracy: rate(self.language_hits, self.language_cases),
            zh_interference: rate(self.zh_interference, self.zh_cases),
            median_ms: median,
            p95_ms: p95,
            pass_rate: rate(self.passed, self.cases),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Metrics {
    cases: usize,
    expected_outputs: usize,
    language_cases: usize,
    zh_cases: usize,
    no_candidate: usize,
    passed: usize,
    fingerprint: String,
    top1: Option<f64>,
    top3: Option<f64>,
    top5: Option<f64>,
    language_accuracy: Option<f64>,
    zh_interference: Option<f64>,
    median_ms: Option<f64>,
    p95_ms: Option<f64>,
    pass_rate: Option<f64>,
}

impl Metrics {
    fn values(&self) -> [Option<f64>; 8] {
        [
            self.top1,
            self.top3,
            self.top5,
            self.language_accuracy,
            self.zh_interference,
            self.median_ms,
            self.p95_ms,
            self.pass_rate,
        ]
    }
}

pub(super) fn failure(case: &Case, ranked: &[Candidate], lane: &[Candidate]) -> Value {
    if case.private() {
        return json!({"set": "feedback", "id": case.id});
    }
    fn candidates(values: &[Candidate]) -> Vec<Value> {
        values
            .iter()
            .take(9)
            .map(|candidate| {
                json!({"text": candidate.text, "language": candidate.language,
                   "reading": candidate.reading, "source": format!("{:?}", candidate.source)})
            })
            .collect()
    }
    json!({
        "set": case.dataset, "id": case.id, "source": case.source, "keys": case.keys,
        "expected": case.expected, "language": case.language, "check": format!("{:?}", case.check),
        "rank": rank(ranked, &case.expected), "check_rank": rank(lane, &case.expected),
        "context": case.group.context, "fuzzy": case.group.fuzzy, "aux": case.group.aux,
        "force": case.group.force, "candidates": candidates(ranked),
        "checked_lane": case.lane.map(|_| candidates(lane)),
    })
}

#[derive(Serialize, Deserialize)]
pub(super) struct Run {
    pub version: u32,
    pub scheme: String,
    pub dict: String,
    pub holdout: Option<String>,
    pub feedback_dict: String,
    #[serde(default)]
    pub languages: Option<String>,
    pub release: bool,
    pub settings_groups: usize,
    pub sets: BTreeMap<String, Metrics>,
    pub failures: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zh_compositions: Option<super::compositions::Stats>,
}

const COLUMNS: &str =
    "Top 1 | Top 3 | Top 5 | Language | ZH interference | Median ms | P95 ms | Check pass";

fn cells(values: [Option<f64>; 8], signed: bool) -> String {
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| match value {
            Some(value) if signed && matches!(index, 5 | 6) => format!("{value:+.4}"),
            Some(value) if signed => format!("{value:+.2} pp"),
            Some(value) if matches!(index, 5 | 6) => format!("{value:.4}"),
            Some(value) => format!("{value:.2}%"),
            None => "—".into(),
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

impl Run {
    pub(super) fn markdown(&self) -> String {
        let profile = if self.release { "release" } else { "debug" };
        let mut output = format!(
            "# Fusion IME evaluation\n\nScheme `{}`, dictionary `{}`, build `{profile}`, settings groups {}.\n\n",
            self.scheme, self.dict, self.settings_groups
        );
        if let Some(holdout) = &self.holdout {
            let _ = writeln!(output, "Chinese training holdout `{holdout}`.\n");
        }
        if let Some(languages) = &self.languages {
            let _ = writeln!(output, "Languages `{languages}`.\n");
        }
        let _ = writeln!(
            output,
            "Feedback dictionary mode `{}`.\n",
            self.feedback_dict
        );
        let _ = writeln!(output, "| Set | Cases | {COLUMNS} |");
        output.push_str("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
        for (set, metrics) in &self.sets {
            let _ = writeln!(
                output,
                "| {set} | {} | {} |",
                metrics.cases,
                cells(metrics.values(), false)
            );
        }
        output.push_str("\nTop-k checks compare output text in the merged list. Negative assertions are excluded from top-k and language denominators. Language accuracy uses known labels. ZH interference includes missing first candidates in Chinese sets. Check pass applies the row's rank and candidate lane.\n");
        if let Some(stats) = &self.zh_compositions {
            stats.markdown(&mut output);
        }
        output
    }

    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let path = if path.is_dir() {
            path.join("run.json")
        } else {
            path.to_path_buf()
        };
        let contents = fs::read(&path).map_err(|error| super::path_error(&path, error))?;
        let run: Self =
            serde_json::from_slice(&contents).map_err(|error| super::path_error(&path, error))?;
        if run.version != 1 {
            return Err(super::path_error(&path, "unsupported run format"));
        }
        Ok(run)
    }

    pub(super) fn diff(&self, second: &Self) -> String {
        let mut output = format!(
            "# Evaluation change (run 2 minus run 1)\n\n{} / {} → {} / {}\n\n",
            self.scheme, self.dict, second.scheme, second.dict
        );
        if self.release != second.release {
            output.push_str(
                "Build profiles differ. Use release runs for performance comparisons.\n\n",
            );
        }
        if self.holdout != second.holdout {
            output.push_str("Chinese training holdout differs between runs.\n\n");
        }
        let _ = writeln!(output, "| Set | Cases (1 → 2) | {COLUMNS} | Same cases |");
        output.push_str("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|\n");
        for set in self
            .sets
            .keys()
            .chain(second.sets.keys())
            .collect::<BTreeSet<_>>()
        {
            match (self.sets.get(set), second.sets.get(set)) {
                (Some(a), Some(b)) => {
                    let first = a.values();
                    let last = b.values();
                    let delta = std::array::from_fn(|index| Some(last[index]? - first[index]?));
                    let _ = writeln!(
                        output,
                        "| {set} | {} → {} | {} | {} |",
                        a.cases,
                        b.cases,
                        cells(delta, true),
                        if a.fingerprint == b.fingerprint {
                            "yes"
                        } else {
                            "no"
                        }
                    );
                }
                (Some(a), None) => {
                    let _ = writeln!(
                        output,
                        "| {set} | {} → — | {} | no |",
                        a.cases,
                        cells([None; 8], true)
                    );
                }
                (None, Some(b)) => {
                    let _ = writeln!(
                        output,
                        "| {set} | — → {} | {} | no |",
                        b.cases,
                        cells([None; 8], true)
                    );
                }
                (None, None) => unreachable!(),
            }
        }
        output
    }
}
