use std::{
    fs::{self, OpenOptions},
    path::PathBuf,
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

use super::*;
use crate::{Engine, Query, ranking::RankingOptions};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "fusion-memory-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn word(text: &str, keys: &str, source: CandidateSource) -> Candidate {
    candidate(text, Language::Chinese, keys, source, 0.0, keys.len())
}

fn learn(engine: &mut Engine<'_>, keys: &str, candidate: &Candidate, app: Option<&str>) {
    let result = engine.try_record_selection(
        SelectionFeedback {
            keys,
            candidate,
            allow_learning: true,
        },
        app,
    );
    // Parallel tests share one disk, so a writer may briefly wait past the lock timeout.
    // The engine keeps the failed batch and writes it on retry; never record it twice.
    if let Err(error) = result {
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "{error}");
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            if engine.retry_memory().is_ok() {
                return;
            }
        }
        panic!("memory retry kept failing");
    }
}

fn names(engine: &Engine<'_>, keys: &str) -> Vec<String> {
    engine
        .candidates(Query {
            keys,
            context_before_cursor: "",
            limit: 9,
        })
        .into_iter()
        .map(|candidate| candidate.text)
        .collect()
}

fn attach(path: &Path) -> Engine<'static> {
    let engine = Engine::new(Settings::default());
    engine.set_memory_file(Some(path)).unwrap();
    engine
}

fn filler() -> Candidate {
    let mut item = word("填充", "filler", CandidateSource::Dictionary);
    item.reading = "a".repeat(1500);
    item
}

fn fill_journal(engine: &mut Engine<'_>, path: &Path, limit: u64) {
    let item = filler();
    for _ in 0..5000 {
        if fs::metadata(path).is_ok_and(|metadata| metadata.len() >= limit) {
            return;
        }
        learn(engine, "filler", &item, None);
    }
    panic!("journal did not reach {limit} bytes");
}

#[test]
fn idle_compaction_discards_stale_snapshot_after_peer_appends_and_is_killed() {
    const CHILD_PATH: &str = "FUSION_IME_TEST_COMPACTION_JOURNAL";
    if let Some(path) = std::env::var_os(CHILD_PATH).map(PathBuf::from) {
        let mut child = attach(&path);
        let item = word("并发词", "bingfaci", CandidateSource::UserDictionary);
        learn(&mut child, "bingfaci", &item, None);
        learn(&mut child, "bingfaci", &item, None);
        fs::write(path.with_extension("ready"), b"appended").unwrap();
        loop {
            std::thread::park();
        }
    }
    let scratch = Scratch::new();
    let path = scratch.0.join("memory.log");
    let mut writer = attach(&path);
    fill_journal(&mut writer, &path, store::MAX_JOURNAL_BYTES);

    let memory = writer.memory.0.read().unwrap();
    let mut old_snapshot = memory
        .store
        .as_ref()
        .unwrap()
        .compaction()
        .unwrap()
        .unwrap();
    let selections = memory.selections.clone();
    drop(memory);
    old_snapshot.stage(&selections).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "ranking::memory::tests::idle_compaction_discards_stale_snapshot_after_peer_appends_and_is_killed"])
        .env(CHILD_PATH, &path)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let ready = path.with_extension("ready");
    while !ready.is_file() && Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("journal writer exited before signaling: {status}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(
        ready.is_file(),
        "peer append did not finish while a snapshot was staged"
    );

    let mut memory = writer.memory.0.write().unwrap();
    assert!(
        !memory
            .store
            .as_mut()
            .unwrap()
            .install_compaction(&old_snapshot)
            .unwrap()
    );
    drop(memory);
    drop(old_snapshot);
    std::thread::sleep(CHECK_INTERVAL);
    writer.memory.refresh();
    assert!(writer.maintain_memory().unwrap());
    assert!(!writer.maintain_memory().unwrap());
    assert!(fs::metadata(&path).unwrap().len() < store::MAX_JOURNAL_BYTES);
    let reopened = attach(&path);
    let data = reopened.memory.0.read().unwrap();
    let words = &data.selections.user_words;
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].text, "并发词");
    assert!((1.99..=2.0).contains(&words[0].count));
    assert_eq!(data.selections.keys["filler"].len(), 1);
}

