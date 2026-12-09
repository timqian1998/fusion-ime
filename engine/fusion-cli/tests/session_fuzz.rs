use std::{
    collections::BTreeMap,
    env, fs, io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Candidate, CandidateSource, Engine, FuzzyPair, InputMode, LanguageOptions, Settings,
    dictionary::Kind,
};
use fusion_session::{
    Context, Key, MAX_KEYS, Modifiers, PAGE_SIZE, Page, PunctuationRepeat, Session, View,
};

const SEED: u64 = 0x34_f051_0a1e;
const QUICK_KEYS: usize = 1800;
const FULL_KEYS: usize = 1_000_000;
const CONFIG_COUNT: usize = 3 * 3 * 16;
const CONTEXTS: &[Option<&str>] = &[
    None,
    Some(""),
    Some("你好"),
    Some("そこは日本"),
    Some("I like"),
    Some("3"),
    Some("https://example.org"),
];
const WORDS: &[&str] = &[
    "nihao",
    "zhongguo",
    "xiaohe",
    "xnhe",
    "chengri",
    "nihongo",
    "sushi",
    "computer",
    "woxiangquchifan",
    "zhogn",
    "xi'an",
    "shi",
    "v",
    "js",
];

struct Random(u64);

impl Random {
    fn pick(&mut self, n: usize) -> usize {
        // SplitMix64 keeps the seeds portable without adding a test dependency.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Config {
    scheme: usize,
    languages: usize,
    flags: usize,
}

impl Config {
    fn new(index: usize) -> Self {
        Self {
            scheme: index % 3,
            languages: index / 3 % 3,
            flags: index / 9 % 16,
        }
    }

    fn settings(self) -> Settings {
        let mut settings = Settings {
            input_mode: match self.scheme {
                0 => InputMode::FullPinyin,
                scheme => InputMode::Shuangpin {
                    scheme_id: ["", "xiaohe", "weiruan"][scheme].into(),
                },
            },
            languages: self.language_options(),
            fuzzy_pairs: if self.flags & 2 == 0 {
                Vec::new()
            } else {
                FuzzyPair::all().collect()
            },
            autocorrect: self.flags & 4 == 0,
            ..Settings::default()
        };
        settings.pinyin.auxiliary.enabled = self.flags & 1 != 0;
        settings.prediction.after_commit = true;
        settings
    }

    fn incognito(self) -> bool {
        self.flags & 8 != 0
    }

    fn language_options(self) -> LanguageOptions {
        LanguageOptions {
            japanese: self.languages == 0,
            english: self.languages < 2,
        }
    }

    fn label(self) -> String {
        format!(
            "{}/{} aux={} fuzzy={} autocorrect={} incognito={}",
            ["quanpin", "xiaohe", "weiruan"][self.scheme],
            ["all", "zh-en", "zh"][self.languages],
            self.flags & 1 != 0,
            self.flags & 2 != 0,
            self.flags & 4 == 0,
            self.incognito()
        )
    }
}

#[derive(Clone, Copy, Debug)]
enum Pick {
    First,
    Partial,
    Prediction,
    Missing,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Key(Key, Modifiers, PunctuationRepeat),
    Select(Pick),
    English(bool),
    Interrupt,
    Discard,
    Clear,
    Refresh(usize),
    Settings(Config),
    AllowLearning(bool),
}

fn key(key: Key) -> Action {
    Action::Key(key, Modifiers::default(), PunctuationRepeat::Disabled)
}
fn chars(text: &str) -> impl Iterator<Item = Action> + '_ {
    text.chars().map(|ch| key(Key::Character(ch)))
}

