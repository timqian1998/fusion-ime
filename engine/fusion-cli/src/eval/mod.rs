use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Engine, Language, LanguageOptions, Query, dictionary::Kind, ranking::RankingOptions,
};
use serde_json::Value;

mod cases;
mod compositions;
pub(super) mod learning;
mod report;

use cases::Case;
use report::{Run, Tally};

const HELP: &str = "Usage: fusion-cli eval --set FILE_OR_DIRECTORY --scheme ID --dict full|fixtures [--dict-dir PATH] [--feedback-dict recorded|selected] [--languages all|zh-en|zh-ja|zh] [--zh-compositions]";
const DIFF_HELP: &str = "Usage: fusion-cli eval-diff RUN_DIRECTORY_OR_JSON RUN_DIRECTORY_OR_JSON";
const DISPLAY_LIMIT: usize = 9;

struct Options {
    set: PathBuf,
    scheme: String,
    dict: String,
    dict_dir: Option<PathBuf>,
    feedback_dict: String,
    languages: String,
    zh_compositions: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = OsString>) -> Result<Option<Self>, String> {
        let args: Vec<_> = args.collect();
        if args == ["--help"] || args == ["-h"] {
            println!("{HELP}");
            return Ok(None);
        }
        let mut options = BTreeMap::new();
        let mut zh_compositions = false;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "--zh-compositions" {
                if std::mem::replace(&mut zh_compositions, true) {
                    return Err("duplicate option --zh-compositions".into());
                }
                continue;
            }
            let Some(
                key @ ("--set" | "--dict" | "--scheme" | "--dict-dir" | "--feedback-dict"
                | "--languages"),
            ) = arg.to_str()
            else {
                return Err("unexpected evaluation option".into());
            };
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {key}"))?;
            if options.insert(key.to_owned(), value).is_some() {
                return Err(format!("duplicate option {key}"));
            }
        }
        let string = |key, default| -> Result<String, String> {
            options.get(key).map_or_else(
                || Ok(String::from(default)),
                |value| {
                    value
                        .clone()
                        .into_string()
                        .map_err(|_| format!("invalid {key}"))
                },
            )
        };
        let dict = string("--dict", "fixtures")?;
        let feedback_dict = string("--feedback-dict", "recorded")?;
        if !matches!(dict.as_str(), "full" | "fixtures") {
            return Err("expected --dict full or fixtures".into());
        }
        if !matches!(feedback_dict.as_str(), "recorded" | "selected") {
            return Err("expected --feedback-dict recorded or selected".into());
        }
        let languages = string("--languages", "all")?;
        if !matches!(languages.as_str(), "all" | "zh-en" | "zh-ja" | "zh") {
            return Err("expected --languages all, zh-en, zh-ja, or zh".into());
        }
        Ok(Some(Self {
            scheme: string("--scheme", "quanpin")?,
            dict,
            feedback_dict,
            languages,
            zh_compositions,
            set: options.remove("--set").ok_or("missing --set")?.into(),
            dict_dir: options.remove("--dict-dir").map(PathBuf::from),
        }))
    }
}

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let Some(options) = Options::parse(args)? else {
        return Ok(());
    };
    let home = PathBuf::from(
        env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?,
    );
    let (cases, feedback_file) = cases::load(
        &options.set,
        &options.scheme,
        &options.dict,
        options.feedback_dict == "recorded",
    )?;
    if cases.is_empty() && !feedback_file {
        return Err("no evaluation cases for the selected scheme".into());
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for case in &cases {
        groups.entry(&case.group).or_default().push(case);
    }
    let dictionary_modes: BTreeSet<_> = groups.keys().map(|group| group.dict.as_str()).collect();
    let mut packs = BTreeMap::new();
    let languages = LanguageOptions {
        english: matches!(options.languages.as_str(), "all" | "zh-en"),
        japanese: matches!(options.languages.as_str(), "all" | "zh-ja"),
    };
    let mut holdout = None;
    let requires_holdout =
        |case: &&Case| case.dataset == "zh_sentences_tatoeba" && case.group.dict == "full";
    let mut tatoeba = cases.iter().filter(requires_holdout).peekable();
    let full_dir = options.dict_dir.unwrap_or_else(|| {
        if tatoeba.peek().is_some() {
            home.join("eval/holdout/dict")
        } else {
            home.join("dict")
        }
    });
    for mode in dictionary_modes {
        let pack = match mode {
            "fixtures" => DictionaryPack::fixtures()?,
            "full" => {
                let pack = DictionaryPack::load_with_languages(&full_dir, languages)
                    .map_err(|error| path_error(&full_dir, error))?;
                holdout = holdout_id(&pack);
                pack
            }
            "none" => continue,
            _ => unreachable!(),
        };
        packs.insert(mode, pack);
    }
    for case in tatoeba {
        let expected = case.source.rsplit_once('@').map(|(_, split)| split);
        if expected.is_none() || expected != holdout.as_deref() {
            return Err("Tatoeba samples need the matching holdout dictionary; build eval/holdout and pass --dict-dir".into());
        }
    }

    let mut tallies = BTreeMap::<String, Tally>::new();
    tallies.entry("overall".into()).or_default();
    if feedback_file {
        tallies.entry("feedback".into()).or_default();
    }
    let mut failures = Vec::new();
    let mut zh_compositions = options.zh_compositions.then(compositions::Stats::default);
    // Validate the scheme even when the feedback file has no cases for it.
    let validation = cases::Group {
        fuzzy: Vec::new(),
        aux: false,
        autocorrect: true,
        context: String::new(),
        force: String::new(),
        dict: options.dict.clone(),
    };
    Engine::new(validation.settings(&options.scheme))
        .parse_pinyin("")
        .map_err(|error| error.to_string())?;
    let settings_groups = groups.len();
    for (group, cases) in groups {
        let mut settings = group.settings(&options.scheme);
        settings.languages = languages;
        let mut engine = Engine::new(settings);
        if let Some(pack) = packs.get(group.dict.as_str()) {
            engine.attach_dictionaries(pack.views());
        }
        let ranking = RankingOptions {
            forced_language: cases::language(&group.force).map_err(str::to_owned)?,
            ..RankingOptions::default()
        };
        for case in cases {
            let query = Query {
                keys: &case.keys,
                context_before_cursor: &group.context,
                limit: DISPLAY_LIMIT,
            };
            let start = Instant::now();
            let result = engine.ranked_candidates(query, ranking);
            let elapsed = start.elapsed();
            let lane = match case.lane {
                Some(Language::Chinese) => &result.lanes.zh,
                Some(Language::Japanese) => &result.lanes.ja,
                Some(Language::English) => &result.lanes.en,
                _ => &result.candidates,
            };
            let passed = case.check.accepts(lane, &case.expected);
            for name in tally_names(case) {
                tallies.entry(name.to_owned()).or_default().add(
                    case,
                    &result.candidates,
                    elapsed,
                    passed,
                );
            }
            if !passed {
                failures.push(report::failure(case, &result.candidates, lane));
            }
            if let Some(stats) = &mut zh_compositions
                && let Some(dict) = packs
                    .get(group.dict.as_str())
                    .and_then(|pack| pack.views().get(Kind::Chinese))
            {
                stats.add(case, &engine, dict, ranking)?;
            }
        }
    }
    let result = Run {
        version: 1,
        scheme: options.scheme,
        dict: options.dict,
        holdout,
        feedback_dict: options.feedback_dict,
        languages: Some(options.languages),
        release: !cfg!(debug_assertions),
        settings_groups,
        sets: tallies
            .into_iter()
            .map(|(name, tally)| (name, tally.finish()))
            .collect(),
        failures,
        zh_compositions,
    };
    save(&home.join("eval/runs"), &result)
}