#[test]
fn journal_defers_compaction_until_the_hard_limit_without_maintenance() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let mut writer = attach(&path);
    fill_journal(&mut writer, &path, store::MAX_FILE_BYTES - 2048);
    for _ in 0..3 {
        learn(&mut writer, "filler", &filler(), None);
        let size = fs::metadata(&path).unwrap().len();
        assert!(size <= store::MAX_FILE_BYTES);
        if size < store::MAX_JOURNAL_BYTES {
            assert_eq!(attach(&path).memory_status().entries, 1);
            return;
        }
    }
    panic!("append did not compact at the hard limit");
}

#[test]
fn detailed_tsv_reports_counts_and_the_first_bad_physical_line() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let input = scratch.0.join("input.tsv");
    let output = scratch.0.join("output.tsv");
    let engine = attach(&path);
    let header = "# fusion-ime-memory-tsv\t1\r\nkind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\r\n";
    let row = |app: &str, time| format!("app\t\t\t\t\t1\t{time}\t\"zh\"\t\"{app}\"\t\r\n");
    fs::write(&input, format!("{header}{}", row("present", 1))).unwrap();
    assert_eq!(engine.import_memory_report(&input).added, 1);

    let mut mixed = format!(
        "{header}\r\nwrong column count\r\n{}{}{}",
        row("present", 2),
        row("present", 1),
        row("new", 3)
    )
    .into_bytes();
    mixed.extend_from_slice(b"\xff\r\n");
    fs::write(&input, mixed).unwrap();
    assert!(engine.import_memory(&input).is_err());
    assert_eq!(engine.memory_status().entries, 1);
    let report = engine.import_memory_report(&input);
    assert_eq!((report.added, report.merged, report.skipped), (1, 1, 3));
    assert!(report.error.is_none());
    let issue = report.first_issue.unwrap();
    assert_eq!((issue.code, issue.line), (MemoryErrorCode::InvalidRow, 4));
    assert_eq!(issue.message, "Expected ten tab-separated columns.");
    let export = engine.export_memory_report(&output);
    assert_eq!(export.written, 2);
    assert!(export.error.is_none());
    assert_eq!(fs::read_to_string(output).unwrap().lines().count(), 4);
    assert_eq!(attach(&path).memory_status().entries, 2);

    let missing = scratch.0.join("missing.tsv");
    assert_eq!(
        engine.import_memory_report(&missing).error.unwrap().code,
        MemoryErrorCode::NotFound
    );
    assert_eq!(
        engine.export_memory_report(&path).error.unwrap().code,
        MemoryErrorCode::InvalidPath
    );
    engine.set_incognito(true);
    assert_eq!(
        engine.import_memory_report(&input).error.unwrap().code,
        MemoryErrorCode::Incognito
    );
    assert!(engine.memory_status().last_error.is_none());
    engine.set_incognito(false);

    fs::write(&input, "# fusion-ime-memory-tsv\t1\nwrong header\n").unwrap();
    let issue = engine.import_memory_report(&input).error.unwrap();
    assert_eq!(
        (issue.code, issue.line),
        (MemoryErrorCode::InvalidHeader, 2)
    );
    fs::write(
        &input,
        format!("{header}{}", row("ignored", 1).repeat(4097)),
    )
    .unwrap();
    let report = engine.import_memory_report(&input);
    let issue = report.error.unwrap();
    assert_eq!(
        (issue.code, issue.line, report.added),
        (MemoryErrorCode::LimitExceeded, 4099, 0)
    );
    assert_eq!(engine.memory_status().entries, 2);
}

fn automatic_retry_due(engine: &Engine<'_>) {
    engine.memory.0.write().unwrap().retry.as_mut().unwrap().0 = Instant::now();
}