fn generate(rng: &mut Random, trace: usize, key_count: usize, stress: bool) -> Vec<Action> {
    let mut actions = Vec::new();
    if trace.is_multiple_of(7) {
        // Exercise the real selection path with words that have partial and predicted entries.
        actions.push(Action::Settings(Config::default()));
        actions.extend(chars("xiaohe"));
        actions.extend([
            Action::Select(Pick::Partial),
            Action::Select(Pick::First),
            Action::Clear,
        ]);
        actions.extend(chars("zhongguo"));
        actions.extend([
            Action::Select(Pick::First),
            Action::Select(Pick::Missing),
            Action::Select(Pick::Prediction),
            Action::Clear,
        ]);
    }
    actions.push(Action::Settings(Config::new(trace % CONFIG_COUNT)));
    if stress {
        let long = ["a", "ni", "zhongguo", "kanyuu", "shi", "hang"][trace / 11 % 6];
        actions.extend(chars(&long.repeat(1 + MAX_KEYS / long.len())));
        actions.extend(std::iter::repeat_n(key(Key::Backspace), MAX_KEYS + 2));
    }
    for slot in 0..3 {
        actions.push(Action::Settings(Config::new(
            (trace * 47 + slot * 19 + 1) % CONFIG_COUNT,
        )));
        for _ in 0..key_count / 3 {
            match rng.pick(100) {
                0..=36 => {
                    let word = WORDS[rng.pick(WORDS.len())];
                    actions.extend(chars(word));
                }
                37..=54 => {
                    let mut ch = (b'a' + rng.pick(26) as u8) as char;
                    let shift = rng.pick(5) == 0;
                    if shift {
                        ch = ch.to_ascii_uppercase();
                    }
                    actions.push(Action::Key(
                        Key::Character(ch),
                        Modifiers {
                            shift,
                            ..Modifiers::default()
                        },
                        PunctuationRepeat::Disabled,
                    ));
                }
                55..=61 => actions.push(key([
                    Key::Character(' '),
                    Key::Enter,
                    Key::Tab,
                    Key::Escape,
                ][rng.pick(4)])),
                62..=67 => actions.push(key(Key::Character((b'0' + rng.pick(10) as u8) as char))),
                68..=73 => {
                    let button = [
                        Key::Left,
                        Key::Right,
                        Key::Up,
                        Key::Down,
                        Key::PageUp,
                        Key::PageDown,
                        Key::Backspace,
                    ][rng.pick(7)];
                    actions.extend(std::iter::repeat_n(key(button), 1 + rng.pick(6)));
                }
                74..=79 => {
                    let ch = b"'-,.;[]/!?:@\"^"[rng.pick(14)] as char;
                    actions.push(Action::Key(
                        Key::Character(ch),
                        Modifiers::default(),
                        PunctuationRepeat::Track,
                    ));
                    if rng.pick(4) == 0 {
                        actions.push(Action::Key(
                            Key::Character(ch),
                            Modifiers::default(),
                            PunctuationRepeat::Continue,
                        ));
                    }
                }
                80..=82 => {
                    let ch = b"123456789!@#$%^&*("[rng.pick(18)] as char;
                    actions.extend(std::iter::repeat_n(
                        Action::Key(
                            Key::Character(ch),
                            Modifiers {
                                control: true,
                                shift: true,
                                ..Modifiers::default()
                            },
                            PunctuationRepeat::Disabled,
                        ),
                        1 + rng.pick(5),
                    ));
                }
                83..=86 => actions.push(Action::Select(
                    [Pick::First, Pick::Partial, Pick::Prediction, Pick::Missing][rng.pick(4)],
                )),
                87..=89 => actions.push(Action::Refresh(rng.pick(CONTEXTS.len()))),
                90..=93 => actions.push(
                    [
                        Action::Interrupt,
                        Action::Discard,
                        Action::Clear,
                        Action::English(rng.pick(2) == 0),
                    ][rng.pick(4)],
                ),
                94 => actions.push(Action::AllowLearning(rng.pick(3) != 0)),
                95..=96 => actions.push(Action::Settings(Config::new(rng.pick(CONFIG_COUNT)))),
                _ => actions.push(
                    [
                        Action::Key(
                            Key::Character('.'),
                            Modifiers {
                                control: true,
                                ..Modifiers::default()
                            },
                            PunctuationRepeat::Disabled,
                        ),
                        Action::Key(
                            Key::Character('a'),
                            Modifiers {
                                alt: true,
                                ..Modifiers::default()
                            },
                            PunctuationRepeat::Disabled,
                        ),
                        Action::Key(
                            Key::Character('v'),
                            Modifiers {
                                command: true,
                                ..Modifiers::default()
                            },
                            PunctuationRepeat::Disabled,
                        ),
                        Action::Key(
                            Key::Backspace,
                            Modifiers {
                                repeat: true,
                                ..Modifiers::default()
                            },
                            PunctuationRepeat::Disabled,
                        ),
                        key(Key::Character('é')),
                    ][rng.pick(5)],
                ),
            }
        }
    }
    actions
}