fn tally_names(case: &Case) -> impl Iterator<Item = &str> {
    let extra = if case.dataset.starts_with("hard_") {
        Some("hard")
    } else if case.dataset.starts_with("zh_") {
        Some("chinese")
    } else if case.dataset == "regression" {
        match case.source.as_str() {
            "T07c" => Some("regression/T07c"),
            "T08b" => Some("regression/T08b"),
            _ => None,
        }
    } else {
        None
    };
    [Some("overall"), Some(case.dataset.as_str()), extra]
        .into_iter()
        .flatten()
}

pub(super) fn holdout_id(pack: &DictionaryPack) -> Option<String> {
    let dict = pack.views().get(Kind::ChineseBigram)?;
    let metadata = serde_json::from_str::<Value>(dict.metadata()).ok()?;
    metadata["inputs"][0]["provenance"]["evaluation_holdout"]
        .as_str()
        .map(str::to_owned)
}

fn save(root: &Path, run: &Run) -> Result<(), String> {
    save_report(root, run, &run.markdown())
}

pub(super) fn save_report(
    root: &Path,
    run: &impl serde::Serialize,
    markdown: &str,
) -> Result<(), String> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    let id = format!(
        "{}-{:09}-{}",
        time.as_secs(),
        time.subsec_nanos(),
        std::process::id()
    );
    let directory = root.join(&id);
    let temporary = root.join(format!(".{id}.tmp"));
    let json = serde_json::to_vec_pretty(run).map_err(|error| error.to_string())?;
    fs::create_dir_all(root).map_err(|error| path_error(root, error))?;
    fs::create_dir(&temporary).map_err(|error| path_error(&temporary, error))?;
    let write = || -> Result<(), String> {
        for (filename, bytes) in [
            ("run.json", json.as_slice()),
            ("summary.md", markdown.as_bytes()),
        ] {
            let path = temporary.join(filename);
            fs::write(&path, bytes).map_err(|error| path_error(&path, error))?;
        }
        fs::rename(&temporary, &directory).map_err(|error| path_error(&directory, error))
    };
    if let Err(error) = write() {
        for filename in ["run.json", "summary.md"] {
            let _ = fs::remove_file(temporary.join(filename));
        }
        let _ = fs::remove_dir(&temporary);
        return Err(error);
    }
    println!("{markdown}\nRun directory: {}", directory.display());
    Ok(())
}

pub(super) fn diff(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    if args == ["--help"] || args == ["-h"] {
        println!("{DIFF_HELP}");
        return Ok(());
    }
    let [first, second] = &args[..] else {
        return Err("expected two evaluation runs".into());
    };
    let first = Run::read(Path::new(first))?;
    let second = Run::read(Path::new(second))?;
    print!("{}", first.diff(&second));
    Ok(())
}

pub(super) fn path_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}
