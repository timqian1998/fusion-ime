use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    ops::Range,
    path::Path,
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Engine, Language,
    dictionary::{Dictionary, Kind},
    pinyin::SyllableId,
    ranking::LearningKind,
};
use fusion_session::Context;
use serde::Serialize;

use super::{
    Interference, Metrics, Outcome, Probe, Round, SCHEMES, cases,
    data::{FLORES, Sentence, TATOEBA, text_span},
    interference, path_error, replay, save_report, settings,
};

#[derive(Clone, Serialize)]
struct Span {
    sentence: usize,
    chars: Range<usize>,
}

#[derive(Serialize)]
struct Pair {
    a: Span,
    b: Span,
    phrase: String,
    dictionary_rank: Option<usize>,
    flores_distance: Option<u32>,
}

fn pair(rows: &[Sentence], lexicon: Dictionary<'_>) -> Result<Vec<Pair>, String> {
    let mut phrases = BTreeMap::<_, Vec<Span>>::new();
    for (sentence, row) in rows.iter().enumerate() {
        let len = row.text.chars().count();
        for start in 0..len {
            for end in start + 2..=len {
                if end - start == len {
                    continue;
                }
                let chars = start..end;
                phrases
                    .entry((row.dataset.as_str(), text_span(&row.text, chars.clone())))
                    .or_default()
                    .push(Span { sentence, chars });
            }
        }
    }
    let mut eligible = Vec::new();
    for ((dataset, phrase), spans) in phrases {
        for (index, first) in spans.iter().enumerate() {
            for second in &spans[index + 1..] {
                if first.sentence == second.sentence {
                    continue;
                }
                let row = &rows[first.sentence];
                let other = &rows[second.sentence];
                if (0..SCHEMES.len()).any(|scheme| {
                    row.span_keys(scheme, first.chars.clone())
                        != other.span_keys(scheme, second.chars.clone())
                }) {
                    continue;
                }
                let flores_distance = (dataset == FLORES).then(|| {
                    let source_id =
                        |row: &Sentence| row.id.rsplit(':').next().unwrap().parse::<u32>().unwrap();
                    source_id(row).abs_diff(source_id(other))
                });
                let dictionary_rank =
                    rank(lexicon, phrase, &row.syllables[0][first.chars.clone()])?;
                let (a, b) = if row.text.chars().count() <= other.text.chars().count() {
                    (first, second)
                } else {
                    (second, first)
                };
                eligible.push(Pair {
                    a: a.clone(),
                    b: b.clone(),
                    phrase: phrase.into(),
                    dictionary_rank,
                    flores_distance,
                });
            }
        }
    }
    let dictionary_priority = |pair: &Pair| {
        pair.dictionary_rank
            .map_or(0, |rank| if rank > 3 { 1 } else { 2 })
    };
    // Keep the longest overlap for a particular pair, including when a shorter
    // overlap is absent from the lexicon because it cuts through a longer word.
    eligible.sort_by_key(|pair| {
        (
            pair.a.sentence,
            pair.b.sentence,
            Reverse(pair.a.chars.len()),
            dictionary_priority(pair),
            pair.a.chars.start,
            pair.b.chars.start,
        )
    });
    eligible.dedup_by_key(|pair| (pair.a.sentence, pair.b.sentence));
    eligible.sort_by_key(|pair| {
        (
            pair.flores_distance.is_none_or(|distance| distance > 4),
            dictionary_priority(pair),
            Reverse(pair.a.chars.len()),
            pair.flores_distance.unwrap_or(u32::MAX),
            pair.a.sentence,
            pair.b.sentence,
            pair.a.chars.start,
            pair.b.chars.start,
        )
    });
    let mut used = BTreeSet::new();
    let mut learned = BTreeSet::new();
    eligible.retain(|pair| {
        if used.contains(&pair.a.sentence)
            || used.contains(&pair.b.sentence)
            || !learned.insert(pair.phrase.clone())
        {
            return false;
        }
        used.extend([pair.a.sentence, pair.b.sentence]);
        true
    });
    Ok(eligible)
}

fn rank(
    lexicon: Dictionary<'_>,
    text: &str,
    syllables: &[String],
) -> Result<Option<usize>, String> {
    let syllables: Vec<_> = syllables
        .iter()
        .map(|part| {
            let spelling = match part.as_str() {
                "lue" => "lve",
                "nue" => "nve",
                spelling => spelling,
            };
            SyllableId::from_spelling(spelling)
                .ok_or_else(|| format!("invalid phrase syllable {part}"))
        })
        .collect::<Result<_, _>>()?;
    let mut words = lexicon
        .zh_exact(&syllables)
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    words.sort_unstable_by(|a, b| b.frequency.total_cmp(&a.frequency).then(a.word.cmp(b.word)));
    Ok(words
        .iter()
        .position(|word| word.word == text)
        .map(|position| position + 1))
}

