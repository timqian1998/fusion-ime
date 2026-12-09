use std::hash::{DefaultHasher, Hash, Hasher};

use fusion_core::{CandidateSource, Language, ranking::LearningKind};
use fusion_session::MAX_KEYS;

use super::*;
use crate::memory::Scratch;

const SAMPLES: usize = 5;
const BAND: usize = 16;
// FLORES-200 dev, zho_Hans, line 391. Punctuation is omitted from the key sequence.
const FRAGMENTS: [[&str; 3]; 3] = [
    [
        "zhong guo",
        "wo men shi",
        "shi jie shang yi zhi zui zao de shu shi yong fan wen xie de 'ao yi shu bian zhuan wan cheng hou fan wen you yu deng ji zhi du de yuan yin zhu jian xiao shi",
    ],
    [
        "vs go",
        "wo mf ui",
        "ui jp uh yi vi zv zc de uu ui ys fj wf xp de ao yi uu bm vr wj ig hz fj wf yz yu dg ji vi du de yr yb vu jm xn ui",
    ],
    [
        "vs go",
        "wo mf ui",
        "ui jx uh yi vi zv zk de uu ui ys fj wf xx de ok yi uu bm vr wj ig hb fj wf yb yu dg ji vi du de yr yn vu jm xc ui",
    ],
];

pub(crate) struct LongInput {
    pub(crate) keys: String,
    complete: Vec<bool>,
}

pub(crate) fn inputs(scheme: Scheme) -> [LongInput; 3] {
    fragments(scheme).map(|fragment| {
        let mut keys = String::new();
        let mut complete = Vec::new();
        for syllable in fragment.split_whitespace().cycle() {
            for (index, key) in syllable.chars().enumerate() {
                keys.push(key);
                complete.push(key == '\'' || index + 1 == syllable.len());
                if keys.len() == MAX_KEYS {
                    return LongInput { keys, complete };
                }
            }
        }
        unreachable!("the benchmark fragments are nonempty")
    })
}

fn fragments(scheme: Scheme) -> [&'static str; 3] {
    match scheme {
        Scheme::Quanpin => FRAGMENTS[0],
        Scheme::Xiaohe => FRAGMENTS[1],
        Scheme::Weiruan => FRAGMENTS[2],
    }
}

const LEARNING: Context<'static> = Context {
    before: None,
    allow_learning: true,
};

#[derive(Clone, Copy)]
pub(crate) enum MemoryMode {
    Blank,
    Learned,
    FileBlank,
    FileLearned,
}

impl MemoryMode {
    const ALL: [Self; 4] = [
        Self::Blank,
        Self::Learned,
        Self::FileBlank,
        Self::FileLearned,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Blank => "blank",
            Self::Learned => "learned",
            Self::FileBlank => "file-blank",
            Self::FileLearned => "file-learned",
        }
    }

    pub(crate) fn prepare(
        self,
        engine: &mut Engine<'_>,
        scheme: Scheme,
        journal: &Path,
    ) -> Result<(), String> {
        if matches!(self, Self::FileBlank | Self::FileLearned) {
            engine
                .set_memory_file(Some(journal))
                .map_err(|error| path_error(journal, error))?;
        }
        if matches!(self, Self::Learned | Self::FileLearned) {
            learn_repeated_input(engine, scheme)?;
        }
        if matches!(self, Self::FileLearned)
            && (!journal.is_file() || engine.memory_status().last_error.is_some())
        {
            return Err("benchmark learning log was not saved".into());
        }
        Ok(())
    }
}

fn select_segment(
    engine: &mut Engine<'_>,
    session: &mut Session,
    part: &str,
    skip_first: bool,
    target: &mut Option<String>,
) -> bool {
    for page in 0..5 {
        if let Some((index, candidate)) = session
            .candidates()
            .iter()
            .enumerate()
            .skip(usize::from(skip_first && page == 0 && target.is_none()))
            .find(|(_, candidate)| {
                candidate.language == Language::Chinese
                    && candidate.covered_keys == part.len()
                    && candidate.text.chars().count() == 1
                    && candidate.source == CandidateSource::Dictionary
                    && target.as_ref().is_none_or(|text| *text == candidate.text)
            })
        {
            target.get_or_insert_with(|| candidate.text.clone());
            session.select(engine, index, LEARNING);
            return true;
        }
        if !session.page().has_next {
            break;
        }
        session.key(engine, Key::PageDown, Modifiers::default(), LEARNING);
    }
    false
}