#[test]
fn lock_failure_keeps_learning_visible_and_retries_pending_batches_in_order() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let mut engine = attach(&path);
    let learned = word("融合词", "rongheci", CandidateSource::UserDictionary);
    learn(&mut engine, "rongheci", &learned, None);
    let original = names(&engine, "rongheci");
    assert!(original.iter().any(|name| name == "融合词"));
    let mut peer = attach(&path);
    let lock = OpenOptions::new()
        .write(true)
        .open(store::suffixed(&path, ".lock"))
        .unwrap();
    lock.lock().unwrap();
    let pending = word("临时词", "linshici", CandidateSource::UserDictionary);
    let feedback = SelectionFeedback {
        keys: "linshici",
        candidate: &pending,
        allow_learning: true,
    };
    assert_eq!(
        engine
            .try_record_selection(feedback, None)
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
    let failure = engine.memory_status().last_error.unwrap();
    assert_eq!(failure.issue.code, MemoryErrorCode::LockTimeout);
    assert_eq!(failure.consecutive_failures, 1);
    assert!(failure.unix_milliseconds > 0);
    assert!(engine.memory_status().file_attached);
    assert_eq!(names(&engine, "rongheci"), original);
    assert!(
        names(&engine, "linshici")
            .iter()
            .any(|name| name == "临时词")
    );
    learn(&mut engine, "linshici", &pending, None);
    assert_eq!(
        engine
            .memory_status()
            .last_error
            .unwrap()
            .consecutive_failures,
        1
    );
    automatic_retry_due(&engine);
    engine.poll_memory_status_revision();
    assert_eq!(
        engine
            .memory_status()
            .last_error
            .unwrap()
            .consecutive_failures,
        2
    );
    drop(lock);

    learn(
        &mut peer,
        "gongxiang",
        &word("共享词", "gongxiang", CandidateSource::UserDictionary),
        None,
    );
    engine.set_incognito(true);
    assert_eq!(
        engine.retry_memory().unwrap_err().code,
        MemoryErrorCode::Incognito
    );
    automatic_retry_due(&engine);
    engine.poll_memory_status_revision();
    assert!(engine.memory_status().last_error.is_some());
    engine.set_incognito(false);
    engine.poll_memory_status_revision();
    assert!(engine.memory_status().last_error.is_none());
    let reopened = attach(&path);
    assert!(
        names(&reopened, "gongxiang")
            .iter()
            .any(|name| name == "共享词")
    );
    assert!(
        names(&reopened, "linshici")
            .iter()
            .any(|name| name == "临时词")
    );
    assert_eq!(reopened.memory_status().entries, 3);
    let data = reopened.memory.0.read().unwrap();
    let count = data
        .selections
        .user_words
        .iter()
        .find(|word| word.keys == "linshici")
        .unwrap()
        .count;
    assert!((1.99..=2.0).contains(&count), "{count}");
}

#[test]
fn failed_read_keeps_the_last_good_view_and_recovers_after_the_file_returns() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let mut engine = attach(&path);
    learn(
        &mut engine,
        "ceshici",
        &word("测试词", "ceshici", CandidateSource::UserDictionary),
        None,
    );
    let saved = fs::read(&path).unwrap();
    let original = names(&engine, "ceshici");
    assert!(original.iter().any(|name| name == "测试词"));
    fs::write(&path, b"invalid journal").unwrap();
    std::thread::sleep(CHECK_INTERVAL);
    assert_eq!(names(&engine, "ceshici"), original);
    assert_eq!(
        engine.memory_status().last_error.unwrap().issue.code,
        MemoryErrorCode::InvalidJournal
    );

    let mut new_engine = Engine::new(Settings::default());
    assert!(new_engine.set_memory_file(Some(&path)).is_err());
    assert!(!new_engine.memory_status().file_attached);
    learn(
        &mut new_engine,
        "gangxue",
        &word("刚学会", "gangxue", CandidateSource::UserDictionary),
        None,
    );
    fs::write(&path, saved).unwrap();
    automatic_retry_due(&engine);
    automatic_retry_due(&new_engine);
    engine.poll_memory_status_revision();
    new_engine.poll_memory_status_revision();
    assert!(engine.memory_status().last_error.is_none());
    assert!(new_engine.memory_status().file_attached);
    assert!(new_engine.memory_status().last_error.is_none());
    assert!(
        names(&attach(&path), "gangxue")
            .iter()
            .any(|name| name == "刚学会")
    );
    assert_eq!(names(&new_engine, "ceshici"), original);
}

