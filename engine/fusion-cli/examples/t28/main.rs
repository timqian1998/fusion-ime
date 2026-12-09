//! Standalone T28 short-sentence experiment. Run tools.eval.t28 first.

mod decode;
mod model;

use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    hint::black_box,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};

use decode::{Graph, Hypothesis};
use fusion_cli::DictionaryPack;
use fusion_core::{
    Candidate, CandidateSource, Engine, InputMode, Language, Query, Settings, dictionary::Kind,
};
use model::{Config, Model};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const SCHEMES: [&str; 3] = ["quanpin", "xiaohe", "weiruan"];
const OFFICIAL: &str = "production";
const CONTROL: &str = "t27-control";

#[derive(Deserialize)]
struct Prepared {
    split: String,
    words: usize,
    vocabulary_crc: u32,
    max_reading: usize,
}

struct Case<'a> {
    set: String,
    id: String,
    scheme: String,
    keys: String,
    expected: String,
    reference: Vec<Candidate>,
    graph: Option<Graph<'a>>,
}

impl Case<'_> {
    fn query(&self) -> Query<'_> {
        Query {
            keys: &self.keys,
            context_before_cursor: "",
            limit: 9,
        }
    }

    fn rank(&self, sentences: &[Hypothesis]) -> Option<usize> {
        if sentences.is_empty() {
            return self
                .reference
                .iter()
                .take(5)
                .position(|c| c.text == self.expected)
                .map(|index| index + 1);
        }
        let mut seen = HashSet::new();
        let mut replacement = sentences.iter();
        self.reference
            .iter()
            .map(|original| {
                if original.language == Language::Chinese
                    && original.source == CandidateSource::Dictionary
                    && original.covered_keys == self.keys.len()
                {
                    replacement
                        .next()
                        .map_or(original.text.as_str(), |path| &path.text)
                } else {
                    &original.text
                }
            })
            .filter(|text| seen.insert(*text))
            .take(5)
            .position(|text| text == self.expected)
            .map(|position| position + 1)
    }
}

#[derive(Clone, Default, Serialize)]
struct Hits {
    n: usize,
    top1: usize,
    top5: usize,
}

type Metrics = BTreeMap<String, BTreeMap<String, Hits>>;

fn record(hits: &mut Metrics, case: &Case<'_>, rank: Option<usize>) {
    let group = hits
        .entry(case.scheme.clone())
        .or_default()
        .entry(case.set.clone())
        .or_default();
    group.n += 1;
    group.top1 += usize::from(rank == Some(1));
    group.top5 += usize::from(rank.is_some());
}

fn engine_for<'a>(scheme: &str, pack: &'a DictionaryPack) -> Engine<'a> {
    let mut engine = Engine::new(Settings {
        input_mode: if scheme == "quanpin" {
            InputMode::FullPinyin
        } else {
            InputMode::Shuangpin {
                scheme_id: scheme.to_owned(),
            }
        },
        ..Settings::default()
    });
    engine.attach_dictionaries(pack.views());
    engine
}

fn read_cases<'a>(
    path: &Path,
    pack: &'a DictionaryPack,
    prepared: &Prepared,
) -> Result<Vec<Case<'a>>> {
    let engines = SCHEMES.map(|scheme| engine_for(scheme, pack));
    let lexicon = pack
        .views()
        .get(Kind::Chinese)
        .ok_or("missing Chinese lexicon")?;
    fs::read_to_string(path)?
        .lines()
        .map(|line| {
            let [set, id, scheme, keys, expected]: [&str; 5] = line
                .split('\t')
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| "invalid T28 case")?;
            let mode = SCHEMES
                .iter()
                .position(|&value| value == scheme)
                .ok_or("invalid T28 scheme")?;
            let mut case = Case {
                set: set.to_owned(),
                id: id.to_owned(),
                scheme: scheme.to_owned(),
                keys: keys.to_owned(),
                expected: expected.to_owned(),
                graph: Graph::new(keys, &engines[mode], lexicon, prepared.max_reading)?,
                reference: Vec::new(),
            };
            case.reference = engines[mode].candidates(case.query());
            Ok(case)
        })
        .collect()
}

fn control() -> Config {
    Config {
        name: CONTROL.into(),
        corpus: "t27".into(),
        order: 2,
        minimum: 3,
        word_cost: 1.5,
        word_weight: 0.5,
        char_weight: 0.0,
    }
}

fn families() -> impl Iterator<Item = Config> {
    [
        ("wb2-min3", "jieba", 2, 3, false),
        ("wb2-min1", "jieba", 2, 1, false),
        ("wb3-min3", "jieba", 3, 3, false),
        ("wb3-min1", "jieba", 3, 1, false),
        ("wb3-min3-char4", "jieba", 3, 3, true),
        ("wb3-min1-char4", "jieba", 3, 1, true),
        ("lexicon-wb3-min1", "lexicon", 3, 1, false),
        ("lexicon-wb3-min1-char4", "lexicon", 3, 1, true),
    ]
    .map(|(name, corpus, order, minimum, characters)| Config {
        name: name.into(),
        corpus: corpus.into(),
        order,
        minimum,
        word_cost: 1.5,
        word_weight: 0.5,
        char_weight: if characters { 0.35 } else { 0.0 },
    })
    .into_iter()
}