#[derive(Debug, PartialEq)]
struct Visible {
    selected: String,
    remaining: String,
    candidates: Vec<Candidate>,
    page: Page,
    forced: Option<fusion_core::Language>,
    predicting: bool,
    composition_full: bool,
}

impl Visible {
    fn new(view: &View<'_>) -> Self {
        Self {
            selected: view.selected.into(),
            remaining: view.remaining.into(),
            candidates: view.candidates.into(),
            page: view.page,
            forced: view.forced_language,
            predicting: view.predicting,
            composition_full: view.composition_full,
        }
    }
}

#[derive(Default)]
struct Step {
    time: Option<Duration>,
    before_keys: String,
    partial: bool,
    prediction: bool,
    committed: bool,
    capped: bool,
}

struct Run<'a> {
    session: Session,
    engine: Engine<'a>,
    config: Config,
    before: Option<String>,
    allow_learning: bool,
}

type Failure = String;

fn require(ok: bool, reason: &str) -> Result<(), Failure> {
    if ok { Ok(()) } else { Err(reason.to_owned()) }
}

impl<'a> Run<'a> {
    fn new(pack: &'a DictionaryPack, dir: &Path) -> Self {
        let config = Config::default();
        let mut engine = Engine::new(config.settings());
        engine.attach_dictionaries(pack.views());
        engine
            .set_memory_file(Some(&dir.join("memory.log")))
            .unwrap();
        Self {
            session: Session::default(),
            engine,
            config,
            before: Some(String::new()),
            allow_learning: true,
        }
    }