#[test]
fn reload_keeps_order_origins_app_habits_and_export_round_trips() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let exported = scratch.0.join("backup.tsv");
    let mut first = attach(&path);
    let mut selected = word("事", "shi", CandidateSource::Dictionary);
    selected.alternate_origins.push(crate::CandidateOrigin {
        language: Language::Japanese,
        reading: "こと".into(),
        source: CandidateSource::Dictionary,
        annotation: None,
    });
    learn(&mut first, "shi", &selected, Some("app\twith newline\n"));
    learn(
        &mut first,
        "xiaohe",
        &word("小和", "xiaohe", CandidateSource::UserDictionary),
        None,
    );
    let reopened = attach(&path);
    assert_eq!(names(&first, "shi"), names(&reopened, "shi"));
    assert_eq!(names(&first, "xiaohe"), names(&reopened, "xiaohe"));
    let rank = |engine: &Engine<'_>| {
        engine.ranked_candidates(
            Query {
                keys: "shi",
                context_before_cursor: "",
                limit: 9,
            },
            RankingOptions {
                app_id: Some("app\twith newline\n"),
                ..RankingOptions::default()
            },
        )
    };
    assert_eq!(rank(&first).candidates, rank(&reopened).candidates);
    assert_eq!(
        serde_json::to_vec(&rank(&first).explanation).unwrap(),
        serde_json::to_vec(&rank(&reopened).explanation).unwrap(),
    );
    reopened.export_memory(&exported).unwrap();
    let restored = attach(&scratch.0.join("restored"));
    restored.import_memory(&exported).unwrap();
    restored.import_memory(&exported).unwrap();
    let round_trip = scratch.0.join("round-trip.tsv");
    restored.export_memory(&round_trip).unwrap();
    assert_eq!(fs::read(&exported).unwrap(), fs::read(&round_trip).unwrap());
    assert!(reopened.export_memory(&path).is_err());

    let mut restored = restored;
    learn(
        &mut restored,
        "wo",
        &word("我", "wo", CandidateSource::Dictionary),
        None,
    );
    restored.import_memory(&exported).unwrap();
    assert_eq!(names(&restored, "wo")[0], "我");
    assert!(names(&restored, "xiaohe").contains(&"小和".to_owned()));
    fs::write(&exported, "bad header\n").unwrap();
    assert!(restored.import_memory(&exported).is_err());
    assert_eq!(names(&restored, "wo")[0], "我");
}

#[test]
fn wall_clock_decay_survives_reload_and_preserves_recent_word_placement() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let engine = attach(&path);
    let now = unix_seconds();
    engine
        .memory
        .0
        .write()
        .unwrap()
        .edit(|selections| {
            for (text, count, age) in [
                ("小河", 4.0, 1800.0),
                ("小和", 1.0, 0.0),
                ("老词", 1.0, 7200.0),
            ] {
                selections.user_words.push(UserWord {
                    scheme: "quanpin".into(),
                    keys: "xiaohe".into(),
                    text: text.into(),
                    reading: "xiao he".into(),
                    count,
                    last_used: now - age,
                    pending: false,
                    history: None,
                });
            }
            assert_eq!(selections.user_words[0].weight(now), 2.0);
            Ok(true)
        })
        .unwrap();
    let reopened = attach(&path);
    let query = Query {
        keys: "xiaohe",
        context_before_cursor: "",
        limit: 9,
    };
    let candidates = reopened.candidates(query);
    for expected in ["小河", "小和"] {
        assert!(
            candidates
                .iter()
                .take(3)
                .any(|candidate| candidate.text == expected)
        );
    }
    assert!(!candidates.iter().any(|candidate| candidate.text == "老词"));
    let word = candidates
        .iter()
        .find(|candidate| candidate.text == "小河")
        .unwrap();
    assert!((word.score - 2.0).abs() < 0.01);
}