fn learn_repeated_input(engine: &mut Engine<'_>, scheme: Scheme) -> Result<(), String> {
    let units: Vec<_> = fragments(scheme)[1].split_whitespace().collect();
    let mut session = Session::default();
    // Eight distinct substrings of the repeated input, each selected three times.
    for (start, length) in [
        (0, 2),
        (1, 2),
        (2, 2),
        (0, 3),
        (1, 3),
        (2, 3),
        (0, 4),
        (1, 4),
    ] {
        let parts: Vec<_> = units
            .iter()
            .cycle()
            .skip(start)
            .take(length)
            .copied()
            .collect();
        let keys = parts.concat();
        let mut targets = vec![None; length];
        for _ in 0..3 {
            session.clear(engine);
            for key in keys.chars() {
                session.key(engine, Key::Character(key), Modifiers::default(), LEARNING);
            }
            for (index, (part, target)) in parts.iter().zip(&mut targets).enumerate() {
                if !select_segment(engine, &mut session, part, index == 0, target) {
                    return Err(format!(
                        "{}: could not learn {keys:?} at {part:?}",
                        scheme.id()
                    ));
                }
            }
        }
    }
    let count = engine
        .ranking_memory()
        .learning_entries()
        .iter()
        .filter(|entry| matches!(entry.kind, LearningKind::Word))
        .count();
    if count < 8 {
        return Err(format!("{} learnt only {count} phrases", scheme.id()));
    }
    Ok(())
}

pub(crate) fn learn(engine: &mut Engine<'_>, scheme: Scheme, home: &Path) -> Result<usize, String> {
    let mut session = Session::default();
    let mut pairs = std::collections::HashSet::new();
    for fragment in fragments(scheme) {
        let units: Vec<_> = fragment.split_whitespace().collect();
        for (&left, &right) in units
            .iter()
            .zip(units.iter().cycle().skip(1))
            .filter(|(left, right)| !left.starts_with('\'') && !right.starts_with('\''))
        {
            if !pairs.insert((left, right)) {
                continue;
            }
            session.clear(engine);
            let keys = [left, right].concat();
            for key in keys.chars() {
                session.key(engine, Key::Character(key), Modifiers::default(), LEARNING);
            }
            for (part, skip_first) in [(left, true), (right, false)] {
                if !select_segment(engine, &mut session, part, skip_first, &mut None) {
                    break;
                }
            }
        }
    }
    let count = engine
        .ranking_memory()
        .learning_entries()
        .iter()
        .filter(|entry| matches!(entry.kind, LearningKind::Word))
        .count();
    if count < 16 {
        return Err(format!("{} learnt only {count} phrases", scheme.id()));
    }
    // Keep the words selected by the session, with identical weights in every
    // trial. A future timestamp holds decay at zero in this temporary memory.
    let scratch = Scratch::new(home)?;
    let path = scratch.0.join("words.tsv");
    engine
        .export_memory(&path)
        .map_err(|error| error.to_string())?;
    let exported = fs::read_to_string(&path).map_err(|error| path_error(&path, error))?;
    let mut lines = exported.lines();
    let mut words = String::new();
    for _ in 0..2 {
        words.push_str(lines.next().ok_or("missing learning export header")?);
        words.push('\n');
    }
    for line in lines.filter(|line| line.starts_with("word\t")) {
        let mut fields = line.split('\t').collect::<Vec<_>>();
        fields[5] = "1";
        fields[6] = "4000000000";
        words.push_str(&fields.join("\t"));
        words.push('\n');
    }
    fs::write(&path, words).map_err(|error| path_error(&path, error))?;
    engine.clear_memory().map_err(|error| error.to_string())?;
    engine
        .import_memory(&path)
        .map_err(|error| error.to_string())?;
    Ok(count)
}

fn run_case(
    engine: &mut Engine<'_>,
    input: &LongInput,
    mut record: impl FnMut(usize, f64, &Session),
) -> Result<(), String> {
    let mut session = Session::default();
    let context = Context {
        before: None,
        allow_learning: false,
    };
    for (index, key) in input.keys.chars().enumerate() {
        let start = Instant::now();
        let view = session.key(engine, Key::Character(key), Modifiers::default(), context);
        let ms = start.elapsed().as_secs_f64() * 1_000.0;
        if view.remaining.len() != index + 1 || !view.commit.is_empty() {
            return Err(format!(
                "long benchmark stopped composing after key {}",
                index + 1
            ));
        }
        record(index, ms, &session);
    }
    session.clear(engine);
    Ok(())
}

fn journal_contents(journal: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(journal) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(path_error(journal, error)),
    }
}

