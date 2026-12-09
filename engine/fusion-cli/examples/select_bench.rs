//! Compare confirmed selections with and without a temporary learning journal.

use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use fusion_cli::DictionaryPack;
use fusion_core::{Engine, Settings};
use fusion_session::{Context, Key, Modifiers, Session};

const WORDS: [&str; 14] = [
    "women", "zhongguo", "xiaohe", "ceshi", "shurufa", "jintian", "mingtian", "pengyou", "gongzuo",
    "xuexi", "diannao", "shouji", "kafei", "dianying",
];

struct TempDir(PathBuf);

impl TempDir {
    fn create(home: &Path) -> io::Result<Self> {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        // A counter keeps names unique when the clock is coarse (macOS: microseconds).
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = home.join(format!("select-bench-{}-{id}-{serial}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn journal_header(path: &Path) -> io::Result<[u8; 37]> {
    let mut header = [0; 37];
    fs::File::open(path)?.read_exact(&mut header)?;
    Ok(header)
}

fn report(label: &str, samples: &mut [Duration]) {
    if samples.is_empty() {
        println!("{label}: 0 samples");
        return;
    }
    samples.sort_unstable();
    let ms = |percent: usize| {
        samples[(samples.len() * percent).div_ceil(100) - 1].as_secs_f64() * 1000.0
    };
    let slow = samples
        .iter()
        .filter(|&&value| value > Duration::from_millis(5))
        .count();
    println!(
        "{label}: n={} P50={:.3} P95={:.3} P99={:.3} max={:.3} ms, >5 ms={slow}",
        samples.len(),
        ms(50),
        ms(95),
        ms(99),
        ms(100)
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").ok_or("load scripts/env first")?);
    let rounds = env::args()
        .nth(1)
        .map_or(Ok(8000), |value| value.parse::<usize>())?;
    let pack = DictionaryPack::load(&home.join("dict"))?;
    let temp = TempDir::create(&home)?;
    let path = temp.0.join("memory.log");
    let context = Context {
        before: Some(""),
        allow_learning: true,
    };
    for with_file in [false, true] {
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut session = Session::default();
        let mut select = Vec::with_capacity(rounds);
        let mut rewrites = Vec::new();
        let mut idle_compactions = Vec::new();
        let mut slow = BTreeMap::new();
        let mut zhongguo = Vec::new();
        let mut whole_word_selects = Vec::new();
        let mut header = None;
        for round in 0..rounds {
            if with_file && round == WORDS.len() * 3 {
                engine.set_memory_file(Some(&path))?;
            }
            let keys = WORDS[round % WORDS.len()];
            let index = round % 3;
            session.clear(&engine);
            for ch in keys.chars() {
                session.key(
                    &mut engine,
                    Key::Character(ch),
                    Modifiers::default(),
                    context,
                );
            }
            let candidate = &session.candidates()[index];
            let text = candidate.text.clone();
            let whole_word = candidate.covered_keys == keys.len();
            let now = Instant::now();
            let view = session
                .select(&mut engine, index, context)
                .expect("candidate present");
            let elapsed = now.elapsed();
            assert_eq!(!view.commit.is_empty(), whole_word);
            if round < WORDS.len() * 3 {
                continue;
            }
            select.push(elapsed);
            if keys == "zhongguo" && index != 0 {
                zhongguo.push(elapsed);
            }
            if whole_word && index != 0 {
                whole_word_selects.push(elapsed);
            }
            if elapsed > Duration::from_millis(5) {
                *slow.entry((keys, index, text, whole_word)).or_insert(0) += 1;
            }
            if with_file && let Ok(next) = journal_header(&path) {
                if header.is_some_and(|header| header != next) {
                    rewrites.push(elapsed);
                    println!(
                        "rewrite at select {} ({keys}, index {index}): {:.3} ms",
                        round + 1,
                        elapsed.as_secs_f64() * 1000.0
                    );
                }
                header = Some(next);
            }
            if with_file && (round + 1).is_multiple_of(64) {
                let now = Instant::now();
                if engine.maintain_memory()? {
                    let elapsed = now.elapsed();
                    idle_compactions.push(elapsed);
                    header = Some(journal_header(&path)?);
                    println!(
                        "idle compaction after select {}: {:.3} ms",
                        round + 1,
                        elapsed.as_secs_f64() * 1000.0
                    );
                }
            }
        }
        println!("\nMemory file: {with_file}");
        report("select", &mut select);
        report("zhongguo, index 1/2", &mut zhongguo);
        report("whole word, index 1/2", &mut whole_word_selects);
        report(
            "journal rewrites during select (excluding creation)",
            &mut rewrites,
        );
        report("idle compactions", &mut idle_compactions);
        println!("Slow selections (keys, zero-based index, text, whole word): {slow:?}");
    }
    Ok(())
}
