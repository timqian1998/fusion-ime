use std::cell::{Cell, RefCell};
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use fusion_core::auxiliary::{self, Scheme, TableFile, XIAOHE_FILENAME};
use fusion_core::dictionary::{Dictionary, DictionarySet, Kind};
use fusion_core::prediction::PredictionMemory;
use fusion_core::ranking::RankingMemory;
use fusion_core::{Engine, LanguageOptions};
use memmap2::{Mmap, MmapOptions};

use super::{in_app_container, install_root, local_home, log_error, module_path, roaming_home};
use crate::settings::{
    CandidateSize, Config, Edit, KeySettings, PunctuationSetting, SettingsStore,
};

// FILE_SHARE_READ | FILE_SHARE_DELETE. Deny writes while allowing atomic dictionary replacement.
const DICTIONARY_SHARE_MODE: u32 = 0x1 | 0x4;

pub(super) struct MappedPack {
    views: DictionarySet<'static>,
    mappings: Vec<Arc<MappedFile>>,
}

struct MappedFile {
    view: Dictionary<'static>,
    _file: File,
    _map: Mmap,
}

impl MappedPack {
    fn load(
        path: &Path,
        languages: LanguageOptions,
        previous: Option<&Self>,
    ) -> Result<Self, &'static str> {
        let mut mappings = Vec::new();
        for kind in Kind::ALL
            .into_iter()
            .filter(|kind| kind.enabled_for(languages))
        {
            if let Some(mapped) = previous
                .and_then(|pack| pack.mappings.iter().find(|entry| entry.view.kind() == kind))
            {
                mappings.push(Arc::clone(mapped));
                continue;
            }
            let file = match OpenOptions::new()
                .read(true)
                .share_mode(DICTIONARY_SHARE_MODE)
                .open(path.join(kind.file_name()))
            {
                Ok(file) => file,
                Err(err) if kind.is_optional() && err.kind() == ErrorKind::NotFound => continue,
                Err(_) => return Err("dictionary-open"),
            };
            // The open handle excludes writers. Generated dictionary updates rename a new file into place.
            let map = unsafe { MmapOptions::new().map(&file) }.map_err(|_| "dictionary-map")?;
            // The mapping address survives moving its handle into the pack. The only accessor
            // reborrows the validated views for the lifetime of the pack, which owns the mappings.
            let bytes = unsafe { std::slice::from_raw_parts(map.as_ptr(), map.len()) };
            let view = Dictionary::from_bytes(bytes).map_err(|_| "dictionary-format")?;
            if view.kind() != kind {
                return Err("dictionary-kind");
            }
            mappings.push(Arc::new(MappedFile {
                view,
                _file: file,
                _map: map,
            }));
        }
        let views = DictionarySet::new(mappings.iter().map(|entry| entry.view))
            .map_err(|_| "dictionary-set")?;
        Ok(Self { views, mappings })
    }

    fn views(&self) -> DictionarySet<'_> {
        self.views
    }
}

type CachedPack = ((PathBuf, LanguageOptions), Weak<MappedPack>);
static MAPPINGS: Mutex<Vec<CachedPack>> = Mutex::new(Vec::new());

pub(super) fn dictionary_directory(module: Option<&Path>, local: Option<&Path>) -> Option<PathBuf> {
    module
        .and_then(install_root)
        .map(|root| root.join("dict"))
        .filter(|path| path.is_dir())
        .or_else(|| local.map(|root| root.join("dict")))
}

pub fn clear_cache() {
    MAPPINGS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
}

pub(super) fn import_auxiliary_table(
    source: &Path,
    destination: &Path,
    dictionary_path: Option<&Path>,
    pack: Option<&MappedPack>,
) -> Result<auxiliary::ImportReport, String> {
    let views = pack.map_or_else(DictionarySet::default, MappedPack::views);
    let (report, result) =
        auxiliary::import_with_directory(source, destination, views, dictionary_path);
    result.map_err(|error| format!("{error}\n\n{report}"))?;
    Ok(report)
}

