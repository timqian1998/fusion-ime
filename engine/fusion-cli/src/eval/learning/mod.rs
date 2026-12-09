use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Engine, InputMode, Language, Query, Settings, dictionary::Kind, ranking::LearningKind,
};
use serde::Serialize;

use crate::eval::{cases, holdout_id, path_error, save_report};

mod data;
mod phrases;
mod replay;

use data::{Pair, Sentence};
use replay::Attempt;

const SCHEMES: [&str; 3] = ["quanpin", "xiaohe", "weiruan"];
const HELP: &str = "Usage: fusion-cli eval-learning [--phrases] [--dev PATH] [--dict-dir PATH] [--words PATH] [--t09-sets PATH]\nDefaults in FUSION_IME_HOME: experiments/t28/dev.tsv, eval/holdout/dict, eval/holdout/t27-sets/zh_words.tsv, eval/holdout/t27-sets";

fn settings(scheme: &str) -> Settings {
    Settings {
        input_mode: if scheme == "quanpin" {
            InputMode::FullPinyin
        } else {
            InputMode::Shuangpin {
                scheme_id: scheme.into(),
            }
        },
        ..Settings::default()
    }
}

pub(crate) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    if args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    let home = PathBuf::from(
        env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?,
    );
    let mut paths = BTreeMap::new();
    let mut phrases = false;
    let mut args = args.into_iter();
    while let Some(option) = args.next() {
        if option == "--phrases" && !phrases {
            phrases = true;
            continue;
        }
        let Some(name @ ("--dev" | "--dict-dir" | "--words" | "--t09-sets")) = option.to_str()
        else {
            return Err("unexpected learning evaluation option".into());
        };
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {name}"))?;
        if paths
            .insert(name.to_owned(), PathBuf::from(value))
            .is_some()
        {
            return Err(format!("duplicate option {name}"));
        }
    }
    let mut path = |flag, default| paths.remove(flag).unwrap_or_else(|| home.join(default));
    let dev = path("--dev", "experiments/t28/dev.tsv");
    let dict = path("--dict-dir", "eval/holdout/dict");
    let words = path("--words", "eval/holdout/t27-sets/zh_words.tsv");
    let t09_sets = path("--t09-sets", "eval/holdout/t27-sets");
    if !words.is_file() || words.file_name().is_some_and(|name| name == "feedback.tsv") {
        return Err(path_error(
            &words,
            "expected the public T09 Chinese word TSV",
        ));
    }
    let pack = DictionaryPack::load(&dict)?;
    let holdout =
        holdout_id(&pack).ok_or("learning evaluation requires a Chinese holdout dictionary")?;
    let rows = data::load(&dev, &holdout)?;
    let chinese = pack
        .views()
        .get(Kind::Chinese)
        .ok_or("missing Chinese lexicon")?;
    let root = home.join("eval/learning");
    let scratch = Scratch::new(&root)?;
    if phrases {
        return phrases::run(&rows, &holdout, &pack, &words, &t09_sets, &root, &scratch.0);
    }
    let pairs = data::partition(&rows, chinese)?;
    let mut runs = Vec::new();
    for (scheme, name) in SCHEMES.into_iter().enumerate() {
        eprintln!("Evaluating {name} with fresh temporary learning files");
        runs.push(evaluate(scheme, &rows, &pairs, &pack, &words, &scratch.0)?);
    }
    let report = Report {
        version: 1,
        holdout,
        sentences: rows,
        pairs,
        schemes: runs,
    };
    save_report(&root, &report, &report.markdown())
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(root: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(root).map_err(|err| path_error(root, err))?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|err| err.to_string())?;
        loop {
            let dir = root.join(format!(
                ".memory-{}-{}-{}",
                std::process::id(),
                time.as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(path_error(&dir, error)),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for scheme in SCHEMES {
            for phase in ["learn", "private", "cold", "phrases"] {
                for extension in ["log", "log.lock", "log.tmp"] {
                    let _ = fs::remove_file(self.0.join(format!("{scheme}-{phase}.{extension}")));
                }
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn evaluate(
    scheme: usize,
    rows: &[Sentence],
    pairs: &[Pair],
    pack: &DictionaryPack,
    words: &Path,
    scratch: &Path,
) -> Result<SchemeRun, String> {
    let name = SCHEMES[scheme];
    let (t09_words, feedback) = cases::load(words, name, "full", false)?;
    if feedback
        || t09_words.len() != 600
        || t09_words.iter().any(|row| {
            row.dataset != "zh_words"
                || row.language != Some(Language::Chinese)
                || row.lane.is_some()
                || row.group
                    != (cases::Group {
                        fuzzy: Vec::new(),
                        aux: false,
                        autocorrect: true,
                        context: String::new(),
                        force: String::new(),
                        dict: "full".into(),
                    })
        })
    {
        return Err(path_error(
            words,
            "expected the 600 public T09 Chinese word cases",
        ));
    }
    let path = |phase| scratch.join(format!("{name}-{phase}.log"));
    let open = |file: &Path| -> Result<Engine<'_>, String> {
        let mut engine = Engine::new(settings(name));
        engine.attach_dictionaries(pack.views());
        engine
            .set_memory_file(Some(file))
            .map_err(|err| path_error(file, err))?;
        Ok(engine)
    };
    let mut a: Vec<_> = pairs
        .iter()
        .flat_map(|pair| {
            [Some(pair.a), pair.shared_word.is_none().then_some(pair.b)]
                .into_iter()
                .flatten()
        })
        .collect();
    let mut second = a.clone();
    let mut b: Vec<_> = pairs
        .iter()
        .filter(|pair| pair.shared_word.is_some())
        .map(|pair| pair.b)
        .collect();
    if b.is_empty() {
        return Err("development partition has no shared-word pairs".into());
    }
    for (indices, label) in [
        (&mut a, "T37:A1"),
        (&mut second, "T37:A2"),
        (&mut b, "T37:B"),
    ] {
        indices.sort_by_key(|&i| (data::order(label, &rows[i].id), i));
    }
    let play = |engine: &mut Engine<'_>, indices: &[usize], learn| -> Result<Round, String> {
        let outcomes = indices
            .iter()
            .map(|&i| {
                replay::sentence(engine, &rows[i], scheme, learn)
                    .map(|attempt| Outcome {
                        sentence: i,
                        attempt,
                    })
                    .map_err(|err| format!("{name}/{}: {err}", rows[i].id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let metrics = Metrics::new(&outcomes, rows);
        Ok(Round { metrics, outcomes })
    };
    let mut cold = open(&path("cold"))?;
    let word_probes = t09_words.iter().map(|row| Probe {
        dataset: &row.dataset,
        id: &row.id,
        keys: &row.keys,
        expected: &row.expected,
    });
    let sentence_probes = rows.iter().map(|row| Probe {
        dataset: &row.dataset,
        id: &row.id,
        keys: &row.keys[scheme],
        expected: &row.text,
    });
    let probes: Vec<_> = word_probes.chain(sentence_probes).collect();
    let before: Vec<_> = probes.iter().map(|probe| probe.first(&cold)).collect();

    let mut trained = open(&path("learn"))?;
    let first = play(&mut trained, &a, true)?;
    if let Some(error) = trained.memory_status().last_error {
        return Err(format!("{name}: could not persist learning: {error:?}"));
    }
    let entries = trained.memory_status().entries;
    drop(trained);
    let mut trained = open(&path("learn"))?;
    if trained.memory_status().entries != entries || entries == 0 {
        return Err(format!(
            "{name}: temporary learning records did not survive reopening"
        ));
    }
    let interference = interference(probes, before, &trained);
    let repeat = play(&mut trained, &second, false)?;
    let transfer = play(&mut trained, &b, false)?;
    let cold_b = play(&mut cold, &b, false)?;
    let records = trained.ranking_memory().learning_entries();
    let by_sentence: BTreeMap<_, _> = first
        .outcomes
        .iter()
        .map(|row| (row.sentence, &row.attempt))
        .collect();
    let failures = repeat
        .outcomes
        .iter()
        .filter(|row| row.attempt.rank != Some(1))
        .map(|outcome| {
            let row = &rows[outcome.sentence];
            let matching = records.iter().find(|entry| {
                entry.keys == row.keys[scheme] && entry.text == row.text && entry.scheme == name
            });
            let first = by_sentence[&outcome.sentence];
            let cause = match matching.map(|entry| entry.kind) {
                Some(LearningKind::Word) => "learned_word_rank",
                Some(LearningKind::PendingWord) => "pending_word",
                Some(LearningKind::Selection) => "learned_selection_rank",
                None if first.committed != row.text => "first_round_incomplete",
                None if first.fallback => "separate_character_commits",
                None if first
                    .selections
                    .iter()
                    .any(|choice| choice.source == fusion_core::CandidateSource::Autocorrect) =>
                {
                    "autocorrect_not_learned"
                }
                None => "no_exact_record",
            };
            Failure {
                sentence: outcome.sentence,
                cause,
            }
        })
        .collect();

    let private_path = path("private");
    let mut private = open(&private_path)?;
    private.set_incognito(true);
    let private_first = play(&mut private, &a, true)?;
    private.set_incognito(false);
    if private.memory_status().entries != 0 || private_path.exists() {
        return Err(format!("{name}: incognito created learning records"));
    }
    let private_repeat = play(&mut private, &second, false)?;
    let cold_a = play(&mut cold, &second, false)?;
    let control: BTreeMap<_, _> = cold_a
        .outcomes
        .iter()
        .map(|row| (row.sentence, &row.attempt))
        .collect();
    if private_repeat.outcomes != cold_a.outcomes
        || private_first
            .outcomes
            .iter()
            .any(|row| control[&row.sentence] != &row.attempt)
    {
        return Err(format!(
            "{name}: incognito replay differed from the no-learning control"
        ));
    }
    Ok(SchemeRun {
        scheme: name,
        first,
        repeat,
        transfer,
        cold_b,
        incognito_cases: a.len(),
        entries,
        failures,
        interference,
    })
}

struct Probe<'a> {
    dataset: &'a str,
    id: &'a str,
    keys: &'a str,
    expected: &'a str,
}

impl Probe<'_> {
    fn first(&self, engine: &Engine<'_>) -> Option<(String, Language)> {
        engine
            .candidates(Query {
                keys: self.keys,
                context_before_cursor: "",
                limit: fusion_session::PAGE_SIZE,
            })
            .into_iter()
            .next()
            .map(|candidate| (candidate.text, candidate.language))
    }
}

fn interference(
    probes: Vec<Probe<'_>>,
    before: Vec<Option<(String, Language)>>,
    trained: &Engine<'_>,
) -> BTreeMap<String, Interference> {
    let mut groups = BTreeMap::<String, Interference>::new();
    for (probe, old) in probes.into_iter().zip(before) {
        let new = probe.first(trained);
        let group = groups.entry(probe.dataset.into()).or_default();
        let correct = |result: &Option<(String, Language)>| {
            result
                .as_ref()
                .is_some_and(|(text, _)| text == probe.expected)
        };
        let blocked = |result: &Option<(String, Language)>| {
            !result
                .as_ref()
                .is_some_and(|(_, language)| *language == Language::Chinese)
        };
        group.cases += 1;
        group.before += usize::from(correct(&old));
        group.after += usize::from(correct(&new));
        group.foreign_before += usize::from(blocked(&old));
        group.foreign_after += usize::from(blocked(&new));
        if correct(&old) && !correct(&new) {
            group.newly_wrong.push(Regressed {
                id: probe.id.into(),
                keys: probe.keys.into(),
                expected: probe.expected.into(),
                after: new.map(|(text, _)| text),
            });
        }
    }
    groups
}

#[derive(Default, Serialize)]
struct Interference {
    cases: usize,
    before: usize,
    after: usize,
    foreign_before: usize,
    foreign_after: usize,
    newly_wrong: Vec<Regressed>,
}

#[derive(Serialize)]
struct Regressed {
    id: String,
    keys: String,
    expected: String,
    after: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Outcome {
    sentence: usize,
    attempt: Attempt,
}

#[derive(Serialize)]
struct Round {
    metrics: Metrics,
    outcomes: Vec<Outcome>,
}

#[derive(Serialize)]
struct Failure {
    sentence: usize,
    cause: &'static str,
}

#[derive(Serialize)]
struct Metrics {
    cases: usize,
    top1: f64,
    top3: f64,
    selections: f64,
    page_turns: f64,
    completed: usize,
}

impl Metrics {
    fn new(outcomes: &[Outcome], rows: &[Sentence]) -> Self {
        let cases = outcomes.len();
        let mean = |total: usize| total as f64 / cases as f64;
        Self {
            cases,
            top1: 100.0
                * mean(
                    outcomes
                        .iter()
                        .filter(|row| row.attempt.rank == Some(1))
                        .count(),
                ),
            top3: 100.0
                * mean(
                    outcomes
                        .iter()
                        .filter(|row| row.attempt.rank.is_some_and(|rank| rank <= 3))
                        .count(),
                ),
            selections: mean(
                outcomes
                    .iter()
                    .map(|row| row.attempt.selections.len())
                    .sum(),
            ),
            page_turns: mean(outcomes.iter().map(|row| row.attempt.page_turns).sum()),
            completed: outcomes
                .iter()
                .filter(|row| row.attempt.committed == rows[row.sentence].text)
                .count(),
        }
    }
}

#[derive(Serialize)]
struct SchemeRun {
    scheme: &'static str,
    first: Round,
    repeat: Round,
    transfer: Round,
    cold_b: Round,
    incognito_cases: usize,
    entries: usize,
    failures: Vec<Failure>,
    interference: BTreeMap<String, Interference>,
}

#[derive(Serialize)]
struct Report {
    version: u8,
    holdout: String,
    sentences: Vec<Sentence>,
    pairs: Vec<Pair>,
    schemes: Vec<SchemeRun>,
}

impl Report {
    fn markdown(&self) -> String {
        let mut out = format!(
            "# Learning evaluation\n\nHoldout `{}`. All three languages enabled.\n\n| Scheme | Round | Cases | Top 1 | Top 3 | Selections / sentence | Pages / sentence | Completed |\n|---|---|---:|---:|---:|---:|---:|---:|\n",
            self.holdout
        );
        for run in &self.schemes {
            for (name, round) in [
                ("A1", &run.first),
                ("A2", &run.repeat),
                ("B", &run.transfer),
                ("Cold B", &run.cold_b),
            ] {
                let m = &round.metrics;
                let _ = writeln!(
                    out,
                    "| {} | {name} | {} | {:.2}% | {:.2}% | {:.3} | {:.3} | {} |",
                    run.scheme, m.cases, m.top1, m.top3, m.selections, m.page_turns, m.completed
                );
            }
        }
        out.push_str("\n| Scheme | Comparison | Top 1 Δ pp | Top 3 Δ pp | Selections Δ | Pages Δ |\n|---|---|---:|---:|---:|---:|\n");
        for run in &self.schemes {
            for (name, old, new) in [
                ("A2 − A1", &run.first.metrics, &run.repeat.metrics),
                ("B − Cold B", &run.cold_b.metrics, &run.transfer.metrics),
            ] {
                let _ = writeln!(
                    out,
                    "| {} | {name} | {:+.2} | {:+.2} | {:+.3} | {:+.3} |",
                    run.scheme,
                    new.top1 - old.top1,
                    new.top3 - old.top3,
                    new.selections - old.selections,
                    new.page_turns - old.page_turns
                );
            }
        }
        out.push_str("\n| Scheme | Interference set | Top 1 before → after | Newly wrong | Non-Chinese/missing before → after |\n|---|---|---:|---:|---:|\n");
        for run in &self.schemes {
            for (name, group) in &run.interference {
                let _ = writeln!(
                    out,
                    "| {} | {name} | {} → {} / {} | {} | {} → {} |",
                    run.scheme,
                    group.before,
                    group.after,
                    group.cases,
                    group.newly_wrong.len(),
                    group.foreign_before,
                    group.foreign_after
                );
            }
        }
        for run in &self.schemes {
            let _ = writeln!(
                out,
                "\n{}: incognito matched the no-learning control on {} sentences in each pass.",
                run.scheme, run.incognito_cases
            );
            let mut causes = BTreeMap::<_, Vec<_>>::new();
            for failure in &run.failures {
                causes
                    .entry(failure.cause)
                    .or_default()
                    .push(&self.sentences[failure.sentence]);
            }
            for (cause, rows) in causes {
                let examples = rows
                    .iter()
                    .take(5)
                    .map(|row| row.text.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(out, "- {cause}: {} ({examples})", rows.len());
            }
        }
        out
    }
}