    fn step(&mut self, action: Action) -> Result<Step, Failure> {
        let mut step = Step::default();
        let prior = self.session.view(&self.engine, false);
        let check_missing = matches!(action, Action::Select(Pick::Missing));
        let missing_number = !prior.remaining.is_empty()
            && matches!(action, Action::Key(key @ Key::Character('1'..='9'), modifiers, _)
                if !modifiers.control && !modifiers.alt && !modifiers.command
                    && self.session.selection_index(key).is_some_and(|index| index >= prior.candidates.len()));
        let number_state = missing_number.then(|| Visible::new(&prior));
        let missing_state = check_missing.then(|| (Visible::new(&prior), prior.commit.to_owned()));
        let was_predicting = prior.predicting;
        let old_keys = prior.remaining.to_owned();
        let old_selected = prior.selected.to_owned();
        let was_partial = !old_selected.is_empty();
        let was_english = self.session.english_mode();
        let old_page = prior.page;
        let context = Context {
            before: self.before.as_deref(),
            allow_learning: self.allow_learning,
        };
        let mut chosen = false;
        let mut mouse_selection = None;
        let view = match action {
            Action::Key(key, modifiers, repeat) => {
                let started = Instant::now();
                let view = self.session.key_with_punctuation(
                    &mut self.engine,
                    key,
                    modifiers,
                    context,
                    repeat,
                );
                step.time = Some(started.elapsed());
                view
            }
            Action::Select(pick) => {
                let index = match pick {
                    Pick::First if !was_predicting => Some(0),
                    Pick::Partial if !was_predicting => prior
                        .candidates
                        .iter()
                        .position(|c| c.covered_keys < prior.remaining.len()),
                    Pick::Prediction if was_predicting => Some(0),
                    Pick::Missing => Some(usize::MAX),
                    _ => None,
                };
                mouse_selection = index.and_then(|index| prior.candidates.get(index)).cloned();
                chosen = index
                    .is_some_and(|index| self.session.prepare_select(&self.engine, index, context));
                if chosen {
                    self.session.learn(&mut self.engine);
                }
                self.session.view(&self.engine, chosen)
            }
            Action::English(enabled) => self.session.set_english_mode(&self.engine, enabled),
            Action::Interrupt => {
                self.session.interrupt();
                self.session.view(&self.engine, false)
            }
            Action::Discard => {
                self.session.discard_composition();
                self.session.view(&self.engine, false)
            }
            Action::Clear => self.session.clear(&self.engine),
            Action::Refresh(index) => {
                self.before = CONTEXTS[index].map(str::to_owned);
                self.session.refresh(&self.engine, self.before.as_deref())
            }
            Action::Settings(config) => {
                self.config = config;
                let mut settings = config.settings();
                settings.punctuation_mode = self.engine.settings().punctuation_mode;
                self.engine.update_settings(settings);
                self.engine.set_incognito(config.incognito());
                self.session.refresh(&self.engine, context.before)
            }
            Action::AllowLearning(allow) => {
                self.allow_learning = allow;
                self.session.view(&self.engine, false)
            }
        };
        if let Some((visible, commit)) = missing_state {
            require(
                !chosen && Visible::new(&view) == visible && view.commit == commit,
                "missing selection changed session",
            )?;
        }
        if let Some(visible) = number_state {
            require(
                Visible::new(&view) == visible && view.commit.is_empty(),
                "missing numeric candidate changed composition",
            )?;
        }
        let key_event = matches!(action, Action::Key(..) | Action::English(_)) || chosen;
        let active = !view.remaining.is_empty();
        require(
            active || view.selected.is_empty(),
            "orphaned partial selection",
        )?;
        require(
            !active || !view.predicting,
            "composing and predicting simultaneously",
        )?;
        require(
            active || view.predicting || view.candidates.is_empty(),
            "idle candidates",
        )?;
        require(
            !view.predicting || (!view.candidates.is_empty() && view.forced_language.is_none()),
            "inconsistent prediction state",
        )?;
        require(
            view.remaining.len() <= MAX_KEYS,
            "composition exceeded MAX_KEYS",
        )?;
        require(
            (view.remaining.len() != MAX_KEYS || view.composition_full)
                && (!view.composition_full || active),
            "inconsistent composition limit flag",
        )?;
        require(
            view.candidates.len() <= PAGE_SIZE && view.page.has_previous == (view.page.index > 0),
            "invalid page metadata",
        )?;
        require(
            (active && !view.candidates.is_empty()) || view.page == Page::default(),
            "page without composing candidates",
        )?;
        // A regular page can end early so rare mixed readings start on their own page.
        let rare = view
            .candidates
            .first()
            .is_some_and(|c| c.source == CandidateSource::RareMixedReading);
        for c in view.candidates {
            require(
                (c.source == CandidateSource::RareMixedReading) == rare,
                "ordinary and rare candidates shared a page",
            )?;
            require(
                !c.text.is_empty() && c.score.is_finite(),
                "empty candidate or non-finite score",
            )?;
            require(
                view.remaining.is_char_boundary(c.covered_keys),
                "candidate coverage exceeds remaining keys",
            )?;
            require(
                (c.covered_keys == 0) == view.predicting
                    && (c.source == CandidateSource::AfterCommitPrediction) == view.predicting,
                "incorrect candidate kind or coverage",
            )?;
            require(
                view.forced_language.is_none_or(|lang| c.language == lang),
                "candidate outside forced language",
            )?;
        }
        require(
            view.forced_language
                .is_none_or(|lang| self.config.language_options().enabled(lang)),
            "disabled forced language",
        )?;
        require(
            !view.handled || view.delete_before == 0 || !view.commit.is_empty(),
            "punctuation deletion without replacement",
        )?;
        if let Action::Key(button, modifiers, _) = action
            && !modifiers.control
            && !modifiers.command
            && !modifiers.alt
            && !was_english
        {
            match button {
                Key::Escape => require(
                    !active && !view.predicting,
                    "Escape left a composition or prediction",
                )?,
                Key::Enter if !old_keys.is_empty() => require(
                    !active && view.commit.strip_prefix(&old_selected) == Some(old_keys.as_str()),
                    "Enter did not commit the selected text and pending keys",
                )?,
                Key::Backspace if !was_partial => {
                    let mut expected = old_keys.clone();
                    expected.pop();
                    require(
                        view.remaining == expected,
                        "backspace did not remove exactly one key",
                    )?;
                }
                Key::Character(c) if c.is_ascii_alphabetic() => {
                    step.capped = old_keys.len() == MAX_KEYS;
                    if !was_partial && old_keys.len() < MAX_KEYS {
                        let mut expected = old_keys.clone();
                        expected.push(c);
                        require(
                            view.remaining == expected,
                            "letter and composition diverged",
                        )?;
                    } else if step.capped {
                        require(
                            view.remaining == old_keys,
                            "over-limit letter changed composition",
                        )?;
                    }
                }
                Key::Left | Key::PageUp => require(
                    view.page.index == old_page.index
                        || view.page.index.checked_add(1) == Some(old_page.index),
                    "previous page jumped",
                )?,
                Key::Right | Key::PageDown => require(
                    view.page.index == old_page.index
                        || (old_page.has_next && view.page.index == old_page.index + 1),
                    "next page jumped",
                )?,
                _ => {}
            }
        }
        if matches!(action, Action::Clear | Action::Discard)
            || matches!(action, Action::English(enabled) if enabled != was_english)
        {
            require(!active && !view.predicting, "reset left active state")?;
        }
        if chosen {
            step.partial = active;
            step.prediction = was_predicting;
            require(
                active == view.commit.is_empty(),
                "selection did not partially select or commit",
            )?;
            let candidate = mouse_selection
                .as_ref()
                .expect("accepted a missing candidate");
            if active {
                require(
                    view.selected.strip_prefix(&old_selected) == Some(candidate.text.as_str())
                        && old_keys.get(candidate.covered_keys..) == Some(view.remaining),
                    "partial selection did not consume the displayed candidate's keys",
                )?;
            } else {
                let expected = old_selected + &candidate.text;
                require(
                    view.commit == expected
                        || view.commit.strip_prefix(' ') == Some(expected.as_str()),
                    "selection committed different text than the displayed candidate",
                )?;
            }
        }
        if key_event {
            step.committed = !view.commit.is_empty();
            require(
                view.handled || !step.committed,
                "unhandled event committed text",
            )?;
            if let Some(before) = &mut self.before {
                for _ in 0..view.delete_before {
                    before.pop();
                }
                before.push_str(view.commit);
                if let Action::Key(key, modifiers, _) = action
                    && !view.handled
                    && !modifiers.alt
                    && !modifiers.control
                    && !modifiers.command
                {
                    match key {
                        Key::Character(c) => before.push(c),
                        Key::Backspace => {
                            before.pop();
                        }
                        Key::Enter => before.push('\n'),
                        _ => {}
                    }
                }
                if before.len() > 512 {
                    let start = before.ceil_char_boundary(before.len() - 512);
                    before.drain(..start);
                }
            }
        }
        let page = view.page;
        let forced = view.forced_language;
        let candidate_count = view.candidates.len();
        let predicting = view.predicting;
        let composition_full = view.composition_full;
        require(
            active == self.session.is_composing()
                && predicting == self.session.is_predicting()
                && composition_full == self.session.is_composition_full()
                && page == self.session.page()
                && forced == self.session.forced_language()
                && candidate_count == self.session.candidates().len(),
            "View disagrees with Session",
        )?;
        require(
            !self.session.english_mode() || (!active && !predicting),
            "active in English passthrough mode",
        )?;
        step.before_keys = old_keys;
        Ok(step)
    }
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = env::temp_dir().join(format!(
                "fusion-session-fuzz-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create {}: {error}", dir.display()),
            }
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn checked_step(run: &mut Run<'_>, action: Action) -> Result<Step, Failure> {
    catch_unwind(AssertUnwindSafe(|| run.step(action))).unwrap_or_else(|error| {
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied());
        Err(format!("panic: {}", message.unwrap_or("unknown payload")))
    })
}