#[test]
fn independent_writers_merge_and_a_truncated_tail_is_repaired() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let observer = attach(&path);
    let barrier = Arc::new(Barrier::new(2));
    std::thread::scope(|scope| {
        for (keys, text) in [("xiaohe", "小和"), ("xiaohao", "小号")] {
            let path = &path;
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                let mut engine = attach(path);
                barrier.wait();
                learn(
                    &mut engine,
                    keys,
                    &word(text, keys, CandidateSource::UserDictionary),
                    None,
                );
                learn(
                    &mut engine,
                    "hello",
                    &word("合喽", "hello", CandidateSource::UserDictionary),
                    None,
                );
                learn(
                    &mut engine,
                    "shi",
                    &word(text, "shi", CandidateSource::Dictionary),
                    None,
                );
            });
        }
    });
    for (keys, text) in [("xiaohe", "小和"), ("xiaohao", "小号")] {
        assert!(names(&observer, keys).contains(&text.to_owned()));
    }
    let mut last = attach(&path);
    assert_eq!(
        last.memory.0.read().unwrap().selections.keys["shi"].len(),
        2
    );
    let healthy_size = fs::metadata(&path).unwrap().len();
    learn(
        &mut last,
        "shi",
        &word("事", "shi", CandidateSource::Dictionary),
        None,
    );
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(healthy_size + 25).unwrap();
    drop(file);
    let mut recovered = attach(&path);
    assert!(names(&recovered, "xiaohe").contains(&"小和".to_owned()));
    assert!(names(&recovered, "xiaohao").contains(&"小号".to_owned()));
    let shared = recovered
        .memory
        .0
        .read()
        .unwrap()
        .selections
        .user_words
        .iter()
        .find(|word| word.keys == "hello")
        .unwrap()
        .count;
    assert!(shared > 1.99);
    learn(
        &mut recovered,
        "shi",
        &word("时", "shi", CandidateSource::Dictionary),
        None,
    );
    assert_eq!(names(&attach(&path), "shi")[0], "时");
}

#[test]
fn compaction_keeps_other_writers_current_and_replaces_the_journal() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let engine = attach(&path);
    let observer = attach(&path);
    let mut bytes = Vec::new();
    for _ in 0..3 {
        let mut batch = Learning::new();
        for index in 0..120 {
            batch.word(
                &InputMode::FullPinyin,
                &format!("sample{index}"),
                "测".repeat(400),
                "duyin".repeat(80),
            );
        }
        engine.memory.learn(batch).unwrap();
        bytes.push(fs::metadata(&path).unwrap().len());
        assert!(
            names(&observer, "sample99")
                .iter()
                .any(|word| word.starts_with('测'))
        );
    }
    assert!(
        bytes[2] > bytes[1] && bytes[1] > store::MAX_JOURNAL_BYTES,
        "{bytes:?}"
    );
    let revision = observer.memory.content_revision();
    assert!(engine.maintain_memory().unwrap());
    assert!(fs::metadata(&path).unwrap().len() < bytes[1]);
    assert!(
        names(&observer, "sample99")
            .iter()
            .any(|word| word.starts_with('测'))
    );
    assert_ne!(observer.memory.content_revision(), revision);
    let fresh = attach(&path);
    let memory = fresh.memory.0.read().unwrap();
    assert_eq!(memory.selections.user_words.len(), 120);
    assert!(
        memory
            .selections
            .user_words
            .iter()
            .all(|word| word.count > 2.99)
    );
}

#[test]
fn incognito_allows_reading_and_forbids_writes_clear_and_forgetting_propagate() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let mut writer = attach(&path);
    let observer = attach(&path);
    writer.set_incognito(true);
    let learned = word("自造词", "abc", CandidateSource::UserDictionary);
    learn(&mut writer, "abc", &learned, None);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
    writer.set_incognito(false);
    learn(&mut writer, "abc", &learned, None);
    assert!(names(&observer, "abc").contains(&"自造词".to_owned()));
    let before = fs::read(&path).unwrap();
    writer.set_incognito(true);
    learn(
        &mut writer,
        "shi",
        &word("事", "shi", CandidateSource::Dictionary),
        Some("test"),
    );
    assert!(writer.clear_memory().is_err());
    assert!(writer.delete_learning("abc", &learned).is_err());
    assert!(writer.export_memory(&scratch.0.join("export")).is_err());
    assert!(writer.import_memory(&scratch.0.join("import")).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(names(&writer, "abc").contains(&"自造词".to_owned()));
    writer.set_incognito(false);
    assert!(writer.delete_learning("abc", &learned).unwrap());
    assert!(!names(&observer, "abc").contains(&"自造词".to_owned()));
    assert!(!fs::read_to_string(&path).unwrap().contains("自造词"));
    learn(
        &mut writer,
        "shi",
        &word("事", "shi", CandidateSource::Dictionary),
        Some("test"),
    );
    writer.clear_memory().unwrap();
    assert_eq!(
        names(&observer, "shi"),
        names(&Engine::new(Settings::default()), "shi")
    );
    writer.set_memory_file(None).unwrap();
    learn(&mut writer, "abc", &learned, None);
    assert!(names(&writer, "abc").contains(&"自造词".to_owned()));
    assert!(!names(&observer, "abc").contains(&"自造词".to_owned()));
}

