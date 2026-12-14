use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use fusion_core::auxiliary::Scheme as AuxiliaryScheme;
use fusion_core::pinyin::{ParseError, validate_settings};
use fusion_core::punctuation::PunctuationMode;
use fusion_core::{FuzzyPair, InputMode, LanguageOptions, PagingKeys, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const SETTINGS_LIMIT: u64 = 64 * 1024;
const GUIDE_SEEN: &str = "usage_guide_seen";
static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);
type Fields = Map<String, Value>;
type Result<T> = std::result::Result<T, &'static str>;

pub const FUZZY_GROUPS: [&str; 19] = [
    "z-zh",
    "c-ch",
    "s-sh",
    "n-l",
    "h-f",
    "r-l",
    "an-ang",
    "en-eng",
    "in-ing",
    "ian-iang",
    "uan-uang",
    "fa-hua",
    "fan-huan",
    "fang-huang",
    "fei-hui",
    "fen-hun",
    "feng-hong",
    "fo-huo",
    "fu-hu",
];

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CandidateSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

impl CandidateSize {
    pub const CHOICES: [(Self, &'static str); 4] = [
        (Self::Small, "小"),
        (Self::Medium, "中"),
        (Self::Large, "大"),
        (Self::ExtraLarge, "特大"),
    ];

    #[cfg(windows)]
    pub fn quarters(self) -> i32 {
        match self {
            Self::Small => 4,
            Self::Medium => 6,
            Self::Large => 7,
            Self::ExtraLarge => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PunctuationSetting {
    // The user switched the default back to following the language on 2026-12-13.
    #[default]
    #[serde(alias = "always_halfwidth")]
    FollowLanguage,
    AlwaysFullwidth,
}

impl PunctuationSetting {
    pub const CHOICES: [(Self, &'static str); 2] = [
        (Self::FollowLanguage, "跟着语言"),
        (Self::AlwaysFullwidth, "总是全角"),
    ];

    fn toggled(self) -> Self {
        match self {
            Self::FollowLanguage => Self::AlwaysFullwidth,
            Self::AlwaysFullwidth => Self::FollowLanguage,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShiftToggle {
    #[default]
    Both,
    Left,
    Right,
    Off,
}

impl ShiftToggle {
    pub const CHOICES: [(Self, &'static str); 4] = [
        (Self::Both, "左右都可以"),
        (Self::Left, "只用左 Shift"),
        (Self::Right, "只用右 Shift"),
        (Self::Off, "关闭"),
    ];
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct KeySettings {
    pub english_mode: bool,
    pub incognito: bool,
    pub shift_toggle: ShiftToggle,
    pub punctuation_repeat: bool,
    pub punctuation_repeat_ms: u64,
    pub japanese: bool,
    pub english: bool,
    pub paging_arrows: bool,
    pub paging_minus_equal: bool,
    pub paging_brackets: bool,
}

impl Default for KeySettings {
    fn default() -> Self {
        Self {
            english_mode: false,
            incognito: false,
            shift_toggle: ShiftToggle::Both,
            punctuation_repeat: true,
            punctuation_repeat_ms: 600,
            japanese: true,
            english: true,
            paging_arrows: true,
            paging_minus_equal: true,
            paging_brackets: true,
        }
    }
}

impl KeySettings {
    pub fn languages(self) -> LanguageOptions {
        LanguageOptions {
            japanese: self.japanese,
            english: self.english,
        }
    }

    pub fn paging_keys(self) -> PagingKeys {
        PagingKeys {
            arrows: self.paging_arrows,
            minus_equal: self.paging_minus_equal,
            brackets: self.paging_brackets,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    scheme: Option<String>,
    fuzzy: Vec<String>,
    pub aux: bool,
    aux_scheme: AuxiliaryScheme,
    pub show_shape_codes: bool,
    autocorrect: Option<bool>,
    pub candidate_size: CandidateSize,
    pub punctuation: PunctuationSetting,
    #[serde(flatten)]
    pub keys: KeySettings,
}

impl Config {
    pub fn scheme(&self) -> &str {
        self.scheme.as_deref().unwrap_or("quanpin")
    }

    pub fn fuzzy_enabled(&self, group: &str) -> bool {
        self.fuzzy.iter().any(|name| name == group)
    }

    pub fn autocorrect(&self) -> bool {
        self.autocorrect.unwrap_or(true)
    }

    pub fn auxiliary_scheme(&self) -> Option<AuxiliaryScheme> {
        self.aux.then_some(self.aux_scheme)
    }

    pub fn engine_settings(&self) -> Settings {
        let mut settings = Settings::default();
        if self.scheme() != "quanpin" {
            settings.input_mode = InputMode::Shuangpin {
                scheme_id: self.scheme().into(),
            };
        }
        for name in &self.fuzzy {
            if let Some(pair) = FuzzyPair::from_name(name)
                && !settings.fuzzy_pairs.contains(&pair)
            {
                settings.fuzzy_pairs.push(pair);
            }
        }
        settings.pinyin.auxiliary.enabled = self.aux;
        settings.pinyin.auxiliary.scheme = self.aux_scheme;
        settings.pinyin.auxiliary.show_shape_codes = self.show_shape_codes;
        settings.autocorrect = self.autocorrect();
        settings.prediction.after_commit = false;
        settings.languages = self.keys.languages();
        settings.paging_keys = self.keys.paging_keys();
        settings.punctuation_mode = match self.punctuation {
            PunctuationSetting::FollowLanguage => PunctuationMode::FollowLanguage,
            PunctuationSetting::AlwaysFullwidth => PunctuationMode::AlwaysFullwidth,
        };
        settings
    }

    fn from_fields(fields: &Fields) -> Result<Self> {
        let config: Self =
            serde_json::from_value(Value::Object(fields.clone())).map_err(|_| "settings-json")?;
        validate_settings(&config.engine_settings()).map_err(|error| match error {
            ParseError::UnknownScheme(_) => "settings-scheme",
            _ => "settings-pinyin",
        })?;
        if config
            .fuzzy
            .iter()
            .any(|name| FuzzyPair::from_name(name).is_none())
        {
            return Err("settings-fuzzy");
        }
        Ok(config)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Scheme(&'static str),
    ToggleFuzzy(&'static str),
    SetAllFuzzy(bool),
    Aux(Option<AuxiliaryScheme>),
    ToggleShapeCodes,
    ToggleAutocorrect,
    ToggleIncognito,
    ToggleJapanese,
    ToggleEnglish,
    CandidateSize(CandidateSize),
    Punctuation(PunctuationSetting),
    TogglePunctuation,
    ShiftToggle(ShiftToggle),
    ToggleEnglishMode,
    TogglePunctuationRepeat,
    TogglePagingArrows,
    TogglePagingMinusEqual,
    TogglePagingBrackets,
}

impl Edit {
    fn apply(self, config: &Config, fields: &mut Fields) {
        match self {
            Self::Scheme(scheme) => {
                fields.insert("scheme".into(), json!(scheme));
            }
            Self::ToggleFuzzy(group) => {
                let mut fuzzy = config.fuzzy.clone();
                if config.fuzzy_enabled(group) {
                    fuzzy.retain(|name| name != group);
                } else {
                    fuzzy.push(group.into());
                }
                fields.insert("fuzzy".into(), json!(fuzzy));
            }
            Self::SetAllFuzzy(enabled) => {
                let groups = if enabled {
                    FUZZY_GROUPS.as_slice()
                } else {
                    &[]
                };
                fields.insert("fuzzy".into(), json!(groups));
            }
            Self::Aux(scheme) => {
                fields.insert("aux".into(), json!(scheme.is_some()));
                if let Some(scheme) = scheme {
                    fields.insert("aux_scheme".into(), json!(scheme));
                }
            }
            Self::ToggleShapeCodes => {
                fields.insert("show_shape_codes".into(), json!(!config.show_shape_codes));
            }
            Self::ToggleAutocorrect => {
                fields.insert("autocorrect".into(), json!(!config.autocorrect()));
            }
            Self::ToggleIncognito => {
                fields.insert("incognito".into(), json!(!config.keys.incognito));
            }
            Self::ToggleJapanese => {
                fields.insert("japanese".into(), json!(!config.keys.japanese));
            }
            Self::ToggleEnglish => {
                fields.insert("english".into(), json!(!config.keys.english));
            }
            Self::CandidateSize(size) => {
                fields.insert("candidate_size".into(), json!(size));
            }
            Self::Punctuation(mode) => {
                fields.insert("punctuation".into(), json!(mode));
            }
            Self::TogglePunctuation => {
                Self::Punctuation(config.punctuation.toggled()).apply(config, fields);
            }
            Self::ShiftToggle(mode) => {
                fields.insert("shift_toggle".into(), json!(mode));
            }
            Self::ToggleEnglishMode => {
                fields.insert("english_mode".into(), json!(!config.keys.english_mode));
            }
            Self::TogglePunctuationRepeat => {
                fields.insert(
                    "punctuation_repeat".into(),
                    json!(!config.keys.punctuation_repeat),
                );
            }
            Self::TogglePagingArrows => {
                fields.insert("paging_arrows".into(), json!(!config.keys.paging_arrows));
            }
            Self::TogglePagingMinusEqual => {
                fields.insert(
                    "paging_minus_equal".into(),
                    json!(!config.keys.paging_minus_equal),
                );
            }
            Self::TogglePagingBrackets => {
                fields.insert(
                    "paging_brackets".into(),
                    json!(!config.keys.paging_brackets),
                );
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    created: Option<SystemTime>,
    len: u64,
}

fn stamp(path: &Path) -> Result<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(Stamp {
            modified: metadata.modified().map_err(|_| "settings-stat")?,
            created: metadata.created().ok(),
            len: metadata.len(),
        })),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err("settings-stat"),
    }
}

fn read_fields(path: &Path, observed: Option<Stamp>) -> Result<Fields> {
    let Some(observed) = observed else {
        return Ok(Fields::new());
    };
    if observed.len > SETTINGS_LIMIT {
        return Err("settings-size");
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| "settings-open")?
        .take(SETTINGS_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "settings-read")?;
    if bytes.len() as u64 > SETTINGS_LIMIT {
        return Err("settings-size");
    }
    serde_json::from_slice(&bytes).map_err(|_| "settings-json")
}

fn guide_pending(fields: &Fields) -> bool {
    fields.is_empty() || fields.get(GUIDE_SEEN) == Some(&Value::Bool(false))
}

pub struct SettingsStore {
    path: PathBuf,
    observed: Option<Stamp>,
    config: Config,
    revision: u64,
    guide_pending: bool,
}

impl SettingsStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            observed: None,
            config: Config::default(),
            revision: 0,
            guide_pending: true,
        }
    }

    pub fn current(&self) -> (&Config, u64) {
        (&self.config, self.revision)
    }

    fn accept(&mut self, config: Config) {
        // Paging bindings are read on the next key. Keep the current candidate
        // page and any partial selection when only the bindings change.
        self.config.keys.paging_arrows = config.keys.paging_arrows;
        self.config.keys.paging_minus_equal = config.keys.paging_minus_equal;
        self.config.keys.paging_brackets = config.keys.paging_brackets;
        if self.config != config {
            self.revision = self.revision.wrapping_add(1);
        }
        self.config = config;
    }

    pub fn refresh(&mut self) -> Result<()> {
        self.refresh_snapshot(false)
    }

    pub fn refresh_from_disk(&mut self) -> Result<()> {
        self.refresh_snapshot(true)
    }

    fn refresh_snapshot(&mut self, force: bool) -> Result<()> {
        let observed = stamp(&self.path)?;
        if !force && observed == self.observed {
            return Ok(());
        }
        let snapshot = read_fields(&self.path, observed).and_then(|fields| {
            let config = Config::from_fields(&fields)?;
            Ok((config, guide_pending(&fields)))
        });
        // If an editor saved again during the read, retry against its next complete snapshot.
        if stamp(&self.path)? != observed {
            return Ok(());
        }
        if !matches!(snapshot, Err("settings-open" | "settings-read")) {
            // Remember a malformed version so it is logged once, then retry on the next change.
            self.observed = observed;
        }
        self.guide_pending = snapshot.as_ref().is_ok_and(|(_, pending)| *pending);
        self.accept(snapshot?.0);
        Ok(())
    }

    pub fn guide_hint_pending(&self, allows_context: bool) -> bool {
        let keys = self.config.keys;
        allows_context && self.guide_pending && !keys.incognito && !keys.english_mode
    }

    pub fn claim_guide_hint(&mut self, allows_context: bool) -> Result<bool> {
        if !self.guide_hint_pending(allows_context) {
            return Ok(false);
        }
        let _lock = lock_writer(&self.path)?;
        let before = stamp(&self.path)?;
        let mut fields = read_fields(&self.path, before)?;
        let config = Config::from_fields(&fields)?;
        self.guide_pending = guide_pending(&fields);
        if !self.guide_pending || config.keys.incognito || config.keys.english_mode {
            return Ok(false);
        }
        fields.insert(GUIDE_SEEN.into(), json!(true));
        // Leave the cached configuration to refresh normally if another process edited it.
        write_fields(&self.path, before, &fields)?;
        self.guide_pending = false;
        Ok(true)
    }

    pub fn save(&mut self, edit: Edit) -> Result<()> {
        self.update(|_| Some(edit))
    }

    #[cfg(windows)]
    pub fn apply_read_only_key_edit(&mut self, edit: Edit) -> Result<()> {
        let mut config = self.config.clone();
        match edit {
            Edit::ToggleEnglishMode => config.keys.english_mode = !config.keys.english_mode,
            Edit::TogglePunctuation => config.punctuation = config.punctuation.toggled(),
            _ => return Err("settings-read-only"),
        }
        self.accept(config);
        Ok(())
    }

    pub fn update(&mut self, select_edit: impl FnOnce(&Config) -> Option<Edit>) -> Result<()> {
        let _lock = lock_writer(&self.path)?;
        let before = stamp(&self.path)?;
        let mut fields = read_fields(&self.path, before)?;
        let mut config = Config::from_fields(&fields)?;
        if let Some(edit) = select_edit(&config) {
            if fields.is_empty() {
                // New users can configure the IME before their first composition.
                fields.insert(GUIDE_SEEN.into(), json!(false));
            }
            edit.apply(&config, &mut fields);
            if let Some(mode) = fields.get_mut("punctuation")
                && *mode == "always_halfwidth"
            {
                *mode = json!(PunctuationSetting::FollowLanguage);
            }
            fields.remove("predict_after_commit");
            config = Config::from_fields(&fields)?;
            self.observed = Some(write_fields(&self.path, before, &fields)?);
        }
        self.guide_pending = guide_pending(&fields);
        self.accept(config);
        Ok(())
    }

    pub fn ensure_file(&self) -> Result<&Path> {
        let _lock = lock_writer(&self.path)?;
        if stamp(&self.path)?.is_none() {
            write_fields(&self.path, None, &Fields::new())?;
        }
        Ok(&self.path)
    }
}

fn lock_writer(path: &Path) -> Result<File> {
    let parent = path.parent().ok_or("settings-path")?;
    fs::create_dir_all(parent).map_err(|_| "settings-directory")?;
    // Use a separate file: the settings file itself is replaced on every menu write.
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|_| "settings-lock")?;
    lock.lock().map_err(|_| "settings-lock")?;
    Ok(lock)
}

fn write_fields(path: &Path, before: Option<Stamp>, fields: &Fields) -> Result<Stamp> {
    let mut bytes = serde_json::to_vec_pretty(fields).map_err(|_| "settings-serialize")?;
    bytes.push(b'\n');
    if bytes.len() as u64 > SETTINGS_LIMIT {
        return Err("settings-size");
    }
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed),
    ));
    let mut file = File::create_new(&temp).map_err(|_| "settings-temp")?;
    let result = (|| {
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        written.map_err(|_| "settings-write")?;
        let written = stamp(&temp)?.ok_or("settings-temp")?;
        if stamp(path)? != before {
            return Err("settings-changed");
        }
        fs::rename(&temp, path).map_err(|_| "settings-replace")?;
        Ok(written)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs::FileTimes;
    use std::time::Duration;

    #[test]
    fn legacy_settings_default_and_new_menu_edits_persist() {
        let scratch = Scratch::new();
        let mut store = scratch.store();
        fs::write(&store.path, r#"{"scheme":"quanpin","future":true}"#).unwrap();
        store.refresh().unwrap();
        assert_eq!(store.current().0.candidate_size, CandidateSize::Medium);
        assert_eq!(store.current().0.keys, KeySettings::default());
        assert_eq!(
            Config::default().punctuation,
            PunctuationSetting::FollowLanguage
        );
        assert_eq!(
            store.current().0.punctuation,
            PunctuationSetting::FollowLanguage
        );
        store
            .save(Edit::CandidateSize(CandidateSize::ExtraLarge))
            .unwrap();
        store.save(Edit::TogglePunctuation).unwrap();

        let mut second = scratch.store();
        second.refresh().unwrap();
        let (config, _) = second.current();
        assert_eq!(config.candidate_size, CandidateSize::ExtraLarge);
        let settings = config.engine_settings();
        assert_eq!(settings.punctuation_mode, PunctuationMode::AlwaysFullwidth);
        let fields = read_fields(&second.path, stamp(&second.path).unwrap()).unwrap();
        assert_eq!(fields["candidate_size"], json!("extra_large"));
        assert_eq!(fields["punctuation"], json!("always_fullwidth"));
        assert_eq!(fields["future"], json!(true));
        let engine = fusion_core::Engine::new(settings);
        for c in [',', '.', ';', '[', '"'] {
            assert!(crate::state::State::default().needs_idle_punctuation_edit(
                &engine,
                c,
                Some("hello"),
                fusion_session::PunctuationRepeat::Track,
            ));
        }

        second.save(Edit::TogglePunctuation).unwrap();
        store.refresh().unwrap();
        assert_eq!(
            store.current().0.punctuation,
            PunctuationSetting::FollowLanguage
        );
        let fields = read_fields(&second.path, stamp(&second.path).unwrap()).unwrap();
        assert_eq!(fields["punctuation"], json!("follow_language"));
    }

    #[test]
    fn explicitly_saved_fullwidth_mode_survives_unrelated_edits() {
        let scratch = Scratch::new();
        scratch.external_save(r#"{"punctuation":"always_fullwidth"}"#, 1);
        let mut store = scratch.store();
        store.refresh().unwrap();
        assert_eq!(
            store.current().0.punctuation,
            PunctuationSetting::AlwaysFullwidth
        );

        store.save(Edit::ToggleIncognito).unwrap();
        let fields = read_fields(&store.path, stamp(&store.path).unwrap()).unwrap();
        assert_eq!(fields["punctuation"], json!("always_fullwidth"));
    }

    #[test]
    fn retired_punctuation_and_prediction_settings_are_migrated_on_save() {
        let scratch = Scratch::new();
        let legacy =
            r#"{"punctuation":"always_halfwidth","predict_after_commit":true,"future":true}"#;
        scratch.external_save(legacy, 1);
        let mut store = scratch.store();
        store.refresh().unwrap();
        let config = store.current().0;
        assert_eq!(config.punctuation, PunctuationSetting::FollowLanguage);
        let settings = config.engine_settings();
        assert!(!settings.prediction.after_commit);
        assert!(settings.prediction.long_word);
        assert_eq!(fs::read_to_string(scratch.path()).unwrap(), legacy);

        store.save(Edit::ToggleIncognito).unwrap();
        let fields = read_fields(&store.path, stamp(&store.path).unwrap()).unwrap();
        assert_eq!(fields["punctuation"], json!("follow_language"));
        assert!(!fields.contains_key("predict_after_commit"));
        assert_eq!(fields["future"], json!(true));
        let mut reader = scratch.store();
        reader.refresh().unwrap();
        assert_eq!(reader.current().0, store.current().0);
    }

    #[test]
    fn mode_shift_preference_and_punctuation_window_reload_between_instances() {
        let scratch = Scratch::new();
        let mut store = scratch.store();
        let mut second = scratch.store();
        scratch.external_save(
            r#"{"english_mode":true,"shift_toggle":"left","punctuation_repeat":false,"punctuation_repeat_ms":425,"future":true}"#,
            1,
        );
        store.refresh().unwrap();
        assert_eq!(
            store.current().0.keys,
            KeySettings {
                english_mode: true,
                shift_toggle: ShiftToggle::Left,
                punctuation_repeat: false,
                punctuation_repeat_ms: 425,
                ..KeySettings::default()
            }
        );
        store.save(Edit::ToggleEnglishMode).unwrap();
        store.save(Edit::ShiftToggle(ShiftToggle::Right)).unwrap();
        store.save(Edit::TogglePunctuationRepeat).unwrap();
        second.refresh().unwrap();
        assert_eq!(
            second.current().0.keys,
            KeySettings {
                shift_toggle: ShiftToggle::Right,
                punctuation_repeat_ms: 425,
                ..KeySettings::default()
            }
        );
        let fields = read_fields(&second.path, stamp(&second.path).unwrap()).unwrap();
        assert_eq!(fields["future"], json!(true));
    }

    #[test]
    fn paging_keys_default_on_and_round_trip_independently() {
        let scratch = Scratch::new();
        scratch.external_save(r#"{"future":{"enabled":true}}"#, 1);
        let mut writer = scratch.store();
        let mut reader = scratch.store();
        reader.refresh().unwrap();
        let revision = reader.current().1;
        let all = PagingKeys {
            arrows: true,
            minus_equal: true,
            brackets: true,
        };
        assert_eq!(reader.current().0.engine_settings().paging_keys, all);

        for (edit, field, expected) in [
            (
                Edit::TogglePagingArrows,
                "paging_arrows",
                PagingKeys {
                    arrows: false,
                    ..all
                },
            ),
            (
                Edit::TogglePagingMinusEqual,
                "paging_minus_equal",
                PagingKeys {
                    minus_equal: false,
                    ..all
                },
            ),
            (
                Edit::TogglePagingBrackets,
                "paging_brackets",
                PagingKeys {
                    brackets: false,
                    ..all
                },
            ),
        ] {
            for (enabled, settings) in [(false, expected), (true, all)] {
                writer.save(edit).unwrap();
                reader.refresh().unwrap();
                assert_eq!(reader.current().0.engine_settings().paging_keys, settings);
                assert_eq!(reader.current().1, revision);
                let fields = read_fields(&writer.path, stamp(&writer.path).unwrap()).unwrap();
                assert_eq!(fields[field], json!(enabled));
                assert_eq!(fields["future"], json!({"enabled":true}));
            }
        }
    }

    pub struct Scratch(PathBuf);

    impl Scratch {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "fusion-tsf-settings-{}-{}",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> PathBuf {
            self.0.join("settings.json")
        }

        pub fn store(&self) -> SettingsStore {
            SettingsStore::new(self.path())
        }

        pub fn external_save(&self, content: &str, seconds: u64) {
            let mut file = File::create(self.path()).unwrap();
            file.write_all(content.as_bytes()).unwrap();
            file.set_times(FileTimes::new().set_modified(
                SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds),
            ))
            .unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn refresh_from_disk_reads_an_edit_with_the_same_metadata() {
        let scratch = Scratch::new();
        let mut store = scratch.store();
        scratch.external_save(r#"{"scheme":"quanpin"}"#, 1);
        store.refresh().unwrap();
        scratch.external_save(r#"{"scheme":"weiruan"}"#, 1);
        store.refresh().unwrap();
        assert_eq!(store.current().0.scheme(), "quanpin");
        store.refresh_from_disk().unwrap();
        assert_eq!(store.current().0.scheme(), "weiruan");
    }

    #[test]
    fn guide_hint_is_claimed_once_across_writers_and_restarts() {
        let scratch = Scratch::new();
        let mut first = scratch.store();
        let second = scratch.store();
        first.ensure_file().unwrap();
        first.save(Edit::Scheme("weiruan")).unwrap();
        assert!(first.guide_hint_pending(true));
        let barrier = std::sync::Barrier::new(2);
        let claimed = std::thread::scope(|scope| {
            let claim = |mut store: SettingsStore| {
                barrier.wait();
                store.claim_guide_hint(true).unwrap()
            };
            let thread = scope.spawn(move || claim(second));
            [claim(first), thread.join().unwrap()]
        });
        assert_ne!(claimed[0], claimed[1]);

        let mut restarted = scratch.store();
        restarted.refresh().unwrap();
        assert!(!restarted.claim_guide_hint(true).unwrap());
        assert_eq!(restarted.current().0.scheme(), "weiruan");
        assert_eq!(
            read_fields(&restarted.path, restarted.observed).unwrap()[GUIDE_SEEN],
            true
        );
    }

    #[test]
    fn guide_hint_skips_upgrade_and_defers_private_and_english_input() {
        let old = Scratch::new();
        old.external_save(r#"{"future":42}"#, 1);
        let mut upgrade = old.store();
        assert!(!upgrade.claim_guide_hint(true).unwrap());
        assert_eq!(fs::read(&upgrade.path).unwrap(), br#"{"future":42}"#);

        let fresh = Scratch::new();
        let mut store = fresh.store();
        assert!(!store.claim_guide_hint(false).unwrap());
        assert!(!store.path.exists());
        for edit in [Edit::ToggleIncognito, Edit::ToggleEnglishMode] {
            store.save(edit).unwrap();
            assert!(!fresh.store().claim_guide_hint(true).unwrap());
            store.save(edit).unwrap();
        }
        assert!(store.claim_guide_hint(true).unwrap());
        assert!(!store.claim_guide_hint(true).unwrap());
    }

    #[test]
    fn legacy_aux_switch_defaults_to_radical_and_xiaohe_persists() {
        let scratch = Scratch::new();
        for (index, value, expected) in [
            (1, "false", None),
            (2, "true", Some(AuxiliaryScheme::Radical)),
        ] {
            scratch.external_save(&format!(r#"{{"aux":{value}}}"#), index);
            let mut store = scratch.store();
            store.refresh().unwrap();
            assert_eq!(store.current().0.auxiliary_scheme(), expected);
            assert_eq!(
                store.current().0.engine_settings().pinyin.auxiliary.scheme,
                AuxiliaryScheme::Radical
            );
        }
        let mut writer = scratch.store();
        let mut reader = scratch.store();
        for scheme in [
            Some(AuxiliaryScheme::Xiaohe),
            None,
            Some(AuxiliaryScheme::Radical),
        ] {
            writer.save(Edit::Aux(scheme)).unwrap();
            reader.refresh().unwrap();
            let config = reader.current().0;
            assert_eq!(config.auxiliary_scheme(), scheme);
            let options = config.engine_settings().pinyin.auxiliary;
            assert_eq!(options.enabled, scheme.is_some());
            if let Some(scheme) = scheme {
                assert_eq!(options.scheme, scheme);
            }
        }
    }

    #[test]
    fn menu_writes_clean_json_and_keeps_unknown_fields() {
        let scratch = Scratch::new();
        let mut store = scratch.store();
        let path = store.ensure_file().unwrap().to_path_buf();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}\n");
        scratch.external_save(
            r#"{"scheme":"quanpin","fuzzy":["z-zh","z-zh"],"future":{"标签":"中日英","items":[null,42]}}"#,
            0,
        );
        assert_eq!(store.ensure_file().unwrap(), path);
        store.save(Edit::Scheme("weiruan")).unwrap();
        store.save(Edit::ToggleFuzzy("z-zh")).unwrap();
        assert!(!store.current().0.fuzzy_enabled("z-zh"));
        store.save(Edit::SetAllFuzzy(true)).unwrap();
        assert_eq!(
            store.current().0.engine_settings().fuzzy_pairs.len(),
            FUZZY_GROUPS.len()
        );
        store.save(Edit::SetAllFuzzy(false)).unwrap();
        store.save(Edit::ToggleFuzzy("an-ang")).unwrap();
        store
            .save(Edit::Aux(Some(AuxiliaryScheme::Radical)))
            .unwrap();
        let settings = store.current().0.engine_settings();
        assert_eq!(
            settings.input_mode,
            InputMode::Shuangpin {
                scheme_id: "weiruan".into()
            }
        );
        assert_eq!(settings.fuzzy_pairs, [FuzzyPair::AnAng]);
        assert!(settings.pinyin.auxiliary.enabled);
        let text = fs::read_to_string(path).unwrap();
        assert!(text.starts_with("{\n  \"aux\": true,\n") && text.ends_with("}\n"));
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["future"], json!({"标签":"中日英","items":[null,42]}));
    }

    fn default_engine_settings() -> Settings {
        Settings {
            paging_keys: PagingKeys {
                minus_equal: true,
                ..PagingKeys::default()
            },
            ..Settings::default()
        }
    }

    #[test]
    fn neighboring_instances_reload_same_length_changes_and_keep_last_good_settings() {
        let scratch = Scratch::new();
        let mut writer = scratch.store();
        let mut reader = scratch.store();
        reader.refresh().unwrap();
        assert_eq!(
            reader.current().0.engine_settings(),
            default_engine_settings()
        );

        writer.save(Edit::Scheme("xiaohe")).unwrap();
        reader.refresh().unwrap();
        assert_eq!(reader.current(), writer.current());
        scratch.external_save(r#"{"scheme":"xiaohe","fuzzy":["z-zh"]}"#, 1);
        reader.refresh().unwrap();
        let revision = reader.current().1;
        assert!(reader.current().0.fuzzy_enabled("z-zh"));
        scratch.external_save(r#"{"scheme":"xiaohe","fuzzy":["c-ch"]}"#, 2);
        reader.refresh().unwrap();
        assert!(reader.current().0.fuzzy_enabled("c-ch"));
        assert_eq!(reader.current().1, revision + 1);
        reader.refresh().unwrap();
        assert_eq!(reader.current().1, revision + 1);

        for (index, (text, error)) in [
            ("{", "settings-json"),
            ("[]", "settings-json"),
            (r#"{"aux":"yes"}"#, "settings-json"),
            (r#"{"scheme":"unknown"}"#, "settings-scheme"),
            (r#"{"fuzzy":["u-v"]}"#, "settings-fuzzy"),
        ]
        .into_iter()
        .enumerate()
        {
            scratch.external_save(text, 10 + index as u64);
            assert_eq!(reader.refresh(), Err(error));
            reader.refresh().unwrap();
            assert!(reader.current().0.fuzzy_enabled("c-ch"));
            assert_eq!(reader.current().1, revision + 1);
            assert_eq!(
                writer.save(Edit::Aux(Some(AuxiliaryScheme::Radical))),
                Err(error)
            );
            assert_eq!(fs::read_to_string(scratch.path()).unwrap(), text);
        }
        scratch.external_save(r#"{"aux":true}"#, 30);
        reader.refresh().unwrap();
        assert!(reader.current().0.aux);
        fs::remove_file(scratch.path()).unwrap();
        reader.refresh().unwrap();
        assert_eq!(
            reader.current().0.engine_settings(),
            default_engine_settings()
        );
    }

    #[test]
    fn concurrent_menu_sessions_merge_distinct_changes() {
        let scratch = Scratch::new();
        let mut first = scratch.store();
        let mut second = scratch.store();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                first.save(Edit::Scheme("weiruan")).unwrap();
            });
            scope.spawn(|| {
                start.wait();
                second
                    .save(Edit::Aux(Some(AuxiliaryScheme::Radical)))
                    .unwrap();
            });
        });
        first.refresh().unwrap();
        second.refresh().unwrap();
        assert_eq!(first.current().0, second.current().0);
        assert_eq!(first.current().0.scheme(), "weiruan");
        assert!(first.current().0.aux);
    }
}
