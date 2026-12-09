use std::{env, ffi::OsString, path::PathBuf};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Candidate, Engine, Query,
    ranking::{RankedCandidates, RankingOptions},
};

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args = super::pinyin::strings(args)?;
    if args == ["-h"] || args == ["--help"] {
        println!(
            "Usage: fusion-cli candidates [--scheme ID] [--dict fixtures|full] [--limit N] [--fuzzy PAIRS] [--aux] [--aux-guide KEY] [--context TEXT] [--explain] [--no-autocorrect] KEYS"
        );
        return Ok(());
    }
    let options = super::pinyin::parse_options(&args, true)?;
    let pack = match options.dict {
        "fixtures" => DictionaryPack::fixtures()?,
        "full" => {
            let home = env::var_os("FUSION_IME_HOME")
                .ok_or("set FUSION_IME_HOME with scripts/env first")?;
            DictionaryPack::load(&PathBuf::from(home).join("dict"))?
        }
        _ => return Err("expected --dict fixtures or full".into()),
    };
    let mut engine = Engine::new(options.settings);
    engine.parse_pinyin("").map_err(|error| error.to_string())?;
    engine.attach_dictionaries(pack.views());
    let query = Query {
        keys: options.keys,
        context_before_cursor: options.context,
        limit: options.limit,
    };
    let (lanes, ranked) = if options.explain {
        let RankedCandidates {
            lanes,
            candidates,
            explanation,
        } = engine.ranked_candidates(query, RankingOptions::default());
        (lanes, Some((candidates, explanation)))
    } else {
        (engine.candidate_lanes(query), None)
    };
    let columns =
        [&lanes.zh, &lanes.ja, &lanes.en].map(|lane| lane.iter().map(display).collect::<Vec<_>>());
    let width = columns.each_ref().map(|column| {
        column
            .iter()
            .map(|entry| display_width(entry))
            .max()
            .unwrap_or(0)
            .max(8)
    });
    let line = |zh: &str, ja: &str, en: &str| {
        println!(
            "{zh}{} | {ja}{} | {en}",
            " ".repeat(width[0] - display_width(zh)),
            " ".repeat(width[1] - display_width(ja))
        );
    };
    line("ZH", "JA", "EN");
    let count = columns.iter().map(Vec::len).max().unwrap_or(0);
    for i in 0..count {
        let [zh, ja, en] = columns
            .each_ref()
            .map(|row| row.get(i).map_or("", String::as_str));
        line(zh, ja, en);
    }
    if let Some((candidates, explanation)) = ranked {
        println!("Ranked candidates");
        for (index, candidate) in candidates.iter().enumerate() {
            let mut languages = Vec::new();
            for origin in candidate.origins() {
                if !languages.contains(&origin.language) {
                    languages.push(origin.language);
                }
            }
            let languages = languages
                .iter()
                .map(|language| format!("{language:?}"))
                .collect::<Vec<_>>()
                .join("·");
            println!("{}. {} [{}]", index + 1, display(candidate), languages);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&explanation).map_err(|error| error.to_string())?
        );
    }
    Ok(())
}

fn display(entry: &Candidate) -> String {
    match &entry.annotation {
        Some(annotation) if annotation != &entry.text => format!("{} {annotation}", entry.text),
        _ => entry.text.clone(),
    }
}

fn display_width(text: &str) -> usize {
    // These columns primarily contain CJK, full-width punctuation and Latin text.
    text.chars()
        .map(|c| if c >= '\u{2e80}' { 2 } else { 1 })
        .sum()
}