pub(super) fn run(
    rows: &[Sentence],
    holdout: &str,
    pack: &DictionaryPack,
    words: &Path,
    t09_sets: &Path,
    root: &Path,
    scratch: &Path,
) -> Result<(), String> {
    let lexicon = pack
        .views()
        .get(Kind::Chinese)
        .ok_or("missing Chinese lexicon")?;
    let pairs = pair(rows, lexicon)?;
    if pairs.is_empty() {
        return Err("development set has no shared phrase pairs".into());
    }
    let paired: BTreeSet<_> = pairs
        .iter()
        .flat_map(|pair| [pair.a.sentence, pair.b.sentence])
        .collect();
    let unrelated: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(i, row)| {
            !paired.contains(i) && pairs.iter().all(|pair| !row.text.contains(&pair.phrase))
        })
        .map(|(i, _)| i)
        .collect();
    if unrelated.is_empty() {
        return Err("development set has no unrelated sentences".into());
    }
    let mut schemes = Vec::new();
    for (scheme, name) in SCHEMES.into_iter().enumerate() {
        eprintln!("Evaluating phrase transfer for {name}");
        let mut cases = Vec::new();
        for (dataset, path, count) in [
            ("zh_words", words.to_owned(), 600),
            (FLORES, t09_sets.join(format!("{FLORES}.tsv")), 800),
            (TATOEBA, t09_sets.join(format!("{TATOEBA}.tsv")), 400),
        ] {
            let (loaded, feedback) = cases::load(&path, name, "full", false)?;
            if feedback
                || loaded.len() != count
                || loaded.iter().any(|case| {
                    case.dataset != dataset
                        || case.language != Some(Language::Chinese)
                        || case.lane.is_some()
                        || !case.group.context.is_empty()
                        || !case.group.force.is_empty()
                        || !case.group.fuzzy.is_empty()
                        || case.group.aux
                        || !case.group.autocorrect
                        || case.group.dict != "full"
                })
            {
                return Err(path_error(
                    &path,
                    format!("expected {count} public T09 {dataset} cases"),
                ));
            }
            cases.extend(loaded);
        }
        let probes = cases
            .iter()
            .map(|row| Probe {
                dataset: &row.dataset,
                id: &row.id,
                keys: &row.keys,
                expected: &row.expected,
            })
            .chain(unrelated.iter().map(|&index| {
                let row = &rows[index];
                Probe {
                    dataset: "unrelated_dev",
                    id: &row.id,
                    keys: &row.keys[scheme],
                    expected: &row.text,
                }
            }))
            .collect();
        schemes.push(evaluate(rows, &pairs, scheme, pack, scratch, probes)?);
    }
    let report = Report {
        version: 1,
        holdout,
        sentences: rows,
        pairs,
        unrelated,
        schemes,
    };
    save_report(root, &report, &report.markdown())
}

fn evaluate(
    rows: &[Sentence],
    pairs: &[Pair],
    scheme: usize,
    pack: &DictionaryPack,
    scratch: &Path,
    probes: Vec<Probe<'_>>,
) -> Result<SchemeRun, String> {
    let name = SCHEMES[scheme];
    let engine = || {
        let mut engine = Engine::new(settings(name));
        engine.attach_dictionaries(pack.views());
        engine
    };
    let mut cold = engine();
    let mut trained = engine();
    let journal = scratch.join(format!("{name}-phrases.log"));
    let attach = |engine: &Engine<'_>| {
        engine
            .set_memory_file(Some(&journal))
            .map_err(|err| path_error(&journal, err))
    };
    attach(&trained)?;
    let mut lessons = Vec::new();
    for pair in pairs {
        let row = &rows[pair.a.sentence];
        let mut committed = String::new();
        let mut segments = Vec::new();
        for (span, learn) in [
            (0..pair.a.chars.start, false),
            (pair.a.chars.clone(), true),
            (pair.a.chars.end..row.text.chars().count(), false),
        ] {
            if !span.is_empty() {
                let lesson = replay::segment(
                    &mut trained,
                    &row.segment(span),
                    scheme,
                    Context {
                        before: Some(&committed),
                        allow_learning: learn,
                    },
                )
                .map_err(|err| format!("{name}/{}: {err}", row.id))?;
                committed.push_str(&lesson.committed);
                segments.push(lesson);
            }
        }
        lessons.push(Lesson {
            completed: committed == row.text,
            segments,
            record: None,
        });
    }
    if let Some(error) = trained.memory_status().last_error {
        return Err(format!(
            "{name}: could not persist phrase learning: {error:?}"
        ));
    }
    drop(trained);
    let mut trained = engine();
    attach(&trained)?;
    let records = trained.ranking_memory().learning_entries();
    let mut cold_b = Vec::new();
    let mut warm_b = Vec::new();
    let mut cold_spans = Vec::new();
    let mut warm_spans = Vec::new();
    for (pair, lesson) in pairs.iter().zip(&mut lessons) {
        let a = &rows[pair.a.sentence];
        let keys = a.span_keys(scheme, pair.a.chars.clone());
        lesson.record = records
            .iter()
            .find(|entry| {
                !matches!(entry.kind, LearningKind::PendingWord)
                    && entry.scheme == name
                    && entry.keys == keys
                    && entry.text == pair.phrase
            })
            .map(|entry| entry.kind);
        let b = &rows[pair.b.sentence];
        for (engine, outcomes, spans) in [
            (&mut cold, &mut cold_b, &mut cold_spans),
            (&mut trained, &mut warm_b, &mut warm_spans),
        ] {
            let attempt = replay::sentence(engine, b, scheme, false)
                .map_err(|err| format!("{name}/{}: {err}", b.id))?;
            spans.push(first_span(&attempt, b, pair.b.chars.clone()));
            outcomes.push(Outcome {
                sentence: pair.b.sentence,
                attempt,
            });
        }
    }
    let make_round = |outcomes: Vec<Outcome>, spans: Vec<Option<String>>| {
        let metrics = Metrics::new(&outcomes, rows);
        let correct_spans = spans
            .iter()
            .zip(pairs)
            .filter(|(span, pair)| span.as_deref() == Some(&pair.phrase))
            .count();
        PhraseRound {
            sentences: Round { metrics, outcomes },
            correct_spans,
            first_spans: spans,
        }
    };
    let before = probes.iter().map(|probe| probe.first(&cold)).collect();
    Ok(SchemeRun {
        scheme: name,
        cold: make_round(cold_b, cold_spans),
        trained: make_round(warm_b, warm_spans),
        lessons,
        interference: interference(probes, before, &trained),
    })
}

