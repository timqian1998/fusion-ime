use std::{
    env,
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use fusion_cli::DictionaryPack;
use fusion_core::{Engine, InputMode, LanguageOptions, Settings, dictionary::Kind};
use fusion_session::{Context, Key, Modifiers, Session};
use serde::{Deserialize, Serialize};

pub(super) mod long;

pub(super) const INPUTS: &str = include_str!("../../../data/latency_inputs.tsv");
const BUDGET: &str = include_str!("../../../data/latency_budget.json");
const WARMUPS: usize = 2;
const SAMPLES: usize = 12;
const REPORT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Scheme {
    Quanpin,
    Xiaohe,
    Weiruan,
}

impl Scheme {
    pub(super) const ALL: [Self; 3] = [Self::Quanpin, Self::Xiaohe, Self::Weiruan];

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Quanpin => "quanpin",
            Self::Xiaohe => "xiaohe",
            Self::Weiruan => "weiruan",
        }
    }

    pub(super) fn input_mode(self) -> InputMode {
        match self {
            Self::Quanpin => InputMode::default(),
            Self::Xiaohe | Self::Weiruan => InputMode::Shuangpin {
                scheme_id: self.id().into(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Languages {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "zh-en")]
    ChineseEnglish,
    #[serde(rename = "zh")]
    Chinese,
}

impl Languages {
    pub(super) const ALL: [Self; 3] = [Self::All, Self::ChineseEnglish, Self::Chinese];

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::ChineseEnglish => "zh-en",
            Self::Chinese => "zh",
        }
    }

    pub(super) fn options(self) -> LanguageOptions {
        LanguageOptions {
            english: self != Self::Chinese,
            japanese: self == Self::All,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Input {
    scheme: Option<Scheme>,
    pub keys: String,
    pub context: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    p95_ms: f64,
    max_ms: f64,
    per_key_p50_ms: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Stats {
    p50_ms: f64,
    p95_ms: f64,
    max_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeyTiming {
    input: String,
    context: String,
    position: usize,
    key: char,
    p50_ms: f64,
    max_ms: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Attempt {
    samples: usize,
    stats: Stats,
    slowest_keys: Vec<KeyTiming>,
    highest_key_p50: KeyTiming,
    violations: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Combination {
    scheme: Scheme,
    languages: Languages,
    attempts: Vec<Attempt>,
}

impl Combination {
    fn label(&self) -> String {
        format!("{}/{}", self.scheme.id(), self.languages.id())
    }

    fn final_attempt(&self) -> &Attempt {
        self.attempts.last().expect("at least one attempt")
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Report {
    version: u32,
    warmup_passes: usize,
    sample_passes: usize,
    inputs: Vec<Input>,
    budget: Budget,
    combinations: Vec<Combination>,
}

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    let long_guard = matches!(args.as_slice(), [flag] if flag == "--long-guard");
    let budget_path = match args.as_slice() {
        [] => None,
        [_] if long_guard => None,
        [flag] if flag == "--long" => return long::run(false),
        [flag, details] if flag == "--long" && details == "--details" => return long::run(true),
        [flag] if flag == "-h" || flag == "--help" => {
            println!(
                "Usage: fusion-cli latency [--budget PATH | --long [--details] | --long-guard]\nUses FUSION_IME_HOME/dict. The default guard saves JSON under FUSION_IME_HOME/latency. --long compares blank and learned memory with and without a temporary journal. --details adds per-key timings on stderr. --long-guard checks typing with a populated journal."
            );
            return Ok(());
        }
        [flag, path] if flag == "--budget" => Some(Path::new(path)),
        _ => return Err("expected --budget PATH, --long [--details] or --long-guard".into()),
    };
    let home = PathBuf::from(
        env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?,
    );
    let dictionary = home.join("dict");
    if !complete_dictionary(&dictionary)? {
        println!("跳过耗时守门：没有完整词典");
        return Ok(());
    }

    let budget_text = budget_path
        .map(|path| fs::read_to_string(path).map_err(|error| path_error(path, error)))
        .transpose()?;
    let budget = parse_budget(budget_text.as_deref().unwrap_or(BUDGET))?;
    // Load once, outside the timers. DictionaryPack reads the files without writing to them.
    let pack = DictionaryPack::load(&dictionary)?;
    if long_guard {
        return long::guard(&home, &pack, budget);
    }
    let inputs = parse_inputs(INPUTS)?;
    let combinations = Scheme::ALL
        .into_iter()
        .flat_map(|scheme| {
            Languages::ALL.map(|languages| benchmark(&pack, &inputs, scheme, languages, budget))
        })
        .collect();
    let report = Report {
        version: REPORT_VERSION,
        warmup_passes: WARMUPS,
        sample_passes: SAMPLES,
        inputs,
        budget,
        combinations,
    };
    print_report(&report);
    let directory = home.join("latency");
    match previous_report(&directory, &report) {
        Ok(Some((path, previous))) => {
            println!("Previous result: {}", path.display());
            compare(&report, &previous);
        }
        Ok(None) => {}
        Err(error) => eprintln!("Could not read previous latency result: {error}"),
    }
    println!(
        "Latency result: {}",
        save_report(&directory, &report)?.display()
    );
    if report
        .combinations
        .iter()
        .any(|combination| !combination.final_attempt().violations.is_empty())
    {
        return Err("latency budget exceeded after retry".into());
    }
    Ok(())
}

pub(super) fn complete_dictionary(directory: &Path) -> Result<bool, String> {
    for kind in Kind::ALL.into_iter().filter(|kind| !kind.is_optional()) {
        let path = directory.join(kind.file_name());
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(path_error(&path, error)),
        }
    }
    Ok(true)
}

pub(super) fn parse_inputs(text: &str) -> Result<Vec<Input>, String> {
    let mut inputs = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let error = |message| format!("latency_inputs.tsv:{}: {message}", index + 1);
        let mut fields = line.splitn(3, '\t');
        let scheme = match fields.next() {
            Some("all") => None,
            Some("quanpin") => Some(Scheme::Quanpin),
            Some("xiaohe") => Some(Scheme::Xiaohe),
            Some("weiruan") => Some(Scheme::Weiruan),
            _ => return Err(error("expected all, quanpin, xiaohe or weiruan")),
        };
        let keys = fields.next().ok_or_else(|| error("missing input"))?;
        if keys.trim().is_empty()
            || !keys
                .bytes()
                .all(|key| key.is_ascii_graphic() || key == b' ')
        {
            return Err(error("expected printable ASCII keys"));
        }
        let context = match fields.next() {
            None | Some("") => String::new(),
            Some(text) => {
                serde_json::from_str(text).map_err(|_| error("invalid context string"))?
            }
        };
        let input = Input {
            scheme,
            keys: keys.into(),
            context,
        };
        if inputs.contains(&input) {
            return Err(error("duplicate input"));
        }
        inputs.push(input);
    }
    for scheme in Scheme::ALL {
        if !inputs.iter().any(|input| applies(input, scheme)) {
            return Err(format!(
                "latency_inputs.tsv has no inputs for {}",
                scheme.id()
            ));
        }
    }
    Ok(inputs)
}

pub(super) fn applies(input: &Input, scheme: Scheme) -> bool {
    input.scheme.is_none() || input.scheme == Some(scheme)
}

fn parse_budget(text: &str) -> Result<Budget, String> {
    let budget: Budget = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if [budget.p95_ms, budget.max_ms, budget.per_key_p50_ms]
        .into_iter()
        .any(|limit| !limit.is_finite() || limit <= 0.0)
    {
        return Err("latency budgets must be positive and finite".into());
    }
    Ok(budget)
}

fn benchmark(
    pack: &DictionaryPack,
    inputs: &[Input],
    scheme: Scheme,
    languages: Languages,
    budget: Budget,
) -> Combination {
    let mut engine = Engine::new(Settings {
        input_mode: scheme.input_mode(),
        languages: languages.options(),
        ..Settings::default()
    });
    engine.attach_dictionaries(pack.views());
    let mut combination = Combination {
        scheme,
        languages,
        attempts: Vec::new(),
    };
    combination.attempts = measure_with_retry(&combination.label(), || {
        measure(&mut engine, inputs, scheme, budget)
    });
    combination
}

fn replay(engine: &mut Engine<'_>, input: &Input, mut record: impl FnMut(usize, f64)) {
    let mut session = Session::default();
    let mut document = input.context.clone();
    for (index, key) in input.keys.chars().enumerate() {
        let before = Context {
            before: Some(&document),
            // Keep repeated trials independent of selections made during earlier passes.
            allow_learning: false,
        };
        let start = Instant::now();
        let view = session.key(engine, Key::Character(key), Modifiers::default(), before);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;
        record(index, elapsed_ms);
        if view.handled {
            document.push_str(view.commit);
        } else {
            document.push(key);
        }
    }
    session.clear(engine);
}

fn measure(engine: &mut Engine<'_>, inputs: &[Input], scheme: Scheme, budget: Budget) -> Attempt {
    let cases: Vec<_> = inputs
        .iter()
        .filter(|input| applies(input, scheme))
        .collect();
    for _ in 0..WARMUPS {
        for input in &cases {
            replay(engine, input, |_, _| {});
        }
    }
    let mut timings: Vec<_> = cases
        .iter()
        .map(|input| {
            (0..input.keys.len())
                .map(|_| Vec::with_capacity(SAMPLES))
                .collect::<Vec<_>>()
        })
        .collect();
    for _ in 0..SAMPLES {
        for (input, keys) in cases.iter().zip(&mut timings) {
            replay(engine, input, |index, ms| keys[index].push(ms));
        }
    }
    summarize(&cases, timings, budget)
}

fn nearest_rank(sorted: &[f64], percent: usize) -> f64 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

fn summarize(cases: &[&Input], timings: Vec<Vec<Vec<f64>>>, budget: Budget) -> Attempt {
    let mut samples = Vec::new();
    let mut keys = Vec::new();
    for (input, timings) in cases.iter().zip(timings) {
        for (index, (key, mut times)) in input.keys.chars().zip(timings).enumerate() {
            times.sort_unstable_by(f64::total_cmp);
            samples.extend(&times);
            keys.push(KeyTiming {
                input: input.keys.clone(),
                context: input.context.clone(),
                position: index + 1,
                key,
                p50_ms: nearest_rank(&times, 50),
                max_ms: *times.last().expect("key has samples"),
            });
        }
    }
    samples.sort_unstable_by(f64::total_cmp);
    let stats = Stats {
        p50_ms: nearest_rank(&samples, 50),
        p95_ms: nearest_rank(&samples, 95),
        max_ms: *samples.last().expect("combination has samples"),
    };
    let highest_key_p50 = keys
        .iter()
        .max_by(|a, b| a.p50_ms.total_cmp(&b.p50_ms))
        .expect("combination has keys")
        .clone();
    keys.sort_by(|a, b| b.max_ms.total_cmp(&a.max_ms));
    keys.truncate(5);
    let violations = budget.violations(stats, &highest_key_p50);
    Attempt {
        samples: samples.len(),
        stats,
        slowest_keys: keys,
        highest_key_p50,
        violations,
    }
}

impl Budget {
    fn violations(self, stats: Stats, highest_key_p50: &KeyTiming) -> Vec<String> {
        [
            ("P95", stats.p95_ms, self.p95_ms),
            ("max", stats.max_ms, self.max_ms),
            ("per-key P50", highest_key_p50.p50_ms, self.per_key_p50_ms),
        ]
        .into_iter()
        .filter(|&(_, actual, limit)| actual > limit)
        .map(|(name, actual, limit)| format!("{name} {actual:.2} ms > {limit:.2} ms"))
        .collect()
    }
}

fn measure_with_retry(label: &str, mut measure: impl FnMut() -> Attempt) -> Vec<Attempt> {
    let first = measure();
    if first.violations.is_empty() {
        return vec![first];
    }
    println!(
        "{label} exceeded budget ({}); retrying once.",
        first.violations.join(", ")
    );
    print_keys(&first);
    vec![first, measure()]
}

fn print_report(report: &Report) {
    println!(
        "Keystroke latency (ms, {} warmup passes, {} sample passes)",
        WARMUPS, SAMPLES
    );
    println!(
        "{:<16} {:>7} {:>8} {:>8} {:>8} {:>11}  Result",
        "Combination", "Samples", "P50", "P95", "Max", "Key P50 max"
    );
    for result in &report.combinations {
        let attempt = result.final_attempt();
        let status = match (attempt.violations.is_empty(), result.attempts.len()) {
            (true, 1) => "PASS",
            (true, _) => "PASS (retry)",
            (false, _) => "FAIL (retry)",
        };
        println!(
            "{:<16} {:>7} {:>8.2} {:>8.2} {:>8.2} {:>11.2}  {status}",
            result.label(),
            attempt.samples,
            attempt.stats.p50_ms,
            attempt.stats.p95_ms,
            attempt.stats.max_ms,
            attempt.highest_key_p50.p50_ms
        );
    }
    for result in &report.combinations {
        let attempt = result.final_attempt();
        println!("{} slowest keys:", result.label());
        if !attempt.violations.is_empty() {
            println!("  Exceeded budget: {}", attempt.violations.join(", "));
        }
        print_keys(attempt);
    }
}

fn print_keys(attempt: &Attempt) {
    let print_key = |key: &KeyTiming| {
        let context = if key.context.is_empty() {
            String::new()
        } else {
            format!(" after {:?}", key.context)
        };
        println!(
            "  {:?} #{} {:?}{context}: max {:.2} ms, P50 {:.2} ms",
            key.input, key.position, key.key, key.max_ms, key.p50_ms
        );
    };
    for key in &attempt.slowest_keys {
        print_key(key);
    }
    if !attempt.slowest_keys.iter().any(|key| {
        let highest = &attempt.highest_key_p50;
        key.input == highest.input
            && key.context == highest.context
            && key.position == highest.position
    }) {
        println!("  Highest per-key P50:");
        print_key(&attempt.highest_key_p50);
    }
}

fn path_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

fn previous_report(directory: &Path, report: &Report) -> Result<Option<(PathBuf, Report)>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(path_error(directory, error)),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(|error| path_error(directory, error))?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("run-"))
        {
            paths.push(path);
        }
    }
    paths.sort_unstable();
    for path in paths.into_iter().rev() {
        let bytes = fs::read(&path).map_err(|error| path_error(&path, error))?;
        let previous: Report =
            serde_json::from_slice(&bytes).map_err(|error| path_error(&path, error))?;
        if previous.version == report.version
            && previous.warmup_passes == report.warmup_passes
            && previous.sample_passes == report.sample_passes
            && previous.inputs == report.inputs
        {
            return Ok(Some((path, previous)));
        }
    }
    Ok(None)
}

fn compare(current: &Report, previous: &Report) {
    for result in &current.combinations {
        let Some(old_result) = previous
            .combinations
            .iter()
            .find(|old| old.scheme == result.scheme && old.languages == result.languages)
        else {
            continue;
        };
        let Some(old) = old_result.attempts.last() else {
            continue;
        };
        let now = result.final_attempt();
        for (metric, previous_ms, current_ms) in [
            ("P50", old.stats.p50_ms, now.stats.p50_ms),
            ("P95", old.stats.p95_ms, now.stats.p95_ms),
            ("max", old.stats.max_ms, now.stats.max_ms),
            (
                "highest key P50",
                old.highest_key_p50.p50_ms,
                now.highest_key_p50.p50_ms,
            ),
        ] {
            if previous_ms > 0.0 && current_ms > previous_ms * 1.30 {
                let change = (current_ms / previous_ms - 1.0) * 100.0;
                println!(
                    "Warning: {} {metric} increased {change:.1}% ({previous_ms:.2} -> {current_ms:.2} ms).",
                    result.label()
                );
            }
        }
    }
}

fn save_report(directory: &Path, report: &Report) -> Result<PathBuf, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    let id = format!(
        "run-{:020}-{:09}-{}",
        now.as_secs(),
        now.subsec_nanos(),
        std::process::id()
    );
    let path = directory.join(format!("{id}.json"));
    let temporary = directory.join(format!("{id}.tmp"));
    let json = serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?;
    fs::create_dir_all(directory).map_err(|error| path_error(directory, error))?;
    // Publish a complete report at once so concurrent self-checks never read partial JSON.
    let saved = fs::write(&temporary, json)
        .map_err(|error| path_error(&temporary, error))
        .and_then(|()| fs::rename(&temporary, &path).map_err(|error| path_error(&path, error)));
    if let Err(error) = saved {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(path)
}

#[cfg(test)]
mod tests;
