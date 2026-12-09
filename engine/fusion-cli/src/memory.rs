//! Repeatable heap measurements through the same session used by the input methods.

mod allocator;

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Engine, Language, Settings,
    ranking::{LearningKind, RankingMemory},
};
use fusion_session::{Context, Key, Modifiers, Session};
use serde::Deserialize;

use super::latency::long::MemoryMode;
use super::latency::{self, INPUTS, Input, Languages, Scheme};

const DEFAULT_BUDGET: &str = include_str!("../../../data/memory_budget.json");
const LONG_KEYS: usize = 20_000;

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    peak_live_bytes: usize,
    max_block_bytes: usize,
    average_bytes_per_key: u64,
    max_growth_percent: usize,
    long_composition_average_bytes_per_key: Option<u64>,
}

impl Budget {
    fn parse(text: &str) -> Result<Self, String> {
        let budget: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if budget.peak_live_bytes == 0
            || budget.max_block_bytes == 0
            || budget.average_bytes_per_key == 0
            || budget.max_growth_percent > 10
            || budget.long_composition_average_bytes_per_key == Some(0)
        {
            return Err("heap byte limits must be positive and long-run growth at most 10%".into());
        }
        Ok(budget)
    }
}

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new(home: &Path) -> Result<Self, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        // A counter keeps names unique when the clock is coarse (macOS: microseconds).
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = home.join(format!(
            "memory-check-{}-{}-{id}",
            std::process::id(),
            now.as_nanos()
        ));
        fs::create_dir(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!(
                "Could not remove benchmark directory {}: {error}",
                self.0.display()
            );
        }
    }
}

#[derive(Default)]
struct Keys {
    count: usize,
    bytes: u64,
    most_bytes: u64,
    max_block: usize,
    block_case: String,
}

struct Typist<'a, 'd> {
    engine: &'a mut Engine<'d>,
    session: Session,
    document: String,
    metrics: Keys,
    case: String,
    position: usize,
}

impl<'a, 'd> Typist<'a, 'd> {
    fn new(engine: &'a mut Engine<'d>) -> Self {
        Self {
            engine,
            session: Session::default(),
            document: String::new(),
            metrics: Keys::default(),
            case: String::new(),
            position: 0,
        }
    }

    fn reset(&mut self, case: &str, context: &str) {
        self.session.clear(self.engine);
        self.document.clear();
        self.document.push_str(context);
        self.case.clear();
        self.case.push_str(case);
        self.position = 0;
    }

    fn press(&mut self, key: Key) -> bool {
        let context = Context {
            before: Some(&self.document),
            allow_learning: true,
        };
        allocator::begin_key();
        let view = self
            .session
            .key(self.engine, key, Modifiers::default(), context);
        let (bytes, block) = allocator::key();
        self.metrics.count += 1;
        self.position += 1;
        self.metrics.bytes += bytes;
        self.metrics.most_bytes = self.metrics.most_bytes.max(bytes);
        if block > self.metrics.max_block {
            self.metrics.max_block = block;
            self.metrics.block_case = format!("{} #{} {key:?}", self.case, self.position);
        }
        for _ in 0..view.delete_before {
            self.document.pop();
        }
        if view.handled {
            self.document.push_str(view.commit);
        } else if let Key::Character(ch) = key {
            self.document.push(ch);
        }
        view.handled
    }

    fn type_keys(&mut self, keys: &str) {
        for ch in keys.chars() {
            self.press(Key::Character(ch));
        }
    }

    fn choose(&mut self, text: &str, covered_keys: usize) -> Result<(), String> {
        for _ in 0..10 {
            if let Some(index) = self.session.candidates().iter().position(|candidate| {
                candidate.text == text && candidate.covered_keys == covered_keys
            }) {
                self.press(Key::Character(char::from(b'1' + index as u8)));
                return Ok(());
            }
            if !self.session.page().has_next {
                break;
            }
            self.press(Key::PageDown);
        }
        Err(format!("{}: could not select {text}", self.case))
    }