fn minimize(mut actions: Vec<Action>, mut fails: impl FnMut(&[Action]) -> bool) -> Vec<Action> {
    // Remove blocks, then single actions. Keep the triggering final action fixed.
    let mut width = actions.len().saturating_sub(1).div_ceil(2);
    while width != 0 {
        let mut start = 0;
        let mut reduced = false;
        while start < actions.len() - 1 {
            let end = (start + width).min(actions.len() - 1);
            let mut trial = actions.clone();
            trial.drain(start..end);
            if fails(&trial) {
                actions = trial;
                reduced = true;
            } else {
                start = end;
            }
        }
        if !reduced {
            width /= 2;
        }
    }
    actions
}

fn replay(pack: &DictionaryPack, actions: &[Action]) -> Result<Step, Failure> {
    let temp = Temp::new();
    let mut run = Run::new(pack, &temp.0);
    for &action in &actions[..actions.len() - 1] {
        checked_step(&mut run, action).map_err(|failure| format!("earlier failure: {failure}"))?;
    }
    checked_step(&mut run, actions[actions.len() - 1])
}

#[derive(Default)]
struct Statistics {
    counts: BTreeMap<Config, usize>,
    top: Vec<(Duration, usize, usize, Config, Action, String)>,
    long_max: [Duration; 4],
    keys: usize,
    slow: usize,
    commits: usize,
    partial: usize,
    prediction: usize,
    capped: usize,
    commit_max: Option<(Duration, usize, usize, Config, Action, String)>,
    commits_over_10ms: usize,
}