pub(super) fn import_auxiliary_from_settings(
    source: &Path,
    destination: &Path,
    dictionary_path: &Path,
) -> Result<auxiliary::ImportReport, String> {
    // Provide the same Chinese word dictionary fallback as the menu when the
    // importer's dedicated Mandarin readings index is absent.
    let chinese = MappedPack::load(
        dictionary_path,
        LanguageOptions {
            japanese: false,
            english: false,
        },
        None,
    )
    .ok();
    import_auxiliary_table(source, destination, Some(dictionary_path), chinese.as_ref())
}

fn dictionaries(
    path: &Path,
    languages: LanguageOptions,
    previous: Option<&MappedPack>,
) -> Result<Arc<MappedPack>, &'static str> {
    let mut shared = MAPPINGS.lock().unwrap_or_else(|error| error.into_inner());
    shared.retain(|(_, pack)| pack.strong_count() != 0);
    if let Some(pack) = shared.iter().find_map(|((cached_path, enabled), pack)| {
        (cached_path == path && *enabled == languages)
            .then(|| pack.upgrade())
            .flatten()
    }) {
        return Ok(pack);
    }
    let pack = Arc::new(MappedPack::load(path, languages, previous)?);
    shared.push(((path.to_owned(), languages), Arc::downgrade(&pack)));
    Ok(pack)
}

pub struct Resources {
    settings: RefCell<Option<SettingsStore>>,
    dictionary_path: Option<PathBuf>,
    dictionaries: RefCell<Option<Arc<MappedPack>>>,
    loaded_languages: RefCell<Option<LanguageOptions>>,
    auxiliary: RefCell<Option<TableFile>>,
    auxiliary_revision: Cell<u64>,
    memory: RankingMemory,
    prediction_memory: PredictionMemory,
    read_only: bool,
}

impl Resources {
    pub fn load(memory: RankingMemory) -> Self {
        let dictionary_path =
            dictionary_directory(module_path().ok().as_deref(), local_home().as_deref());
        Self::load_with_access(memory, dictionary_path, roaming_home(), in_app_container())
    }

    #[cfg(test)]
    pub(super) fn load_from(
        memory: RankingMemory,
        dictionary_path: Option<PathBuf>,
        settings_dir: Option<PathBuf>,
    ) -> Self {
        Self::load_with_access(memory, dictionary_path, settings_dir, false)
    }

    fn load_with_access(
        memory: RankingMemory,
        dictionary_path: Option<PathBuf>,
        settings_dir: Option<PathBuf>,
        read_only: bool,
    ) -> Self {
        if !read_only
            && let Some(dir) = &settings_dir
            && memory.set_file(Some(&dir.join("memory.log"))).is_err()
        {
            log_error("memory-open", None);
        }
        let resources = Self {
            settings: RefCell::new(
                settings_dir
                    .as_ref()
                    .map(|dir| SettingsStore::new(dir.join("settings.json"))),
            ),
            dictionary_path,
            dictionaries: RefCell::new(None),
            loaded_languages: RefCell::new(None),
            auxiliary: RefCell::new(
                settings_dir.map(|dir| TableFile::new(dir.join(XIAOHE_FILENAME))),
            ),
            auxiliary_revision: Cell::new(0),
            memory,
            prediction_memory: PredictionMemory::default(),
            read_only,
        };
        resources.refresh_settings();
        resources
    }

    pub fn refresh_settings(&self) {
        self.refresh_settings_with(SettingsStore::refresh);
    }

    pub fn refresh_settings_from_disk(&self) {
        self.refresh_settings_with(SettingsStore::refresh_from_disk);
    }

    fn refresh_settings_with(
        &self,
        refresh: impl FnOnce(&mut SettingsStore) -> Result<(), &'static str>,
    ) {
        if let Some(store) = self.settings.borrow_mut().as_mut()
            && let Err(kind) = refresh(store)
        {
            log_error(kind, None);
        }
        self.memory
            .set_incognito(self.read_only || self.key_settings().incognito);
        self.refresh_dictionaries();
        let using_xiaohe = self
            .settings
            .borrow()
            .as_ref()
            .is_some_and(|store| store.current().0.auxiliary_scheme() == Some(Scheme::Xiaohe));
        if using_xiaohe {
            self.refresh_auxiliary();
        }
    }