    fn workflow(
        &mut self,
        inputs: &[Input],
        scheme: Scheme,
        languages: Languages,
    ) -> Result<(), String> {
        for input in inputs
            .iter()
            .filter(|input| latency::applies(input, scheme))
        {
            self.reset(&input.keys, &input.context);
            self.type_keys(&input.keys);
        }

        let (page, parts, first_len, first_word, second_word, china) = match scheme {
            Scheme::Quanpin => ("ben", "xiaohe", 4, "ronghe", "shurufa", "zhongguo"),
            Scheme::Xiaohe => ("bf", "xnhe", 2, "rshe", "uurufa", "vsgo"),
            Scheme::Weiruan => ("bf", "xche", 2, "rshe", "uurufa", "vsgo"),
        };
        self.reset("Chinese paging", "");
        self.type_keys(page);
        self.press(Key::PageDown);
        if self.session.page().index != 1 {
            return Err("Chinese paging did not reach page 2".into());
        }
        self.press(Key::PageUp);

        if languages == Languages::All {
            self.reset("Japanese Tab paging (ko)", "");
            self.type_keys("ko");
            for _ in 0..3 {
                self.press(Key::Tab);
                if self.session.forced_language() == Some(Language::Japanese) {
                    break;
                }
            }
            self.press(Key::PageDown);
            if self.session.page().index != 1
                || self.session.forced_language() != Some(Language::Japanese)
            {
                return Err("Japanese Tab paging did not reach page 2".into());
            }
            self.press(Key::PageUp);
        }

        self.reset("partial selection", "");
        self.type_keys(parts);
        self.choose("小", first_len)?;
        self.choose("和", parts.len() - first_len)?;
        if self.document != "小和" {
            return Err("partial selection did not commit 小和".into());
        }

        self.reset("selection and prediction", "");
        self.type_keys(china);
        self.choose("中国", china.len())?;
        if !self.session.is_predicting() {
            return Err("committing 中国 did not produce a prediction".into());
        }
        self.press(Key::Character('1'));

        self.reset("automatic word creation", "");
        for (keys, word) in [(first_word, "融合"), (second_word, "输入法")] {
            self.type_keys(keys);
            self.choose(word, keys.len())?;
        }
        Ok(())
    }
}

fn print_heap(label: &str, heap: &allocator::Heap) {
    println!(
        "  {label}: live={} peak={} max_block={}",
        heap.live, heap.peak, heap.max_block
    );
}

fn print_keys(keys: &Keys) {
    println!(
        "  keys={} total_key_bytes={} average_bytes_per_key={:.1} max_key_bytes={} max_key_block={} ({})",
        keys.count,
        keys.bytes,
        keys.bytes as f64 / keys.count as f64,
        keys.most_bytes,
        keys.max_block,
        keys.block_case
    );
}

fn within_budget(budget: &Budget, heap: &allocator::Heap, keys: &Keys) -> bool {
    heap.peak <= budget.peak_live_bytes
        && heap.max_block <= budget.max_block_bytes
        && u128::from(keys.bytes) <= u128::from(budget.average_bytes_per_key) * keys.count as u128
}