pub(super) fn guard(home: &Path, pack: &DictionaryPack, budget: Budget) -> Result<(), String> {
    for scheme in Scheme::ALL {
        let [_, input, _] = inputs(scheme);
        let case = Input {
            scheme: Some(scheme),
            keys: input.keys.clone(),
            context: String::new(),
        };
        let measure = |mode: MemoryMode, budget| {
            let scratch = Scratch::new(home)?;
            let journal = scratch.0.join("memory.log");
            let mut engine = Engine::new(Settings {
                input_mode: scheme.input_mode(),
                ..Settings::default()
            });
            engine.attach_dictionaries(pack.views());
            mode.prepare(&mut engine, scheme, &journal)?;
            let contents = journal_contents(&journal)?;
            run_case(&mut engine, &input, |_, _, _| {})?;
            let mut timings = vec![vec![Vec::new(); MAX_KEYS]];
            for _ in 0..SAMPLES {
                run_case(&mut engine, &input, |index, ms, _| {
                    timings[0][index].push(ms)
                })?;
            }
            if contents != journal_contents(&journal)? {
                return Err("learning log changed during the long benchmark".into());
            }
            Ok::<_, String>(summarize(&[&case], timings, budget))
        };
        let blank = measure(MemoryMode::Blank, budget)?;
        // Catch the learned-only tail regression even on machines where it
        // stays under the general guard's per-position limit.
        let limit = budget
            .per_key_p50_ms
            .min((blank.highest_key_p50.p50_ms * 1.5).max(12.0));
        let learned_budget = Budget {
            per_key_p50_ms: limit,
            ..budget
        };
        let mut learned = measure(MemoryMode::FileLearned, learned_budget)?;
        if !learned.violations.is_empty() {
            println!(
                "{} file-learned exceeded budget ({}); retrying once.",
                scheme.id(),
                learned.violations.join(", ")
            );
            learned = measure(MemoryMode::FileLearned, learned_budget)?;
        }
        println!(
            "128 keys {}/{}: P95 {:.2} ms, max {:.2} ms, highest key P50 {:.2} ms (blank {:.2} ms, limit {:.2} ms)",
            scheme.id(),
            MemoryMode::FileLearned.id(),
            learned.stats.p95_ms,
            learned.stats.max_ms,
            learned.highest_key_p50.p50_ms,
            blank.highest_key_p50.p50_ms,
            limit,
        );
        if !learned.violations.is_empty() {
            print_keys(&learned);
            return Err(format!(
                "{} file-learned: {}",
                scheme.id(),
                learned.violations.join(", ")
            ));
        }
    }
    Ok(())
}