    fn refresh_auxiliary(&self) {
        if self
            .auxiliary
            .borrow_mut()
            .as_mut()
            .is_some_and(TableFile::refresh)
        {
            self.bump_auxiliary_revision();
        }
    }

    fn bump_auxiliary_revision(&self) {
        self.auxiliary_revision
            .set(self.auxiliary_revision.get().wrapping_add(1));
    }

    #[cfg(test)]
    pub fn import_auxiliary(&self, source: &Path) -> Result<auxiliary::ImportReport, String> {
        let path = self
            .auxiliary
            .borrow()
            .as_ref()
            .map(|file| file.path().to_owned())
            .ok_or("找不到用户数据目录。")?;
        let pack = self.dictionary_pack();
        let report = import_auxiliary_table(
            source,
            &path,
            self.dictionary_path.as_deref(),
            pack.as_deref(),
        )?;
        *self.auxiliary.borrow_mut() = Some(TableFile::new(path));
        self.bump_auxiliary_revision();
        Ok(report)
    }

    fn refresh_dictionaries(&self) {
        let languages = self.key_settings().languages();
        let mut loaded = self.loaded_languages.borrow_mut();
        if *loaded == Some(languages) {
            return;
        }
        let mut pack = self.dictionaries.borrow_mut();
        *pack = self
            .dictionary_path
            .as_deref()
            .ok_or("dictionary-root")
            .and_then(|path| dictionaries(path, languages, pack.as_deref()))
            .map_err(|kind| log_error(kind, None))
            .ok();
        *loaded = Some(languages);
    }

    pub fn key_settings(&self) -> KeySettings {
        self.settings
            .borrow()
            .as_ref()
            .map_or_else(KeySettings::default, |store| store.current().0.keys)
    }

    pub fn menu_config(&self) -> Config {
        self.settings
            .borrow()
            .as_ref()
            .map_or_else(Config::default, |store| store.current().0.clone())
    }

    pub fn appearance(&self) -> (CandidateSize, PunctuationSetting) {
        self.settings
            .borrow()
            .as_ref()
            .map_or_else(Default::default, |store| {
                let (config, _) = store.current();
                (config.candidate_size, config.punctuation)
            })
    }

    pub fn shows_shape_codes(&self) -> bool {
        self.settings.borrow().as_ref().is_some_and(|store| {
            let config = store.current().0;
            config.aux && config.show_shape_codes
        })
    }

    pub fn guide_hint_pending(&self, allows_context: bool) -> bool {
        !self.read_only
            && self
                .settings
                .borrow()
                .as_ref()
                .is_some_and(|store| store.guide_hint_pending(allows_context))
    }