fn benchmark(
    home: &Path,
    dictionary: &Path,
    inputs: &[Input],
    scheme: Scheme,
    languages: Languages,
    budget: &Budget,
) -> Result<bool, String> {
    println!("{}/{}", scheme.id(), languages.id());
    allocator::begin_phase();
    // SAFETY: The measured production dictionary is read-only. Nothing in the
    // benchmark writes there; its learning log is created in a new directory.
    let pack = unsafe { DictionaryPack::map_with_languages(dictionary, languages.options()) }?;
    let mut settings = Settings {
        input_mode: scheme.input_mode(),
        languages: languages.options(),
        ..Settings::default()
    };
    settings.prediction.after_commit = true;
    let memory = RankingMemory::default();
    let mut engine = Engine::with_ranking_memory(settings, memory.clone());
    engine.attach_dictionaries(pack.views());
    let scratch = Scratch::new(home)?;
    let journal = scratch.0.join("memory.log");
    engine
        .set_memory_file(Some(&journal))
        .map_err(|error| error.to_string())?;
    let loaded = allocator::phase();
    print_heap("loaded", &loaded);

    allocator::begin_phase();
    let mut typist = Typist::new(&mut engine);
    // Two identical passes also promote the automatic word from pending.
    for _ in 0..2 {
        typist.workflow(inputs, scheme, languages)?;
    }
    let short = allocator::phase();
    print_heap("workflow end", &short);
    print_keys(&typist.metrics);
    let mut passed = loaded.peak <= budget.peak_live_bytes
        && loaded.max_block <= budget.max_block_bytes
        && within_budget(budget, &short, &typist.metrics);
    if scheme == Scheme::Quanpin && languages == Languages::All {
        let keys_per_pass = typist.metrics.count / 2;
        let rounds = LONG_KEYS.div_ceil(2 * keys_per_pass);
        let mut half_peaks = [0; 2];
        for (half, peak) in half_peaks.iter_mut().enumerate() {
            typist.metrics = Keys::default();
            allocator::begin_phase();
            for _ in 0..rounds {
                typist.workflow(inputs, scheme, languages)?;
            }
            let heap = allocator::phase();
            *peak = heap.peak;
            print_heap(
                if half == 0 {
                    "long first half"
                } else {
                    "long second half"
                },
                &heap,
            );
            print_keys(&typist.metrics);
            passed &= within_budget(budget, &heap, &typist.metrics);
        }
        passed &= half_peaks[1] as u128 * 100
            <= half_peaks[0] as u128 * (100 + budget.max_growth_percent) as u128;
    }
    if !journal.is_file() || typist.engine.memory_status().last_error.is_some() {
        return Err("benchmark learning log was not saved".into());
    }
    let entries = memory.learning_entries();
    if !entries
        .iter()
        .any(|entry| matches!(entry.kind, LearningKind::Selection))
        || !entries
            .iter()
            .any(|entry| matches!(entry.kind, LearningKind::Word) && entry.text == "融合输入法")
    {
        return Err("benchmark did not learn a selection and promote 融合输入法".into());
    }
    drop(typist);
    drop((engine, memory, entries));
    let long_budget = Budget {
        average_bytes_per_key: budget
            .long_composition_average_bytes_per_key
            .unwrap_or(budget.average_bytes_per_key),
        ..*budget
    };
    let long_inputs = latency::long::inputs(scheme);
    for (mode, label) in [
        (MemoryMode::Blank, "128 keys"),
        (MemoryMode::Learned, "128 keys learned"),
        (MemoryMode::FileLearned, "128 keys file-learned"),
    ] {
        let mut engine = Engine::new(Settings {
            input_mode: scheme.input_mode(),
            languages: languages.options(),
            ..Settings::default()
        });
        engine.attach_dictionaries(pack.views());
        if matches!(mode, MemoryMode::Learned) {
            let count = latency::long::learn(&mut engine, scheme, home)?;
            println!("  learned {count} overlapping phrases for long compositions");
        } else {
            let journal = scratch.0.join("long-memory.log");
            mode.prepare(&mut engine, scheme, &journal)?;
        }
        let mut typist = Typist::new(&mut engine);
        allocator::begin_phase();
        let before = allocator::phase().live;
        let mut at_limit = 0;
        for (index, input) in long_inputs.iter().enumerate() {
            let case = format!("128-key case {}", index + 1);
            typist.reset(&case, "");
            typist.type_keys(&input.keys);
            if !typist.session.is_composition_full() {
                return Err("memory benchmark did not reach the composition limit".into());
            }
            at_limit = at_limit.max(allocator::phase().live);
        }
        let heap = allocator::phase();
        print_heap(label, &heap);
        print_keys(&typist.metrics);
        typist.reset("", "");
        println!(
            "  before composition={before} live at 128 keys={at_limit} after clear={}",
            allocator::phase().live
        );
        passed &= within_budget(&long_budget, &heap, &typist.metrics);
    }
    Ok(passed)
}

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    let (budget_path, check) = match args.as_slice() {
        [] => (None, true),
        [flag] if flag == "--report-only" => (None, false),
        [flag, path] if flag == "--budget" => (Some(Path::new(path)), true),
        [flag] if flag == "-h" || flag == "--help" => {
            println!(
                "Usage: fusion-cli memory [--report-only | --budget PATH]\nUses FUSION_IME_HOME/dict with a temporary learning log."
            );
            return Ok(());
        }
        _ => return Err("expected --report-only or --budget PATH".into()),
    };
    let home = PathBuf::from(
        env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?,
    );
    let dictionary = home.join("dict");
    if !latency::complete_dictionary(&dictionary)? {
        println!("跳过堆内存守门：没有完整词典");
        return Ok(());
    }
    let budget_text = budget_path
        .map(|path| {
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()?;
    let budget = Budget::parse(budget_text.as_deref().unwrap_or(DEFAULT_BUDGET))?;
    let inputs: Vec<_> = latency::parse_inputs(INPUTS)?
        .into_iter()
        .filter(|input| input.keys.len() < 64)
        .collect();
    println!("Rust heap in requested bytes (read-only dictionary mappings excluded)");
    println!(
        "Limits: peak={} max_block={} average_bytes_per_key={} long_growth={}%",
        budget.peak_live_bytes,
        budget.max_block_bytes,
        budget.average_bytes_per_key,
        budget.max_growth_percent
    );
    if let Some(average) = budget.long_composition_average_bytes_per_key {
        println!("128-key limits: average_bytes_per_key={average} (same live peak and max_block)");
    }
    allocator::start();
    let mut passed = true;
    for scheme in Scheme::ALL {
        for languages in Languages::ALL {
            if !benchmark(&home, &dictionary, &inputs, scheme, languages, &budget)? {
                println!("  heap budget exceeded");
                passed = false;
            }
        }
    }
    let total_peak = allocator::peak();
    println!(
        "All workflows ended: live={} peak={total_peak}",
        allocator::phase().live
    );
    if check && (!passed || total_peak > budget.peak_live_bytes) {
        return Err("heap budget exceeded".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heap_guard_checks_each_limit_and_includes_equal_values() {
        let budget = Budget::parse(DEFAULT_BUDGET).unwrap();
        let heap = allocator::Heap {
            live: 1,
            peak: budget.peak_live_bytes,
            max_block: budget.max_block_bytes,
        };
        let mut keys = Keys {
            count: 2,
            bytes: budget.average_bytes_per_key * 2,
            ..Keys::default()
        };
        assert!(within_budget(&budget, &heap, &keys));
        keys.bytes += 1;
        assert!(!within_budget(&budget, &heap, &keys));
        keys.bytes -= 1;
        assert!(!within_budget(
            &budget,
            &allocator::Heap {
                peak: heap.peak + 1,
                ..heap
            },
            &keys,
        ));
        assert!(!within_budget(
            &budget,
            &allocator::Heap {
                max_block: heap.max_block + 1,
                ..heap
            },
            &keys,
        ));
        assert!(Budget::parse(&DEFAULT_BUDGET.replace(": 10", ": 11")).is_err());
    }
}