fn budget() -> Duration {
    let limits: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/latency_budget.json")).unwrap();
    Duration::from_secs_f64(limits["max_ms"].as_f64().unwrap() / 1000.0)
}

fn fuzz(pack: &DictionaryPack, name: &str, count: usize, seed: u64) {
    let mut stats = Statistics::default();
    let mut rng = Random(seed);
    let limit = budget();
    let mut violations = 0;
    let mut trace = 0;
    let mut persisted_learning = false;
    while stats.keys < count {
        let temp = Temp::new();
        let mut run = Run::new(pack, &temp.0);
        let actions = generate(
            &mut rng,
            trace,
            if count < 10_000 { 54 } else { 300 },
            trace.is_multiple_of(11),
        );
        for (index, &action) in actions.iter().enumerate() {
            let step = checked_step(&mut run, action).unwrap_or_else(|error| {
                let smallest = minimize(actions[..=index].to_vec(), |trial| {
                    replay(pack, trial).err().as_ref() == Some(&error)
                });
                panic!(
                    "{name} seed={seed:#x} trace={trace} event={index} {}: {error}\n{smallest:#?}",
                    run.config.label()
                );
            });
            stats.commits += usize::from(step.committed);
            stats.partial += usize::from(step.partial);
            stats.prediction += usize::from(step.prediction);
            stats.capped += usize::from(step.capped);
            if let Some(time) = step.time {
                stats.keys += 1;
                *stats.counts.entry(run.config).or_default() += 1;
                let length_class = match step.before_keys.len() {
                    0..=31 => 0,
                    32..=63 => 1,
                    64..=127 => 2,
                    _ => 3,
                };
                stats.long_max[length_class] = stats.long_max[length_class].max(time);
                if step.committed {
                    stats.commits_over_10ms += usize::from(time > Duration::from_millis(10));
                    if stats.commit_max.as_ref().is_none_or(|peak| time > peak.0) {
                        stats.commit_max = Some((
                            time,
                            trace,
                            index,
                            run.config,
                            action,
                            step.before_keys.clone(),
                        ));
                    }
                    if !cfg!(debug_assertions) && time > Duration::from_millis(10) {
                        let replays: Vec<_> = (0..3)
                            .map(|_| replay(pack, &actions[..=index]).map(|step| step.time))
                            .collect();
                        eprintln!(
                            "slow commit trace={trace} event={index}: {time:?}, replayed {replays:?}"
                        );
                    }
                }
                if stats.top.len() < 10 || time > stats.top.last().unwrap().0 {
                    stats
                        .top
                        .push((time, trace, index, run.config, action, step.before_keys));
                    stats.top.sort_by_key(|sample| std::cmp::Reverse(sample.0));
                    stats.top.truncate(10);
                }
                if !cfg!(debug_assertions) && time > limit {
                    stats.slow += 1;
                    let prefix = &actions[..=index];
                    eprintln!(
                        "over budget: {name} seed={seed:#x} trace={trace} event={index} {} {action:?} {:.3} ms",
                        run.config.label(),
                        time.as_secs_f64() * 1000.0
                    );
                    let slow = |trial: &[Action]| {
                        (0..3).all(|_| {
                            replay(pack, trial)
                                .ok()
                                .and_then(|step| step.time)
                                .is_some_and(|time| time > limit)
                        })
                    };
                    if slow(prefix) {
                        violations += 1;
                        let smallest = minimize(prefix.to_vec(), slow);
                        eprintln!("repeatable over-budget sequence: {smallest:#?}");
                    } else {
                        eprintln!("did not repeat on all 3 replays; original sequence: {prefix:?}");
                    }
                }
            }
            if stats.keys == count {
                break;
            }
        }
        persisted_learning |=
            fs::metadata(temp.0.join("memory.log")).is_ok_and(|metadata| metadata.len() > 0);
        trace += 1;
        if trace.is_multiple_of(50) && count >= 10_000 {
            eprintln!("{name} seed={seed:#x}: {}/{} keys", stats.keys, count);
        }
    }
    println!(
        "{name} seed={seed:#x}: {} keys, {} commits, {} partial picks, {} prediction picks, {} rejected over-limit letters, {} over budget, {violations} reproducible",
        stats.keys, stats.commits, stats.partial, stats.prediction, stats.capped, stats.slow
    );
    if count == FULL_KEYS {
        assert_eq!(
            stats.counts.len(),
            CONFIG_COUNT,
            "missing full-run settings coverage"
        );
    }
    for (config, count) in stats.counts {
        println!("  {:5} {}", count, config.label());
    }
    for (range, time) in ["0–31", "32–63", "64–127", "128"]
        .into_iter()
        .zip(stats.long_max)
    {
        println!(
            "  unconverted keys {range}: max {:.3} ms",
            time.as_secs_f64() * 1000.0
        );
    }
    for (time, trace, index, config, action, remaining) in stats.top {
        println!(
            "  {:.3} ms trace={trace} event={index} {} {action:?} after {remaining:?}",
            time.as_secs_f64() * 1000.0,
            config.label()
        );
    }
    if let Some((time, trace, index, config, action, remaining)) = stats.commit_max {
        println!(
            "  slowest commit key: {:.3} ms trace={trace} event={index} {} {action:?} after {remaining:?}; {} commits over 10 ms",
            time.as_secs_f64() * 1000.0,
            config.label(),
            stats.commits_over_10ms,
        );
    }
    if count >= QUICK_KEYS {
        assert!(
            stats.commits > 0
                && stats.partial > 0
                && stats.prediction > 0
                && stats.capped > 0
                && persisted_learning,
            "missing scenario coverage"
        );
    }
    assert_eq!(
        violations,
        0,
        "{name}: reproducible keys above {} ms",
        limit.as_millis()
    );
}

#[test]
fn fixture_keys() {
    fuzz(
        &DictionaryPack::fixtures().unwrap(),
        "fixtures",
        QUICK_KEYS,
        SEED,
    );
}

#[test]
#[ignore = "run by hand in release mode against the complete dictionaries"]
fn full_keys() {
    let Some(home) = env::var_os("FUSION_IME_HOME") else {
        eprintln!("Skipping full key fuzz: FUSION_IME_HOME is not set");
        return;
    };
    let dir = PathBuf::from(home).join("dict");
    if !dir.is_dir()
        || Kind::ALL
            .into_iter()
            .filter(|kind| !kind.is_optional())
            .any(|kind| !dir.join(kind.file_name()).is_file())
    {
        eprintln!(
            "Skipping full key fuzz: no complete dictionaries at {}",
            dir.display()
        );
        return;
    }
    let pack =
        DictionaryPack::load(&dir).unwrap_or_else(|err| panic!("load {}: {err}", dir.display()));
    let count = env::var("FUSION_IME_FUZZ_KEYS").map_or(FULL_KEYS, |count| {
        count.parse().expect("positive key count")
    });
    assert!(count > 0, "key count must be positive");
    fuzz(&pack, "full", count, SEED);
}