fn first_span(attempt: &replay::Attempt, row: &Sentence, span: Range<usize>) -> Option<String> {
    attempt
        .first
        .as_deref()
        .filter(|first| {
            attempt.first_full_chinese && first.chars().count() == row.text.chars().count()
        })
        .map(|first| text_span(first, span).into())
}

#[derive(Serialize)]
struct Lesson {
    completed: bool,
    segments: Vec<replay::Attempt>,
    record: Option<LearningKind>,
}

#[derive(Serialize)]
struct PhraseRound {
    sentences: Round,
    correct_spans: usize,
    first_spans: Vec<Option<String>>,
}

#[derive(Serialize)]
struct SchemeRun {
    scheme: &'static str,
    cold: PhraseRound,
    trained: PhraseRound,
    lessons: Vec<Lesson>,
    interference: BTreeMap<String, Interference>,
}

#[derive(Serialize)]
struct Report<'a> {
    version: u8,
    holdout: &'a str,
    sentences: &'a [Sentence],
    pairs: Vec<Pair>,
    unrelated: Vec<usize>,
    schemes: Vec<SchemeRun>,
}

impl Report<'_> {
    fn markdown(&self) -> String {
        let flores = self
            .pairs
            .iter()
            .filter(|pair| pair.flores_distance.is_some())
            .count();
        let absent = self
            .pairs
            .iter()
            .filter(|pair| pair.dictionary_rank.is_none())
            .count();
        let mut out = format!(
            "# Learned phrase transfer\n\nHoldout `{}`. All three languages enabled. {} pairs ({} FLORES, {} Tatoeba), {} phrases absent from the matching dictionary reading.\n\n| Scheme | Round | Top 1 | Top 3 | Selections / sentence | Phrase span Top 1 | Learned records |\n|---|---|---:|---:|---:|---:|---:|\n",
            self.holdout,
            self.pairs.len(),
            flores,
            self.pairs.len() - flores,
            absent
        );
        for run in &self.schemes {
            for (name, round, learned) in [
                ("Cold B", &run.cold, 0),
                (
                    "Trained B",
                    &run.trained,
                    run.lessons
                        .iter()
                        .filter(|lesson| lesson.record.is_some())
                        .count(),
                ),
            ] {
                let m = &round.sentences.metrics;
                let _ = writeln!(
                    out,
                    "| {} | {name} | {:.2}% | {:.2}% | {:.3} | {:.2}% ({}/{}) | {learned} |",
                    run.scheme,
                    m.top1,
                    m.top3,
                    m.selections,
                    100.0 * round.correct_spans as f64 / m.cases as f64,
                    round.correct_spans,
                    m.cases
                );
            }
        }
        out.push_str("\n| Scheme | Interference set | Top 1 before → after | Change (pp) | Newly wrong | Non-Chinese/missing before → after |\n|---|---|---:|---:|---:|---:|\n");
        for run in &self.schemes {
            for (name, result) in &run.interference {
                let delta =
                    100.0 * (result.after as f64 - result.before as f64) / result.cases as f64;
                let _ = writeln!(
                    out,
                    "| {} | {name} | {} → {} / {} | {delta:+.2} | {} | {} → {} |",
                    run.scheme,
                    result.before,
                    result.after,
                    result.cases,
                    result.newly_wrong.len(),
                    result.foreign_before,
                    result.foreign_after
                );
            }
        }
        out
    }
}
