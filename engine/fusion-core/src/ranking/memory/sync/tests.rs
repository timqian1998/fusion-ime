use std::{
    fs::FileTimes,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;
use crate::{
    Candidate, CandidateSource, Engine, InputMode, Language, Query, SelectionFeedback, Settings,
    ranking::memory::{Entry, LEARNING_TIME, Learning, sync_model::Id, weight},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "fusion-sync-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn directory(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn attach(journal: &Path) -> Engine<'static> {
    let engine = Engine::new(Settings::default());
    engine.set_memory_file(Some(journal)).unwrap();
    engine
}

fn good(status: SyncStatus) {
    assert_eq!(status.last_error, SyncErrorCode::None, "{status:?}");
    assert!(status.enabled && status.last_success_unix_ms > 0);
}

fn choose(key: &str, text: &str, source: CandidateSource) -> Candidate {
    crate::candidates::candidate(text, Language::Chinese, key, source, 0.0, key.len())
}

fn learn(engine: &mut Engine<'_>, key: &str, candidate: &Candidate, app: Option<&str>) {
    engine
        .try_record_selection(
            SelectionFeedback {
                keys: key,
                candidate,
                allow_learning: true,
            },
            app,
        )
        .unwrap();
}

fn set_time(at: f64) {
    LEARNING_TIME.set(Some(at));
}

fn devices(root: &Path) -> PathBuf {
    root.join("fusion-ime-sync/devices")
}

fn file_name(journal: &Path) -> String {
    let path = store::suffixed(journal, ".sync-id");
    format!("{}{EXTENSION}", Identity::read(&path).unwrap().unwrap().id)
}

fn count(engine: &Engine<'_>, key: &str) -> Option<f32> {
    engine
        .ranking_memory()
        .learning_entries()
        .into_iter()
        .find(|entry| entry.keys == key)
        .map(|entry| entry.count)
}

#[test]
fn folder_sync_is_opt_in_throttled_and_incognito_reads_only() {
    let scratch = Scratch::new();
    let folder = scratch.directory("cloud");
    let journal_a = scratch.0.join("a");
    let journal_b = scratch.0.join("b");
    let mut a = attach(&journal_a);
    let mut b = attach(&journal_b);
    let word = choose("xiaohe", "小河", CandidateSource::UserDictionary);
    let now = unix_seconds();
    set_time(now);
    learn(&mut a, "xiaohe", &word, None);
    assert_eq!(a.sync_now(), SyncStatus::default());
    assert!(!devices(&folder).exists());
    assert!(!store::suffixed(&journal_a, ".sync-id").exists());
    good(a.set_sync_folder(Some(&folder)));
    let path_a = devices(&folder).join(file_name(&journal_a));
    let before = fs::read(&path_a).unwrap();
    set_time(now + 1.0);
    learn(&mut a, "xiaohe", &word, None);
    a.maintain_memory().unwrap();
    assert_eq!(fs::read(&path_a).unwrap(), before);
    a.memory
        .sync_link(true)
        .unwrap()
        .lock()
        .unwrap()
        .last_attempt = Some(Instant::now() - INTERVAL);
    a.maintain_memory().unwrap();
    assert_ne!(fs::read(&path_a).unwrap(), before);

    b.set_incognito(true);
    let status = b.set_sync_folder(Some(&folder));
    good(status);
    assert_eq!(status.devices, 1);
    assert!(!store::suffixed(&journal_b, ".sync-id").exists());
    learn(&mut b, "xiaohe", &word, None);
    assert!(!journal_b.exists());
    assert!(count(&b, "xiaohe").unwrap() > 1.9);
    assert!(b.delete_sync_file().is_err());
    b.set_incognito(false);
    good(b.sync_now());
    let path_b = devices(&folder).join(file_name(&journal_b));
    let before = fs::read(&path_b).unwrap();
    b.set_incognito(true);
    good(b.sync_now());
    assert_eq!(fs::read(&path_b).unwrap(), before);
    b.set_incognito(false);
    a.set_sync_folder(None);
    assert!(path_a.exists());
    b.delete_sync_file().unwrap();
    assert!(!path_b.exists());
    assert!(b.sync_now().publishing_paused);
    assert!(!path_b.exists());
    good(b.set_sync_folder(Some(&folder)));
    assert!(path_b.exists());
    LEARNING_TIME.set(None);
}

#[test]
fn canonical_snapshots_keep_the_newest_valid_version_and_report_placeholders() {
    let scratch = Scratch::new();
    let a_root = scratch.directory("cloud-a");
    let b_root = scratch.directory("cloud-b");
    let journal = scratch.0.join("a");
    let mut a = attach(&journal);
    let b = attach(&scratch.0.join("b"));
    let word = choose("xiaohe", "小河", CandidateSource::UserDictionary);
    let now = unix_seconds();
    set_time(now);
    good(a.set_sync_folder(Some(&a_root)));
    good(b.set_sync_folder(Some(&b_root)));
    let name = file_name(&journal);
    let path = devices(&a_root).join(&name);
    let destination = devices(&b_root).join(&name);
    learn(&mut a, "xiaohe", &word, None);
    good(a.sync_now());
    let older = fs::read(&path).unwrap();
    set_time(now + 1.0);
    learn(&mut a, "xiaohe", &word, None);
    good(a.sync_now());
    let newer = fs::read(&path).unwrap();
    fs::write(&destination, &newer).unwrap();
    good(b.sync_now());
    let merged = count(&b, "xiaohe");
    assert!(merged.unwrap() > 1.9);
    fs::write(&destination, older).unwrap();
    good(b.sync_now());
    assert_eq!(count(&b, "xiaohe"), merged);
    fs::write(&destination, &newer[..newer.len() / 2]).unwrap();
    assert_eq!(b.sync_now().last_error, SyncErrorCode::InvalidSnapshot);
    assert_eq!(count(&b, "xiaohe"), merged);
    fs::remove_file(&destination).unwrap();
    fs::write(devices(&b_root).join(format!(".{name}.icloud")), []).unwrap();
    for name in [
        name.replace(".sync", " (1).sync"),
        name.replace(".sync", "-desktop.sync"),
    ] {
        fs::write(devices(&b_root).join(name), &newer).unwrap();
    }
    assert_eq!(b.sync_now().last_error, SyncErrorCode::Placeholder);
    assert_eq!(count(&b, "xiaohe"), merged);
    fs::write(&destination, newer).unwrap();
    good(b.sync_now());
    assert_eq!(count(&b, "xiaohe"), merged);
    LEARNING_TIME.set(None);
}

#[test]
fn folder_sync_refreshes_local_peers_with_one_device_identity() {
    let scratch = Scratch::new();
    let journal = scratch.0.join("local/a");
    let cloud = scratch.directory("cloud");
    let mut first = attach(&journal);
    let mut second = attach(&journal);
    good(first.set_sync_folder(Some(&cloud)));
    good(second.set_sync_folder(Some(&cloud)));
    let candidate = choose("xiaohe", "小河", CandidateSource::UserDictionary);
    let now = unix_seconds();
    set_time(now);
    learn(&mut first, "xiaohe", &candidate, None);
    set_time(now + 1.0);
    learn(&mut second, "xiaohe", &candidate, None);
    let access = first
        .memory
        .0
        .read()
        .unwrap()
        .store
        .as_ref()
        .unwrap()
        .sync_access();
    let lease = access.try_lock().unwrap();
    assert_eq!(second.sync_now().last_error, SyncErrorCode::Busy);
    drop(lease);
    good(first.sync_now());
    assert_eq!(fs::read_dir(devices(&cloud)).unwrap().count(), 1);
    assert!(count(&first, "xiaohe").unwrap() > 1.9);
    let reloaded = attach(&journal);
    good(reloaded.set_sync_folder(Some(&cloud)));
    assert_eq!(count(&first, "xiaohe"), count(&reloaded, "xiaohe"));
    reloaded.delete_sync_file().unwrap();
    assert!(second.sync_now().publishing_paused);
    assert_eq!(fs::read_dir(devices(&cloud)).unwrap().count(), 0);
    LEARNING_TIME.set(None);
}

#[test]
fn delete_filters_an_offline_devices_history_and_clear_also_filters_apps() {
    let scratch = Scratch::new();
    let folder = scratch.directory("cloud");
    let journal_a = scratch.0.join("a");
    let journal_b = scratch.0.join("b");
    let mut a = attach(&journal_a);
    let mut b = attach(&journal_b);
    let word = choose("xiaohe", "小河", CandidateSource::UserDictionary);
    let choice = choose("nihao", "你好", CandidateSource::Dictionary);
    let now = unix_seconds();
    good(a.set_sync_folder(Some(&folder)));
    good(b.set_sync_folder(Some(&folder)));
    set_time(now);
    for engine in [&mut a, &mut b] {
        learn(engine, "xiaohe", &word, None);
        learn(engine, "nihao", &choice, Some("test.app"));
    }
    good(a.sync_now());
    good(b.sync_now());
    good(a.sync_now());
    assert_eq!(count(&a, "xiaohe"), Some(2.0));
    assert_eq!(count(&a, "nihao"), Some(2.0));
    set_time(now + 1.0);
    assert!(a.delete_learning("xiaohe", &word).unwrap());
    assert!(count(&a, "xiaohe").is_none());
    set_time(now + 2.0);
    learn(&mut b, "xiaohe", &word, None);
    assert!(count(&b, "xiaohe").unwrap() > 2.9);
    good(a.sync_now());
    good(b.sync_now());
    good(a.sync_now());
    assert_eq!(count(&a, "xiaohe"), Some(1.0));
    assert_eq!(count(&b, "xiaohe"), Some(1.0));
    assert!(
        a.candidates(Query {
            keys: "xiaohe",
            context_before_cursor: "",
            limit: 9
        })
        .iter()
        .any(|candidate| candidate.text == "小河")
    );
    set_time(now + 3.0);
    b.clear_memory().unwrap();
    good(b.sync_now());
    good(a.sync_now());
    assert_eq!(a.memory_status().entries, 0);
    assert_eq!(b.memory_status().entries, 0);
    drop(a);
    let a = attach(&journal_a);
    assert_eq!(a.memory_status().entries, 0);
    LEARNING_TIME.set(None);
}

#[test]
fn folder_io_runs_at_maintenance_even_if_a_query_happens_when_sync_is_due() {
    let scratch = Scratch::new();
    let folder = scratch.directory("cloud");
    let engine = attach(&scratch.0.join("local"));
    good(engine.set_sync_folder(Some(&folder)));
    let moved = scratch.0.join("offline");
    fs::rename(&folder, moved).unwrap();
    engine
        .memory
        .sync_link(true)
        .unwrap()
        .lock()
        .unwrap()
        .last_attempt = Some(Instant::now() - INTERVAL);
    let before = engine.sync_status();
    engine.candidates(Query {
        keys: "nihao",
        context_before_cursor: "",
        limit: 9,
    });
    assert_eq!(engine.sync_status(), before);
    engine.maintain_memory().unwrap();
    assert_eq!(engine.sync_status().last_error, SyncErrorCode::Unavailable);
}

#[test]
fn reads_at_most_fifty_recent_snapshots_and_leaves_missing_root_uncreated() {
    let scratch = Scratch::new();
    let journal = scratch.0.join("a");
    let engine = attach(&journal);
    let root = scratch.0.join("cloud");
    assert_eq!(
        engine.set_sync_folder(Some(&root)).last_error,
        SyncErrorCode::Unavailable
    );
    assert!(!root.exists());
    fs::create_dir(&root).unwrap();
    good(engine.sync_now());
    let directory = devices(&root);
    let now = SystemTime::now();
    for device in 1..=52 {
        let id = format!("{device:032x}");
        let path = directory.join(format!("{id}{EXTENSION}"));
        let snapshot = DeviceData {
            id,
            version: 1,
            deletions: Default::default(),
            rows: Vec::new(),
        };
        fs::write(
            &path,
            if device <= 2 {
                Vec::new()
            } else {
                encode(&snapshot).unwrap()
            },
        )
        .unwrap();
        let age = if device == 1 {
            MAX_AGE as u64 + 10
        } else {
            53 - device
        };
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(now - Duration::from_secs(age)))
            .unwrap();
    }
    let status = engine.sync_now();
    good(status);
    assert_eq!(status.devices, 50);
    fs::remove_file(directory.join(format!("{:032x}{EXTENSION}", 52))).unwrap();
    assert_eq!(engine.sync_now().last_error, SyncErrorCode::InvalidSnapshot);
    fs::remove_file(directory.join(format!("{:032x}{EXTENSION}", 2))).unwrap();
    let status = engine.sync_now();
    good(status);
    assert_eq!(status.devices, 49);
}

