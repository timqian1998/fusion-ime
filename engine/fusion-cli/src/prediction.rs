use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs::File,
    hint::black_box,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use fusion_cli::DictionaryPack;
use fusion_core::{Engine, Language, Settings, prediction::PredictionQuery};

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args = super::pinyin::strings(args)?;
    if args == ["--help"] || args == ["-h"] {
        println!(
            "Usage: fusion-cli predict --lang zh|en|ja (--after TEXT [--context TEXT] [--limit N] [--repeat N] | --eval TSV) [--dict fixtures|full|DIRECTORY]"
        );
        return Ok(());
    }
    let mut after = None;
    let mut context = "";
    let mut language = None;
    let mut eval = None;
    let mut limit = 5;
    let mut repeat = 0;
    let mut dict = "fixtures";
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag {
            "--after" => after = Some(value),
            "--context" => context = value,
            "--lang" => {
                language = Some(match value {
                    "zh" => Language::Chinese,
                    "en" => Language::English,
                    "ja" => Language::Japanese,
                    _ => return Err("expected --lang zh, en, or ja".into()),
                })
            }
            "--dict" => dict = value,
            "--eval" => eval = Some(value),
            "--limit" => limit = value.parse().map_err(|_| "invalid --limit")?,
            "--repeat" => repeat = value.parse().map_err(|_| "invalid --repeat")?,
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    let language = language.ok_or("missing --lang")?;
    match (after, eval) {
        (Some(_), None) | (None, Some(_)) => {}
        _ => return Err("specify exactly one of --after or --eval".into()),
    }
    let pack = if dict == "fixtures" {
        DictionaryPack::fixtures()?
    } else {
        let directory = if dict == "full" {
            PathBuf::from(env::var_os("FUSION_IME_HOME").ok_or("load scripts/env first")?)
                .join("dict")
        } else {
            PathBuf::from(dict)
        };
        // SAFETY: This reader uses compiled files, which are published by replacement.
        unsafe { DictionaryPack::map(&directory)? }
    };
    let mut settings = Settings::default();
    settings.prediction.after_commit = true;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    let query = PredictionQuery {
        committed: after.unwrap_or(""),
        language,
        context_before_cursor: context,
        limit,
        private_input: false,
    };
    if let Some(path) = eval {
        return evaluate(&engine, query, Path::new(path));
    }
    println!("candidate\tscore\tbigram_probability\tmemory_boost\tcorpus_count");
    for entry in engine.predict(query) {
        println!(
            "{}\t{:.6}\t{:.6}\t{:.6}\t{}",
            entry.text,
            entry.score(),
            entry.bigram_probability,
            entry.memory_boost,
            entry.corpus_count
        );
    }
    if repeat > 0 {
        println!("Warm query timing ({repeat} calls)");
        black_box(engine.predict(query));
        let mut elapsed = (0..repeat)
            .map(|_| {
                let start = Instant::now();
                black_box(engine.predict(black_box(query)));
                start.elapsed()
            })
            .collect::<Vec<_>>();
        timings(&mut elapsed);
    }
    Ok(())
}

fn evaluate(engine: &Engine<'_>, query: PredictionQuery<'_>, path: &Path) -> Result<(), String> {
    let reader =
        BufReader::new(File::open(path).map_err(|error| format!("{}: {error}", path.display()))?);
    let mut lines = reader.lines();
    if lines
        .next()
        .transpose()
        .map_err(|error| error.to_string())?
        .as_deref()
        != Some("previous\tnext\tcount")
    {
        return Err("expected previous, next and count columns".into());
    }
    let mut groups = BTreeMap::<String, Vec<(String, u64)>>::new();
    for (index, line) in lines.enumerate() {
        let line = line.map_err(|error| error.to_string())?;
        let fields = line.split('\t').collect::<Vec<_>>();
        let [previous, next, count] = fields.as_slice() else {
            return Err(format!("invalid holdout row {}", index + 2));
        };
        let count = count
            .parse::<u64>()
            .ok()
            .filter(|&count| count > 0)
            .ok_or_else(|| format!("invalid count on holdout row {}", index + 2))?;
        groups
            .entry((*previous).into())
            .or_default()
            .push(((*next).into(), count));
    }
    if groups.is_empty() {
        return Err("holdout has no rows".into());
    }
    let (mut hits, mut total, mut coverage) = (0_u64, 0_u64, 0_u64);
    let mut elapsed = Vec::new();
    for (previous, expected) in groups {
        let start = Instant::now();
        let predicted = engine.predict(PredictionQuery {
            committed: &previous,
            ..query
        });
        elapsed.push(start.elapsed());
        for (next, count) in expected {
            total = total
                .checked_add(count)
                .ok_or("holdout total exceeds u64")?;
            if !predicted.is_empty() {
                coverage += count;
            }
            if predicted.iter().any(|candidate| candidate.text == next) {
                hits += count;
            }
        }
    }
    println!(
        "{:?} Top {}: {hits}/{total} ({:.2}%), coverage {coverage}/{total} over {} predecessor queries",
        query.language,
        query.limit,
        100.0 * hits as f64 / total as f64,
        elapsed.len()
    );
    timings(&mut elapsed);
    Ok(())
}

fn timings(elapsed: &mut [Duration]) {
    elapsed.sort_unstable();
    let micros = |index: usize| elapsed[index].as_secs_f64() * 1_000_000.0;
    println!(
        "median {:.3} us, P95 {:.3} us",
        micros(elapsed.len() / 2),
        micros(elapsed.len() * 95 / 100)
    );
}