pub(super) fn run(details: bool) -> Result<(), String> {
    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").ok_or("load scripts/env first")?);
    let dictionary = home.join("dict");
    if !complete_dictionary(&dictionary)? {
        return Err("the long benchmark requires a complete dictionary".into());
    }
    let pack = DictionaryPack::load(&dictionary)?;
    println!("scheme\tlanguages\tmemory\tband\tsyllable\tsamples\tp50_ms\tp95_ms\tmax_ms");
    if details {
        eprintln!("scheme\tlanguages\tmemory\ttrial\tinput\tkey\tsyllable\tms\tprefix");
    }
    for scheme in Scheme::ALL {
        let inputs = inputs(scheme);
        for languages in Languages::ALL {
            for mode in MemoryMode::ALL {
                let scratch = Scratch::new(&home)?;
                let journal = scratch.0.join("memory.log");
                let mut engine = Engine::new(Settings {
                    input_mode: scheme.input_mode(),
                    languages: languages.options(),
                    ..Settings::default()
                });
                engine.attach_dictionaries(pack.views());
                mode.prepare(&mut engine, scheme, &journal)?;
                let contents = journal_contents(&journal)?;
                let mode = mode.id();
                let mut parity = DefaultHasher::new();
                for input in &inputs {
                    run_case(&mut engine, input, |_, _, session| {
                        // Learning strength decays with wall-clock time. Compare
                        // the ordered candidate identities and metadata.
                        for entry in session.candidates() {
                            (
                                &entry.text,
                                &entry.reading,
                                entry.covered_keys,
                                &entry.annotation,
                            )
                                .hash(&mut parity);
                            format!(
                                "{:?} {:?} {:?}",
                                entry.language, entry.source, entry.alternate_origins
                            )
                            .hash(&mut parity);
                        }
                        session.page().has_next.hash(&mut parity);
                    })?;
                }
                eprintln!(
                    "{}/{}/{mode}: {:016x}",
                    scheme.id(),
                    languages.id(),
                    parity.finish()
                );
                let mut bands: [[Vec<_>; 2]; MAX_KEYS / BAND] = Default::default();
                for trial in 0..SAMPLES {
                    for (input_index, input) in inputs.iter().enumerate() {
                        let mut timings = [0.0; MAX_KEYS];
                        run_case(&mut engine, input, |index, ms, _| {
                            timings[index] = ms;
                        })?;
                        for (index, ms) in timings.into_iter().enumerate() {
                            bands[index / BAND][usize::from(input.complete[index])].push(ms);
                            if details {
                                let kind = if input.complete[index] {
                                    "complete"
                                } else {
                                    "partial"
                                };
                                eprintln!(
                                    "{}\t{}\t{mode}\t{}\t{}\t{}\t{kind}\t{ms:.3}\t{}",
                                    scheme.id(),
                                    languages.id(),
                                    trial + 1,
                                    input_index + 1,
                                    index + 1,
                                    &input.keys[..=index],
                                );
                            }
                        }
                    }
                }
                if contents != journal_contents(&journal)? {
                    return Err("learning log changed during the long benchmark".into());
                }
                for (index, types) in bands.iter_mut().enumerate() {
                    for (kind, samples) in ["partial", "complete"].into_iter().zip(types) {
                        samples.sort_unstable_by(f64::total_cmp);
                        println!(
                            "{}\t{}\t{mode}\t{}-{}\t{kind}\t{}\t{:.3}\t{:.3}\t{:.3}",
                            scheme.id(),
                            languages.id(),
                            index * BAND + 1,
                            (index + 1) * BAND,
                            samples.len(),
                            nearest_rank(samples, 50),
                            nearest_rank(samples, 95),
                            samples.last().unwrap(),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn long_inputs_fill_one_composition_and_track_syllable_boundaries() {
    for scheme in Scheme::ALL {
        for input in inputs(scheme) {
            assert_eq!(input.keys.len(), MAX_KEYS);
            assert_eq!(input.complete.len(), MAX_KEYS);
            assert!(!input.complete[0]);
            assert!(input.complete[..5].iter().any(|&complete| complete));
        }
    }
}

#[cfg(test)]
#[test]
fn long_session_matches_cold_queries_after_backspace_and_retyping() {
    let pack = DictionaryPack::fixtures().unwrap();
    for scheme in Scheme::ALL {
        let open = || {
            let mut engine = Engine::new(Settings {
                input_mode: scheme.input_mode(),
                ..Settings::default()
            });
            engine.attach_dictionaries(pack.views());
            engine
        };
        let [mut cached, mut cold] = [open(), open()];
        let [mut session, mut reference] = [Session::default(), Session::default()];
        let context = Context {
            before: Some("中国"),
            allow_learning: false,
        };
        let input = inputs(scheme);
        let keys = input[0]
            .keys
            .chars()
            .take(68)
            .map(Key::Character)
            .chain([Key::Backspace; 5])
            .chain(input[1].keys.chars().take(10).map(Key::Character))
            .chain([Key::Tab, Key::PageDown, Key::PageUp, Key::Escape]);
        for key in keys {
            cold.clear_composition_cache();
            session.key(&mut cached, key, Modifiers::default(), context);
            reference.key(&mut cold, key, Modifiers::default(), context);
            assert_eq!(
                session.candidates(),
                reference.candidates(),
                "{scheme:?} {key:?}"
            );
            assert_eq!(session.page(), reference.page());
        }
    }
}

#[cfg(test)]
#[test]
fn delete_shortcut_during_long_session_matches_cold_next_key() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    let memory = engine.ranking_memory();
    let mut cold = Engine::with_ranking_memory(Settings::default(), memory.clone());
    cold.attach_dictionaries(pack.views());
    let learning = Context {
        before: None,
        allow_learning: true,
    };
    let mut session = Session::default();
    for ch in "zhongguo".chars() {
        session.key(
            &mut engine,
            Key::Character(ch),
            Modifiers::default(),
            learning,
        );
    }
    let index = session
        .candidates()
        .iter()
        .position(|entry| entry.text == "中国")
        .unwrap();
    session.select(&mut engine, index, learning);
    assert!(
        memory
            .learning_entries()
            .iter()
            .any(|entry| entry.text == "中国")
    );
    let input = "zhongguo".repeat(7);
    let mut reference = Session::default();
    for ch in input.chars() {
        let key = Key::Character(ch);
        session.key(&mut engine, key, Modifiers::default(), learning);
        reference.key(&mut cold, key, Modifiers::default(), learning);
    }
    let index = session
        .candidates()
        .iter()
        .position(|entry| entry.text == "中国")
        .unwrap();
    let shortcut = Key::Character(char::from_digit((index + 1) as u32, 10).unwrap());
    assert!(
        session
            .key(
                &mut engine,
                shortcut,
                Modifiers {
                    control: true,
                    shift: true,
                    ..Modifiers::default()
                },
                learning
            )
            .handled
    );
    assert!(
        !memory
            .learning_entries()
            .iter()
            .any(|entry| entry.text == "中国")
    );
    cold.clear_composition_cache();
    for (session, engine) in [(&mut session, &mut engine), (&mut reference, &mut cold)] {
        session.key(engine, Key::Character('z'), Modifiers::default(), learning);
    }
    assert_eq!(session.candidates(), reference.candidates());
    assert_eq!(session.page(), reference.page());
}

#[cfg(test)]
#[test]
fn random_long_session_matches_cold_queries_during_learning_and_shape_changes() {
    use std::{fmt::Write as _, sync::Arc};

    use fusion_core::{Query, auxiliary};

    let pack = DictionaryPack::fixtures().unwrap();
    let scratch = Scratch::new(&env::temp_dir()).unwrap();
    let tables = ["j", "s"].map(|code| {
        let mut text = String::new();
        for character in ('一'..).take(2_000) {
            writeln!(text, "{character}\t{code}").unwrap();
        }
        let path = scratch.0.join(format!("{code}.tsv"));
        fs::write(&path, text).unwrap();
        Arc::new(auxiliary::Table::load(&path).unwrap())
    });
    let mut seed = 0x39b_f051_0a1e_u64;
    let mut pick = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let context = Context {
        before: None,
        allow_learning: false,
    };
    let mut edits = [0; 3];
    for scheme in Scheme::ALL {
        let settings = || {
            let mut settings = Settings {
                input_mode: scheme.input_mode(),
                ..Settings::default()
            };
            settings.pinyin.auxiliary.enabled = true;
            settings.pinyin.auxiliary.scheme = auxiliary::Scheme::Xiaohe;
            settings
        };
        let mut cached = Engine::new(settings());
        let mut cold = Engine::with_ranking_memory(settings(), cached.ranking_memory());
        for engine in [&mut cached, &mut cold] {
            engine.attach_dictionaries(pack.views());
        }
        let word_keys = fragments(scheme)[0].replace(' ', "");
        let word = cached
            .candidates(Query {
                keys: &word_keys,
                context_before_cursor: "",
                limit: 9,
            })
            .into_iter()
            .find(|entry| entry.text == "中国")
            .unwrap();
        let lesson = scratch.0.join("lesson.tsv");
        // Freeze decay so tied scores are compared at the same weight in
        // both runs, even if the cold decoder takes longer.
        fs::write(&lesson, format!(
            concat!(
                "# fusion-ime-memory-tsv\t1\n",
                "kind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\n",
                "word\t\"{}\"\t\"{}\"\t\"{}\"\t\"{}\"\t1\t4000000000\t\"zh\"\t\t\n"
            ),
            scheme.id(), word_keys, word.text, word.reading,
        )).unwrap();
        let inputs = inputs(scheme);
        for (round, input) in inputs.iter().enumerate() {
            let mut sessions = [Session::default(), Session::default()];
            for (index, char) in input.keys.chars().take(96).enumerate() {
                if index >= 32 {
                    match pick(22) {
                        0 => {
                            edits[0] += 1;
                            cached.import_memory(&lesson).unwrap();
                        }
                        1 => {
                            edits[1] +=
                                usize::from(cached.delete_learning(&word_keys, &word).unwrap());
                        }
                        2 => {
                            edits[2] += 1;
                            let table = tables[pick(tables.len())].clone();
                            cached.set_xiaohe_auxiliary(Some(table.clone()));
                            cold.set_xiaohe_auxiliary(Some(table));
                        }
                        _ => {}
                    }
                }
                let key = if index >= 32 && pick(32) == 0 {
                    Key::Backspace
                } else {
                    Key::Character(char)
                };
                cold.clear_composition_cache();
                sessions[0].key(&mut cached, key, Modifiers::default(), context);
                sessions[1].key(&mut cold, key, Modifiers::default(), context);
                assert_eq!(
                    sessions[0].candidates(),
                    sessions[1].candidates(),
                    "{scheme:?}, round {round}, key {}",
                    index + 1,
                );
                assert_eq!(sessions[0].page(), sessions[1].page());
            }
        }
    }
    assert!(edits.iter().all(|&count| count > 0), "{edits:?}");
}