struct Random(u64);
impl Random {
    fn index(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn three_devices_converge_after_3000_seeded_operations_and_unordered_delivery() {
    const STEPS: usize = 3000;
    const WORDS: usize = 12;
    let scratch = Scratch::new();
    let roots = ["cloud-a", "cloud-b", "cloud-c"].map(|name| scratch.directory(name));
    let journals = ["a", "b", "c"].map(|name| scratch.0.join(name));
    let mut engines = journals.each_ref().map(|journal| attach(journal));
    let now = unix_seconds();
    for (engine, root) in engines.iter().zip(&roots) {
        good(engine.set_sync_folder(Some(root)));
    }
    let filenames = journals.each_ref().map(|journal| file_name(journal));
    let mut versions: [Vec<Vec<u8>>; 3] = std::array::from_fn(|_| Vec::new());
    let mut observations: [[Vec<f64>; WORDS]; 3] = Default::default();
    let mut clears: f64 = 0.0;
    let mut deletes: [f64; WORDS] = [0.0; WORDS];
    let keys: [String; WORDS] = std::array::from_fn(|index| format!("ci{index}"));
    let choices = keys
        .each_ref()
        .map(|key| choose(key, "测试", CandidateSource::UserDictionary));
    let mut random = Random(0xe5f5_42bf_10c8_6aa3);
    for step in 0..STEPS {
        let at = now + step as f64;
        set_time(at);
        let source = random.index(3);
        let key = random.index(WORDS);
        let engine = &mut engines[source];
        match random.index(32) {
            0 => {
                engine.clear_memory().unwrap();
                clears = at;
            }
            1..=3 => {
                engine.delete_learning(&keys[key], &choices[key]).unwrap();
                deletes[key] = at;
            }
            4..=7 => {
                engine.sync_now();
                versions[source]
                    .push(fs::read(devices(&roots[source]).join(&filenames[source])).unwrap());
            }
            8..=13 => {
                let destination = (source + 1 + random.index(2)) % 3;
                let history = &versions[source];
                if !history.is_empty() {
                    let selected = &history[random.index(history.len())];
                    let directory = devices(&roots[destination]);
                    let filename = &filenames[source];
                    let (name, bytes) = match random.index(4) {
                        0 => (filename.replace(".sync", " (1).sync"), selected.as_slice()),
                        1 => (filename.clone(), &selected[..selected.len() / 2]),
                        _ => (filename.clone(), selected.as_slice()),
                    };
                    fs::write(directory.join(name), bytes).unwrap();
                }
            }
            _ => {
                learn(engine, &keys[key], &choices[key], None);
                observations[source][key].push(at);
            }
        }
    }
    // Deliver each writer's final full snapshot, then allow deletion pruning
    // and the resulting new revisions to reach all replicas.
    for _ in 0..3 {
        for engine in &engines {
            engine.sync_now();
        }
        for source in 0..3 {
            let bytes = fs::read(devices(&roots[source]).join(&filenames[source])).unwrap();
            for (destination, root) in roots.iter().enumerate() {
                if source != destination {
                    fs::write(devices(root).join(&filenames[source]), &bytes).unwrap();
                }
            }
        }
    }
    for engine in &engines {
        let status = engine.sync_now();
        good(status);
        assert_eq!(status.devices, 2);
    }
    for (i, key) in keys.iter().enumerate() {
        let cutoff = clears.max(deletes[i]);
        let groups: Vec<_> = observations
            .iter()
            .filter_map(|local| {
                let mut suffix = local[i].iter().copied().filter(|&at| at > cutoff);
                let first = suffix.next()?;
                Some(suffix.fold((1.0, first), |(count, previous), at| {
                    (super::super::increment(count, previous, at), at)
                }))
            })
            .collect();
        let expected = groups
            .iter()
            .map(|(_, last)| *last)
            .reduce(f64::max)
            .map(|latest| {
                groups
                    .iter()
                    .map(|&(count, at)| weight(count, at, latest))
                    .sum::<f32>()
            });
        let first = count(&engines[0], key);
        assert_eq!(first, count(&engines[1], key));
        assert_eq!(first, count(&engines[2], key));
        assert!(
            match (first, expected) {
                (Some(a), Some(b)) => (a - b).abs() < 0.0001,
                (None, None) => true,
                _ => false,
            },
            "{key}: {first:?} vs {expected:?}"
        );
    }
    LEARNING_TIME.set(None);
}

#[test]
#[ignore = "release benchmark for full sync snapshots"]
fn full_sync_snapshot_benchmark() {
    let now = unix_seconds();
    let mut local = Selections {
        deletions: Some(Box::default()),
        ..Default::default()
    };
    for (series, limit) in [(0, 1024), (1, 128), (2, 512)] {
        for index in 0..limit {
            let key = format!("key{index:04}");
            let mut learning = Learning::new();
            let row = match series {
                0 => {
                    let mut candidate = choose(&key, "测试", CandidateSource::Dictionary);
                    candidate.reading = "a".repeat(1750);
                    learning.selection(
                        &InputMode::FullPinyin,
                        SelectionFeedback {
                            keys: &key,
                            candidate: &candidate,
                            allow_learning: true,
                        },
                        None,
                    );
                    learning.rows.pop().unwrap()
                }
                1 => Row::App(
                    key,
                    Entry {
                        value: Language::Chinese,
                        count: 1.0,
                        modified: now,
                        history: None,
                    },
                ),
                _ => {
                    learning.word(
                        &InputMode::FullPinyin,
                        &key,
                        "测试".into(),
                        "c".repeat(1750),
                    );
                    learning.rows.pop().unwrap()
                }
            };
            assert!(row.valid());
            for event in 0..20 {
                local.insert(row.clone(), true, true, now + event as f64);
            }
        }
    }
    let snapshot = DeviceData {
        id: "aa".repeat(16),
        version: 1,
        deletions: Default::default(),
        rows: local.rows().collect(),
    };
    let bytes = encode(&snapshot).unwrap();
    let started = Instant::now();
    let mut peers = Vec::new();
    for _ in 0..2 {
        peers.push(Arc::new(decode(&bytes, &snapshot.id).unwrap()));
    }
    let parsed = started.elapsed();
    let merge_started = Instant::now();
    let mut overlay = Overlay::new(peers, None, now + 20.0);
    overlay.rebuild(&local);
    let merged = merge_started.elapsed();
    assert_eq!(overlay.effective.key_count, 1024);
    assert_eq!(overlay.effective.apps.len(), 128);
    assert_eq!(overlay.effective.user_words.len(), 512);
    assert!(overlay.effective.row(&Id::App("key0000".into())).is_some());
    println!(
        "full snapshot: {} bytes; decode/validate two files: {:.2?}; merge three devices: {:.2?}",
        bytes.len(),
        parsed,
        merged
    );
}