#[test]
fn journal_timestamp_change_with_identical_contents_does_not_change_revision() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory.log");
    let mut engine = attach(&path);
    let learned = word("自造词", "abc", CandidateSource::UserDictionary);
    learn(&mut engine, "abc", &learned, None);
    let revision = engine.memory.content_revision();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(modified + Duration::from_secs(2)))
        .unwrap();
    drop(file);
    assert_ne!(fs::metadata(&path).unwrap().modified().unwrap(), modified);

    std::thread::sleep(CHECK_INTERVAL);
    assert!(names(&engine, "abc").contains(&"自造词".to_owned()));
    assert_eq!(engine.memory.content_revision(), revision);
    assert_eq!(engine.memory.refresh_io(), (1, 1));
    std::thread::sleep(CHECK_INTERVAL);
    assert!(names(&engine, "abc").contains(&"自造词".to_owned()));
    assert_eq!(engine.memory.refresh_io(), (2, 1));
}

fn fill(selections: &mut Selections, bytes: usize) {
    let now = unix_seconds();
    let mut learning = Learning::new();
    for index in 0..=KEY_CAPACITY {
        let keys = format!("key{index}");
        let text = format!("{index}{}", "测".repeat(bytes / 3));
        let candidate = word(&text, &keys, CandidateSource::Dictionary);
        learning.selection(
            &InputMode::FullPinyin,
            SelectionFeedback {
                keys: &keys,
                candidate: &candidate,
                allow_learning: true,
            },
            (index <= APP_CAPACITY)
                .then(|| format!("app{index}"))
                .as_deref(),
        );
        if index <= USER_WORD_CAPACITY {
            learning.word(
                &InputMode::FullPinyin,
                &keys,
                text,
                "reading".repeat(bytes / 7),
            );
        }
    }
    for (index, mut row) in learning.rows.into_iter().enumerate() {
        if index < 3 {
            match &mut row {
                Row::Selection(_, entry) => entry.modified = now - 7200.0,
                Row::App(_, entry) => entry.modified = now - 7200.0,
                Row::Word(word) => word.last_used = now - 7200.0,
            }
        }
        assert!(row.valid());
        selections.insert(row, false, true, now);
    }
    assert_eq!(selections.keys.len(), KEY_CAPACITY);
    assert_eq!(selections.apps.len(), APP_CAPACITY);
    assert_eq!(selections.user_words.len(), USER_WORD_CAPACITY);
    assert!(!selections.keys.contains_key("key0"));
    assert!(!selections.apps.contains_key("app0"));
    assert!(!selections.user_words.iter().any(|word| word.keys == "key0"));
}

#[test]
fn full_memory_evicts_the_weakest_and_keeps_size_bounded() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let engine = attach(&path);
    engine
        .memory
        .0
        .write()
        .unwrap()
        .edit(|selections| {
            fill(selections, 900);
            Ok(true)
        })
        .unwrap();
    let opened = attach(&path);
    let view = opened.memory.0.read().unwrap();
    assert_eq!(view.selections.keys.len(), KEY_CAPACITY);
    assert_eq!(view.selections.apps.len(), APP_CAPACITY);
    assert_eq!(view.selections.user_words.len(), USER_WORD_CAPACITY);
}