fn evaluate(
    cases: &[Case<'_>],
    experiment: Option<(&Model, &Config)>,
    mut detail: Option<&mut BufWriter<fs::File>>,
    full_pinyin_only: bool,
) -> Result<Metrics> {
    let mut hits = Metrics::default();
    for case in cases
        .iter()
        .filter(|c| !full_pinyin_only || c.scheme == "quanpin")
    {
        let decoded = case
            .graph
            .as_ref()
            .zip(experiment)
            .map_or_else(Vec::new, |(graph, (model, config))| {
                graph.search(model, config, None)
            });
        let rank = case.rank(&decoded);
        record(&mut hits, case, rank);
        if let Some(output) = &mut detail {
            let top = case.reference.first().map(|c| c.text.as_str());
            let diagnostic = if case.scheme == "quanpin"
                && experiment.is_some_and(|(_, c)| c.name == CONTROL)
                && case.rank(&[]) != Some(1)
            {
                case.graph
                    .as_ref()
                    .zip(experiment)
                    .map(|(graph, (model, config))| {
                        let gold = graph
                            .search(model, config, Some(&case.expected))
                            .into_iter()
                            .next();
                        let actual = top.and_then(|text| {
                            graph.search(model, config, Some(text)).into_iter().next()
                        });
                        json!({ "gold": gold, "actual": actual })
                    })
            } else {
                None
            };
            serde_json::to_writer(
                &mut **output,
                &json!({
                    "model": experiment.map_or(OFFICIAL, |(_, config)| config.name.as_str()),
                    "set": case.set, "id": case.id, "scheme": case.scheme, "expected": case.expected,
                    "rank": rank, "eligible": case.graph.is_some(),
                    "production_first": top, "diagnosis": diagnostic
                }),
            )?;
            writeln!(output)?;
        }
    }
    Ok(hits)
}

fn target(hits: &Metrics) -> (usize, usize) {
    let hits = &hits["quanpin"];
    let flores = &hits["zh_sentences_flores"];
    let tatoeba = &hits["zh_sentences_tatoeba"];
    // Equal weight per corpus, first Top 1 then Top 5.
    (
        flores.top1 * tatoeba.n + tatoeba.top1 * flores.n,
        flores.top5 * tatoeba.n + tatoeba.top5 * flores.n,
    )
}

fn tune(
    dir: &Path,
    cases: &[Case<'_>],
    prepared: &Prepared,
) -> Result<(Vec<Config>, BTreeMap<String, Metrics>)> {
    let mut chosen = vec![control()];
    let control = &chosen[0];
    let mut results = BTreeMap::from([
        (OFFICIAL.into(), evaluate(cases, None, None, false)?),
        (
            control.name.clone(),
            evaluate(
                cases,
                Some((&Model::load(dir, control, prepared.words)?, control)),
                None,
                false,
            )?,
        ),
    ]);
    let mut sweep = Vec::<Value>::new();
    for family in families() {
        let model = Model::load(dir, &family, prepared.words)?;
        let char_weights: &[f32] = if family.char_weight == 0.0 {
            &[0.0]
        } else {
            &[0.15, 0.35, 0.60]
        };
        let mut best = None;
        for word_weight in [0.5, 0.25, 0.75] {
            for &char_weight in char_weights {
                let config = Config {
                    word_weight,
                    char_weight,
                    ..family.clone()
                };
                let hits = evaluate(cases, Some((&model, &config)), None, true)?;
                let score = target(&hits);
                sweep.push(json!({ "config": config, "hits": hits }));
                if best.as_ref().is_none_or(|(old, _)| score > *old) {
                    best = Some((score, config));
                }
            }
        }
        let (_, config) = best.unwrap();
        let hits = evaluate(cases, Some((&model, &config)), None, false)?;
        println!(
            "{} {} {} {:?}",
            config.name,
            config.word_weight,
            config.char_weight,
            target(&hits)
        );
        results.insert(config.name.clone(), hits);
        chosen.push(config);
    }
    write_new(&dir.join("sweep.json"), &sweep)?;
    Ok((chosen, results))
}

fn write_new(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut writer = BufWriter::new(fs::File::create_new(path)?);
    serde_json::to_writer_pretty(&mut writer, value)?;
    writeln!(writer)?;
    writer.flush()?;
    Ok(())
}

fn test(dir: &Path, cases: &[Case<'_>], configs: &[Config], prepared: &Prepared) -> Result<()> {
    let mut details = BufWriter::new(fs::File::create_new(dir.join("test-predictions.jsonl"))?);
    let mut metrics = BTreeMap::from([(
        OFFICIAL.into(),
        evaluate(cases, None, Some(&mut details), false)?,
    )]);
    for config in configs {
        let model = Model::load(dir, config, prepared.words)?;
        let hits = evaluate(cases, Some((&model, config)), Some(&mut details), false)?;
        println!("{} {:?}", config.name, target(&hits));
        metrics.insert(config.name.clone(), hits);
    }
    details.flush()?;
    write_new(&dir.join("test-results.json"), &metrics)?;
    Ok(())
}

fn checkpoint(value: Value) -> Result<()> {
    println!("{value}");
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    Ok(())
}

fn benchmark(
    dir: &Path,
    configs: &[Config],
    name: &str,
    pack: &DictionaryPack,
    prepared: &Prepared,
) -> Result<()> {
    let config = configs
        .iter()
        .find(|config| config.name == name)
        .ok_or("unknown T28 model")?;
    let cases = read_cases(&dir.join("dev.tsv"), pack, prepared)?;
    let queries: Vec<_> = cases
        .iter()
        .filter(|case| case.graph.is_some() && case.scheme == "quanpin")
        .collect();
    let engine = engine_for("quanpin", pack);
    let lexicon = pack.views().get(Kind::Chinese).unwrap();
    checkpoint(json!({ "phase": "before", "queries": queries.len() }))?;
    let start = Instant::now();
    let model = Model::load(dir, config, prepared.words)?;
    let load_ms = start.elapsed().as_secs_f64() * 1e3;
    checkpoint(json!({ "phase": "loaded", "model_bytes": model.bytes(), "load_ms": load_ms }))?;
    let mut native = Vec::new();
    let mut prototype = Vec::new();
    let mut scoring = Vec::new();
    for iteration in 0..4 {
        for case in &queries {
            let start = Instant::now();
            black_box(engine.candidates(case.query()));
            let native_elapsed = start.elapsed();
            let start = Instant::now();
            let graph = Graph::new(&case.keys, &engine, lexicon, prepared.max_reading)?.unwrap();
            let score_start = Instant::now();
            black_box(graph.search(&model, config, None));
            let finished = Instant::now();
            if iteration != 0 {
                native.push(native_elapsed);
                scoring.push(finished - score_start);
                prototype.push(finished - start);
            }
        }
    }
    let percentiles = |mut samples: Vec<std::time::Duration>| {
        samples.sort_unstable();
        [50, 95].map(|p| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1e3)
    };
    checkpoint(json!({
        "phase": "queried", "name": name, "queries": queries.len(), "repetitions": 3,
        "production_ms": percentiles(native), "prototype_ms": percentiles(prototype),
        "scoring_ms": percentiles(scoring),
    }))?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [mode, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: cargo run --release -p fusion-cli --example t28 -- dev|test|bench [CONFIG]"
                .into(),
        );
    };
    if !matches!(
        (mode.as_str(), rest.len()),
        ("dev" | "test", 0) | ("bench", 1)
    ) {
        return Err("expected dev, test, or bench CONFIG".into());
    }
    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").ok_or("load scripts/env first")?);
    let dir = home.join("experiments/t28");
    let frozen = dir.join("frozen.json");
    if mode == "dev" && frozen.exists()
        || mode == "test" && dir.join("test-predictions.jsonl").exists()
    {
        return Err("T28 phase already recorded; archive the run before repeating it".into());
    }
    let prepared: Prepared = serde_json::from_slice(&fs::read(dir.join("prepared.json"))?)?;
    let pack = DictionaryPack::load(&home.join("eval/holdout/dict"))?;
    if pack
        .views()
        .get(Kind::Chinese)
        .and_then(|dictionary| dictionary.vocabulary_crc())
        != Some(prepared.vocabulary_crc)
    {
        return Err("T27 dictionary vocabulary does not match the experiment word IDs".into());
    }
    let bigram = pack
        .views()
        .get(Kind::ChineseBigram)
        .ok_or("missing T27 bigram")?;
    let source: Value = serde_json::from_str(bigram.metadata())?;
    if source["inputs"][0]["provenance"]["evaluation_holdout"].as_str() != Some(&prepared.split) {
        return Err("T27 dictionary does not match the prepared holdout split".into());
    }
    if mode == "dev" {
        let cases = read_cases(&dir.join("dev.tsv"), &pack, &prepared)?;
        let (params, metrics) = tune(&dir, &cases, &prepared)?;
        write_new(&dir.join("dev-results.json"), &metrics)?;
        return write_new(&frozen, &params);
    }
    let configs: Vec<Config> = serde_json::from_slice(&fs::read(frozen)?)?;
    if mode == "test" {
        return test(
            &dir,
            &read_cases(&dir.join("test.tsv"), &pack, &prepared)?,
            &configs,
            &prepared,
        );
    }
    benchmark(&dir, &configs, &rest[0], &pack, &prepared)
}