    pub fn claim_guide_hint(&self, allows_context: bool) -> Result<bool, &'static str> {
        if self.read_only {
            return Ok(false);
        }
        self.settings
            .borrow_mut()
            .as_mut()
            .map_or(Ok(false), |store| store.claim_guide_hint(allows_context))
    }

    pub fn save_setting(&self, edit: Edit) -> Result<(), &'static str> {
        {
            let mut settings = self.settings.borrow_mut();
            let store = settings.as_mut().ok_or("settings-path")?;
            if self.read_only {
                return store.apply_read_only_key_edit(edit);
            }
            store.save(edit)?;
        }
        self.memory.set_incognito(self.key_settings().incognito);
        self.refresh_dictionaries();
        if edit == Edit::Aux(Some(Scheme::Xiaohe)) {
            self.refresh_auxiliary();
        }
        Ok(())
    }

    pub fn dictionary_status(&self) -> (Option<&Path>, bool) {
        (
            self.dictionary_path.as_deref(),
            self.dictionaries.borrow().is_some(),
        )
    }

    pub fn dictionary_pack(&self) -> Option<Arc<MappedPack>> {
        self.dictionaries.borrow().clone()
    }

    pub fn engine<'a>(&self, pack: &'a Option<Arc<MappedPack>>) -> (Engine<'a>, u64) {
        let (settings, revision) = self.settings.borrow().as_ref().map_or_else(
            || {
                (
                    fusion_core::Settings {
                        paging_keys: KeySettings::default().paging_keys(),
                        ..Default::default()
                    },
                    0,
                )
            },
            |store| {
                let (config, revision) = store.current();
                (config.engine_settings(), revision)
            },
        );
        let mut engine = Engine::with_session_memories(
            settings,
            self.memory.clone(),
            self.prediction_memory.clone(),
        );
        if let Some(pack) = pack {
            engine.attach_dictionaries(pack.views());
        }
        if engine.settings().pinyin.auxiliary.scheme == Scheme::Xiaohe
            && engine.settings().pinyin.auxiliary.enabled
        {
            engine
                .set_xiaohe_auxiliary(self.auxiliary.borrow().as_ref().and_then(TableFile::table));
        }
        (engine, revision.wrapping_add(self.auxiliary_revision.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_binaries_share_the_pack_and_development_falls_back() {
        let scratch = crate::settings::tests::Scratch::new();
        let local = scratch
            .store()
            .ensure_file()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let install = local.join("Fusion IME");
        let dict = install.join("dict");
        std::fs::create_dir_all(&dict).unwrap();
        for relative in [
            "fusion_tsf.dll",
            "x86/fusion_tsf.dll",
            "fusion-settings.exe",
        ] {
            assert_eq!(
                dictionary_directory(Some(&install.join(relative)), Some(&local)),
                Some(dict.clone())
            );
        }
        assert_eq!(
            dictionary_directory(Some(&local.join("tsf/fusion_tsf.dll")), Some(&local)),
            Some(local.join("dict"))
        );
    }

    #[test]
    fn restricted_process_types_without_a_memory_file_or_setting_writes() {
        use crate::state::{Change, Key, State};

        let scratch = crate::settings::tests::Scratch::new();
        let directory = scratch
            .store()
            .ensure_file()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let dict = directory.join("dict");
        fusion_cli::DictionaryPack::write_fixtures(&dict).unwrap();
        let user = directory.join("user");
        let memory = RankingMemory::default();
        let resources =
            Resources::load_with_access(memory.clone(), Some(dict), Some(user.clone()), true);
        resources.refresh_settings();
        assert!(resources.save_setting(Edit::ToggleEnglish).is_err());
        resources.save_setting(Edit::ToggleEnglishMode).unwrap();
        resources.refresh_settings();
        assert!(resources.key_settings().english_mode);
        resources.save_setting(Edit::ToggleEnglishMode).unwrap();
        let pack = resources.dictionary_pack();
        let (mut engine, _) = resources.engine(&pack);
        let mut state = State::default();
        for key in "zhongguo".chars() {
            state.apply(Key::Character(key), &mut engine, "");
        }
        assert!(
            matches!(state.apply(Key::Select(0), &mut engine, ""), Change::Commit { text, .. } if text == "中国")
        );
        state.learn(&mut engine);
        assert!(!memory.status().file_attached);
        assert!(!user.exists());
    }

    #[test]
    fn xiaohe_import_survives_restart_and_bad_import_preserves_the_table() {
        use fusion_core::{Query, auxiliary::Source};
        use std::fmt::Write as _;

        let scratch = crate::settings::tests::Scratch::new();
        let mut store = scratch.store();
        let directory = store.ensure_file().unwrap().parent().unwrap().to_owned();
        let dictionaries = directory.join("dict");
        fusion_cli::DictionaryPack::write_fixtures(&dictionaries).unwrap();
        store.save(Edit::Scheme("xiaohe")).unwrap();
        store.save(Edit::Aux(Some(Scheme::Xiaohe))).unwrap();
        let load = || {
            Resources::load_from(
                RankingMemory::default(),
                Some(dictionaries.clone()),
                Some(directory.clone()),
            )
        };
        let resources = load();
        let first = |resources: &Resources, source, expected| {
            let pack = resources.dictionary_pack();
            let (engine, _) = resources.engine(&pack);
            assert_eq!(engine.auxiliary_source(), source);
            assert_eq!(
                engine.candidates(Query {
                    keys: "ycj",
                    context_before_cursor: "",
                    limit: 9,
                })[0]
                    .text,
                expected
            );
        };
        first(&resources, Source::RadicalFallback, "钥");
        let source = directory.join("synthetic");
        let mut rows = String::new();
        for c in ('一'..).take(2000) {
            let code = if c == '咬' { "jk" } else { "aa" };
            writeln!(rows, "{c}\t{code}").unwrap();
        }
        std::fs::write(&source, &rows).unwrap();
        let report = resources.import_auxiliary(&source).unwrap();
        assert_eq!(report.characters, 2000);
        let window_table = directory.join("window-table.tsv");
        let window_report =
            import_auxiliary_from_settings(&source, &window_table, &dictionaries).unwrap();
        assert_eq!(window_report.to_string(), report.to_string());
        assert_eq!(
            std::fs::read(&window_table).unwrap(),
            std::fs::read(directory.join(XIAOHE_FILENAME)).unwrap()
        );
        first(&resources, Source::Xiaohe, "咬");
        let restarted = load();
        first(&restarted, Source::Xiaohe, "咬");

        std::fs::write(&source, "咬\taa\n").unwrap();
        assert!(
            import_auxiliary_from_settings(&source, &window_table, &dictionaries)
                .unwrap_err()
                .contains("不像小鹤形码表")
        );
        assert_eq!(std::fs::read_to_string(window_table).unwrap(), rows);
        assert!(
            restarted
                .import_auxiliary(&source)
                .unwrap_err()
                .contains("不像小鹤形码表")
        );
        assert_eq!(
            std::fs::read_to_string(directory.join(XIAOHE_FILENAME)).unwrap(),
            rows
        );
        first(&restarted, Source::Xiaohe, "咬");
    }

    #[test]
    fn language_settings_only_open_enabled_files_and_reload_on_change() {
        let scratch = crate::settings::tests::Scratch::new();
        let mut reader = scratch.store();
        let path = reader.ensure_file().unwrap().parent().unwrap().join("dict");
        fusion_cli::DictionaryPack::write_fixtures(&path).unwrap();
        let mut writer = scratch.store();
        writer.save(Edit::ToggleJapanese).unwrap();
        // Loading would fail if anything tried to open the locked Japanese lexicon.
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path.join(Kind::Japanese.file_name()))
            .unwrap();
        reader.refresh().unwrap();
        let resources = Resources {
            settings: RefCell::new(Some(reader)),
            dictionary_path: Some(path),
            dictionaries: RefCell::new(None),
            loaded_languages: RefCell::new(None),
            auxiliary: RefCell::default(),
            auxiliary_revision: Cell::default(),
            memory: RankingMemory::default(),
            prediction_memory: PredictionMemory::default(),
            read_only: false,
        };
        resources.refresh_settings();
        let pack = resources.dictionary_pack().unwrap();
        let kinds = |pack: &MappedPack| {
            pack.mappings
                .iter()
                .map(|file| file.view.kind())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&pack),
            [
                Kind::Chinese,
                Kind::ChineseBigram,
                Kind::English,
                Kind::Auxiliary,
                Kind::EnglishBigram
            ]
        );
        let chinese = Arc::downgrade(&pack.mappings[0]);
        drop(pack);
        drop(locked);

        resources.save_setting(Edit::ToggleJapanese).unwrap();
        let pack = resources.dictionary_pack().unwrap();
        assert_eq!(kinds(&pack), Kind::ALL);
        assert!(Arc::ptr_eq(&chinese.upgrade().unwrap(), &pack.mappings[0]));
        let japanese = Arc::downgrade(&pack.mappings[2]);
        drop(pack);

        writer.save(Edit::ToggleJapanese).unwrap();
        writer.save(Edit::ToggleEnglish).unwrap();
        resources.refresh_settings();
        let pack = resources.dictionary_pack().unwrap();
        assert_eq!(
            kinds(&pack),
            [Kind::Chinese, Kind::ChineseBigram, Kind::Auxiliary]
        );
        assert!(japanese.upgrade().is_none());
        assert_eq!(resources.menu_config(), writer.current().0.clone());
    }

    #[test]
    #[ignore = "requires the full dictionaries"]
    fn full_dictionary_wjyi_after_chinese_context() {
        use crate::state::{Change, Key, State};
        use fusion_cli::DictionaryPack;

        let root = super::local_home().unwrap();
        let config: Config =
            serde_json::from_str(r#"{"scheme":"xiaohe","fuzzy":["en-eng","in-ing"],"aux":false}"#)
                .unwrap();
        let type_keys = |state: &mut State, engine: &mut Engine<'_>, keys: &str, context: &str| {
            for key in keys.chars() {
                assert!(matches!(
                    state.apply(Key::Character(key), engine, context),
                    Change::Preedit
                ));
            }
        };
        let query = |views, context| {
            let mut engine = Engine::new(config.engine_settings());
            engine.attach_dictionaries(views);
            let mut state = State::default();
            type_keys(&mut state, &mut engine, "wjyi", context);
            state
                .candidates()
                .iter()
                .map(|c| c.text.clone())
                .collect::<Vec<_>>()
        };
        let current = MappedPack::load(&root.join("dict"), LanguageOptions::default(), None)
            .expect("full dictionaries");
        for context in ["是个什么", "", "是个什么wjy"] {
            let items = query(current.views(), context);
            assert_eq!(items.len(), 9);
            assert_eq!(items[0], "万一");
            println!("full {context:?}: {items:?}");
        }
        let mut engine = Engine::new(config.engine_settings());
        engine.attach_dictionaries(current.views());
        let mut state = State::default();
        let mut preceding = String::new();
        for (keys, word) in [("ui", "是"), ("ge", "个"), ("ufme", "什么")] {
            type_keys(&mut state, &mut engine, keys, &preceding);
            let index = state
                .candidates()
                .iter()
                .position(|candidate| candidate.text == word)
                .unwrap();
            let commit = state.apply(Key::Select(index), &mut engine, &preceding);
            let Change::Commit {
                ref text,
                delete_before: 0,
                ..
            } = commit
            else {
                panic!("expected Chinese commit");
            };
            preceding.push_str(text);
            state.learn(&mut engine);
        }
        assert_eq!(preceding, "是个什么");
        type_keys(&mut state, &mut engine, "wjyi", &preceding);
        assert_eq!(state.candidates().len(), 9);
        assert_eq!(state.candidates()[0].text, "万一");
        let fixtures = DictionaryPack::fixtures().unwrap();
        println!("fixture: {:?}", query(fixtures.views(), "是个什么"));
        let backup = root.join("dict-backup/pre-t05f");
        if backup.is_dir() {
            let backup = MappedPack::load(&backup, LanguageOptions::default(), None)
                .expect("pre-T05f full dictionaries");
            let changed = [
                Kind::Japanese,
                Kind::KanjiMandarin,
                Kind::JapaneseMixed,
                Kind::JapaneseBigram,
            ];
            for mask in 0..(1 << changed.len()) {
                let views = DictionarySet::new(Kind::ALL.into_iter().filter_map(|kind| {
                    let old = changed
                        .iter()
                        .enumerate()
                        .any(|(bit, &changed_kind)| kind == changed_kind && mask & (1 << bit) != 0);
                    if old {
                        backup.views().get(kind)
                    } else {
                        current.views().get(kind)
                    }
                }))
                .unwrap();
                let items = query(views, "是个什么");
                println!("pre-T05f mask {mask:04b}: {items:?}");
                assert_eq!(items.len(), 9);
                assert_eq!(items[0], "万一");
            }
        }
    }

    #[test]
    #[ignore = "release measurement with the installed full dictionaries"]
    fn full_dictionary_prediction_commit_latency() {
        use crate::state::{Change, Key, State};
        use std::time::Instant;

        let root = super::local_home().unwrap();
        let pack = MappedPack::load(&root.join("dict"), LanguageOptions::default(), None)
            .expect("full dictionaries");
        let mut settings = fusion_core::Settings::default();
        settings.prediction.after_commit = true;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        for (keys, word, expected) in [
            ("women", "我们", "的"),
            ("thank", "thank", "you"),
            ("arigatou", "ありがとう", "ございます"),
        ] {
            let mut timings = Vec::with_capacity(120);
            for _ in 0..120 {
                let mut state = State::default();
                for key in keys.chars() {
                    state.apply(Key::Character(key), &mut engine, "");
                }
                let index = state
                    .candidates()
                    .iter()
                    .position(|c| c.text == word)
                    .unwrap();
                let key = Key::Character(char::from(b'1' + index as u8));
                let start = Instant::now();
                let change = state.apply(key, &mut engine, "");
                state.learn(&mut engine);
                timings.push(start.elapsed().as_nanos());
                assert!(matches!(change, Change::Commit { text, .. } if text == word));
                assert!(state.is_predicting());
                assert!(state.candidates().iter().any(|c| c.text == expected));
            }
            timings.sort_unstable();
            println!(
                "{keys}: {} commit keys, P50 {:.3} us, P95 {:.3} us",
                timings.len(),
                timings[timings.len() / 2] as f64 / 1000.0,
                timings[timings.len() * 95 / 100] as f64 / 1000.0,
            );
        }
    }

    #[test]
    #[ignore = "release measurement with the installed full dictionaries"]
    fn full_dictionary_keystroke_latency() {
        use crate::state::{Change, Key, State};
        use fusion_core::Language;
        use std::time::Instant;
        use windows::Win32::System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::GetCurrentProcess,
        };

        fn working_set() -> usize {
            let mut counters = PROCESS_MEMORY_COUNTERS::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) }.unwrap();
            counters.WorkingSetSize
        }

        let root = super::local_home().unwrap();
        let scratch = crate::settings::tests::Scratch::new();
        let mut store = scratch.store();
        store.ensure_file().unwrap();
        store.refresh().unwrap();
        match std::env::var("FUSION_IME_BENCH_LANGUAGES").as_deref() {
            Ok("zh-en") => store.save(Edit::ToggleJapanese).unwrap(),
            Ok("zh") => {
                store.save(Edit::ToggleJapanese).unwrap();
                store.save(Edit::ToggleEnglish).unwrap();
            }
            Ok("all") | Err(_) => {}
            Ok(mode) => panic!("unknown language mode {mode}"),
        }
        let languages = store.current().0.keys.languages();
        let before = working_set();
        let started = Instant::now();
        let dictionary_path = root.join("dict");
        let pack = dictionaries(&dictionary_path, languages, None).expect("full dictionaries");
        let load = started.elapsed();
        let after_load = working_set();
        let mapped: usize = pack.mappings.iter().map(|file| file._map.len()).sum();
        let resources = Resources {
            settings: RefCell::new(Some(store)),
            dictionary_path: Some(dictionary_path),
            dictionaries: RefCell::new(Some(pack)),
            loaded_languages: RefCell::new(Some(languages)),
            auxiliary: RefCell::default(),
            auxiliary_revision: Cell::default(),
            memory: RankingMemory::default(),
            prediction_memory: PredictionMemory::default(),
            read_only: false,
        };
        let samples = [
            "zhongguo",
            "chengri",
            "shiberu",
            "computer",
            "konpyuuta",
            "tsunami",
            "woaibeijingtiananmen",
        ];
        let mut timings = Vec::new();
        for _ in 0..50 {
            for text in samples {
                let mut state = State::default();
                for c in text.chars() {
                    let start = Instant::now();
                    resources.refresh_settings();
                    assert_eq!(resources.key_settings().english_mode, state.english_mode());
                    let pack = resources.dictionary_pack();
                    let (mut engine, _) = resources.engine(&pack);
                    state.apply(Key::Character(c), &mut engine, "输入法");
                    timings.push(start.elapsed().as_micros());
                }
            }
        }
        timings.sort_unstable();
        println!(
            "dictionary validation: {:.2?}; {} keys, P50 {} us, P95 {} us, max {} us",
            load,
            timings.len(),
            timings[timings.len() / 2],
            timings[timings.len() * 95 / 100],
            timings[timings.len() - 1],
        );
        let after_keys = working_set();
        println!(
            "{languages:?}: mapped {mapped} bytes; working set {before} / {after_load} / {after_keys} bytes (before load / after validation / after typing)"
        );
        if languages != LanguageOptions::default() {
            return;
        }

        resources.save_setting(Edit::Scheme("xiaohe")).unwrap();
        let pack = resources.dictionary_pack();
        let (mut engine, _) = resources.engine(&pack);
        let mut state = State::default();
        for c in "xnku".chars() {
            state.apply(Key::Character(c), &mut engine, "");
        }
        let first = state.candidates().to_vec();
        assert!(state.page().has_next);
        assert!(matches!(
            state.apply(Key::NextPage, &mut engine, ""),
            Change::Candidates
        ));
        assert_eq!(state.page().index, 1);
        assert!(!state.candidates().is_empty());
        assert!(
            state
                .candidates()
                .iter()
                .all(|candidate| first.iter().all(|entry| entry.text != candidate.text))
        );
        println!(
            "xnku page 2: {:?}",
            state
                .candidates()
                .iter()
                .map(|c| &c.text)
                .collect::<Vec<_>>()
        );
        state.apply(Key::PreviousPage, &mut engine, "");
        assert_eq!(state.page().index, 0);
        assert_eq!(state.candidates(), first);
        let mut japanese = state.clone();
        japanese.apply(Key::Tab, &mut engine, "");
        assert_eq!(japanese.forced_language(), Some(Language::Chinese));
        japanese.apply(Key::Tab, &mut engine, "");
        assert_eq!(japanese.forced_language(), Some(Language::Japanese));
        assert!(
            japanese
                .candidates()
                .iter()
                .all(|candidate| candidate.language == Language::Japanese)
        );
        for expected in ["咲く", "効く"] {
            assert!(
                japanese
                    .candidates()
                    .iter()
                    .any(|candidate| candidate.text == expected)
            );
        }
        println!(
            "xnku Japanese: {:?}",
            japanese
                .candidates()
                .iter()
                .map(|c| &c.text)
                .collect::<Vec<_>>()
        );

        let mut paging = Vec::new();
        for _ in 0..550 {
            for key in [Key::NextPage, Key::PreviousPage] {
                let start = Instant::now();
                resources.refresh_settings();
                let pack = resources.dictionary_pack();
                let (mut engine, _) = resources.engine(&pack);
                let change = state.apply(key, &mut engine, "");
                paging.push(start.elapsed().as_micros());
                assert!(matches!(change, Change::Candidates));
            }
        }
        paging.sort_unstable();
        println!(
            "xnku paging: {} keys, P50 {} us, P95 {} us, max {} us",
            paging.len(),
            paging[paging.len() / 2],
            paging[paging.len() * 95 / 100],
            paging[paging.len() - 1],
        );
        resources.save_setting(Edit::ToggleEnglishMode).unwrap();
        let pack = resources.dictionary_pack();
        let (mut engine, _) = resources.engine(&pack);
        let mut english = State::default();
        english.apply(
            Key::EnglishMode(resources.key_settings().english_mode),
            &mut engine,
            "",
        );
        let mut direct = Vec::new();
        for _ in 0..550 {
            for c in "Like, 3.14?".chars() {
                let start = Instant::now();
                resources.refresh_settings();
                assert_eq!(
                    resources.key_settings().english_mode,
                    english.english_mode()
                );
                assert!(!english.handles(Key::Character(c)));
                direct.push(start.elapsed().as_nanos());
            }
        }
        direct.sort_unstable();
        println!(
            "English pass-through: {} keys, P50 {:.3} us, P95 {:.3} us",
            direct.len(),
            direct[direct.len() / 2] as f64 / 1000.0,
            direct[direct.len() * 95 / 100] as f64 / 1000.0,
        );
    }
}