#[test]
fn pending_words_round_trip_and_promote_after_a_decayed_first_observation() {
    let scratch = Scratch::new();
    let source = attach(&scratch.0.join("source"));
    let left = CommittedWord::new("ronghe", "融合".into(), "rong he".into()).unwrap();
    let right = CommittedWord::new("shurufa", "输入法".into(), "shu ru fa".into()).unwrap();
    let learning = || {
        let mut learning = Learning::new();
        learning.consecutive_word(&InputMode::FullPinyin, &[&left, &right], None);
        learning
    };
    let keys = "rongheshurufa";
    let text = "融合输入法";
    source.memory.learn(learning()).unwrap();
    let exported = scratch.0.join("backup.tsv");
    source.export_memory(&exported).unwrap();
    assert!(
        fs::read_to_string(&exported)
            .unwrap()
            .contains("pending_word\t")
    );
    let path = scratch.0.join("restored");
    let restored = attach(&path);
    restored.import_memory(&exported).unwrap();
    restored.import_memory(&exported).unwrap();
    assert!(!names(&restored, keys).contains(&text.into()));
    restored
        .memory
        .0
        .write()
        .unwrap()
        .edit(|selections| {
            assert_eq!(selections.user_words.len(), 1);
            selections.user_words[0].last_used -= 1800.0;
            Ok(true)
        })
        .unwrap();
    let reopened = attach(&path);
    reopened.memory.learn(learning()).unwrap();
    let words = reopened.memory.user_words(&Settings::default(), keys);
    assert_eq!(words[0].text, text);
    assert!((words[0].score - 1.5).abs() < 0.01);
    reopened.import_memory(&exported).unwrap();
    assert!(names(&attach(&path), keys).contains(&text.into()));
}

#[test]
fn pending_words_share_the_user_word_capacity_and_decay_based_eviction() {
    for (bounded, capacity) in [(false, TRANSIENT_WORD_CAPACITY), (true, USER_WORD_CAPACITY)] {
        let mut selections = Selections::default();
        let now = unix_seconds();
        let mut learning = Learning::new();
        learning.word(
            &InputMode::FullPinyin,
            "active",
            "用户词".into(),
            String::new(),
        );
        for i in 0..capacity {
            let left =
                CommittedWord::new(&format!("ronghe{i}"), "融合".into(), "rong he".into()).unwrap();
            let right = CommittedWord::new("wo", "我".into(), "wo".into()).unwrap();
            learning.consecutive_word(&InputMode::FullPinyin, &[&left, &right], None);
        }
        for mut row in learning.rows {
            if let Row::Word(word) = &mut row
                && word.keys == "ronghe0wo"
            {
                word.last_used = now - 1800.0;
            }
            selections.insert(row, false, bounded, now);
        }
        assert_eq!(selections.user_words.len(), capacity);
        assert!(selections.user_words.iter().any(|word| !word.pending));
        assert!(
            !selections
                .user_words
                .iter()
                .any(|word| word.keys == "ronghe0wo")
        );
    }
}

#[test]
#[ignore = "release benchmark for a populated memory file"]
fn memory_file_latency() {
    let scratch = Scratch::new();
    let path = scratch.0.join("memory");
    let engine = attach(&path);
    engine
        .memory
        .0
        .write()
        .unwrap()
        .edit(|selections| {
            fill(selections, 900);
            Ok(true)
        })
        .unwrap();
    let mut loads = Vec::new();
    for _ in 0..31 {
        let start = Instant::now();
        let opened = attach(&path);
        loads.push(start.elapsed());
        std::hint::black_box(opened);
    }
    loads.sort_unstable();
    let mut checks = Vec::new();
    for _ in 0..10000 {
        let start = Instant::now();
        engine.memory.refresh();
        checks.push(start.elapsed());
    }
    checks.sort_unstable();
    let mut writer = attach(&path);
    let selected = word("测样例", "sample", CandidateSource::Dictionary);
    let mut updated = Vec::new();
    for _ in 0..31 {
        learn(&mut writer, "sample", &selected, None);
        let start = Instant::now();
        engine.memory.refresh();
        updated.push(start.elapsed());
    }
    updated.sort_unstable();
    println!(
        "rows={} bytes={} load_p50={:?} load_p95={:?} refresh_p50={:?} refresh_p95={:?} changed_p50={:?} changed_p95={:?}",
        KEY_CAPACITY + APP_CAPACITY + USER_WORD_CAPACITY,
        fs::metadata(path).unwrap().len(),
        loads[15],
        loads[29],
        checks[5000],
        checks[9500],
        updated[15],
        updated[29],
    );
}
