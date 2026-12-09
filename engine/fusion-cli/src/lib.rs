//! Dictionary preparation for the local CLI and browser trial app.

use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::Path,
};

use fusion_core::{
    LanguageOptions,
    dictionary::{Dictionary, DictionaryData, DictionarySet, Kind},
};
use memmap2::Mmap;

mod dictionary;

pub use dictionary::{run as build_dict, verify as verify_dict, web_dict};

enum Storage {
    Owned(Vec<DictionaryData>),
    Mapped(Vec<DictionaryData<Mmap>>),
}

pub struct DictionaryPack(Storage);

impl DictionaryPack {
    /// Write the repository test dictionaries for callers that attach files.
    pub fn write_fixtures(directory: &Path) -> Result<(), String> {
        fs::create_dir_all(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        for bytes in dictionary::fixtures()? {
            let dictionary = Dictionary::from_bytes(&bytes).map_err(|error| error.to_string())?;
            let path = directory.join(dictionary.kind().file_name());
            fs::write(&path, bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(())
    }

    pub fn fixtures() -> Result<Self, String> {
        let dictionaries = dictionary::fixtures()?
            .into_iter()
            .map(DictionaryData::new)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        DictionarySet::new(dictionaries.iter().map(DictionaryData::view))
            .map_err(|error| error.to_string())?;
        Ok(Self(Storage::Owned(dictionaries)))
    }

    pub fn load(directory: &Path) -> Result<Self, String> {
        Self::load_with_languages(directory, LanguageOptions::default())
    }

    pub fn load_with_languages(
        directory: &Path,
        languages: LanguageOptions,
    ) -> Result<Self, String> {
        let pack = Self::load_pack(directory, languages, |mut file| {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(bytes)
        })?;
        Ok(Self(Storage::Owned(pack)))
    }

    /// # Safety
    /// Mapped dictionary files must remain immutable while this pack is live.
    pub unsafe fn map(directory: &Path) -> Result<Self, String> {
        // SAFETY: The caller guarantees immutable files for the lifetime of the pack.
        unsafe { Self::map_with_languages(directory, LanguageOptions::default()) }
    }

    /// # Safety
    /// Mapped dictionary files must remain immutable while this pack is live.
    pub unsafe fn map_with_languages(
        directory: &Path,
        languages: LanguageOptions,
    ) -> Result<Self, String> {
        // SAFETY: The caller guarantees immutable files for the lifetime of the pack.
        let pack = Self::load_pack(directory, languages, |file| unsafe { Mmap::map(&file) })?;
        Ok(Self(Storage::Mapped(pack)))
    }

    fn load_pack<B: AsRef<[u8]>>(
        directory: &Path,
        languages: LanguageOptions,
        read: impl Fn(File) -> io::Result<B>,
    ) -> Result<Vec<DictionaryData<B>>, String> {
        let mut pack = Vec::new();
        for kind in Kind::ALL
            .into_iter()
            .filter(|kind| kind.enabled_for(languages))
        {
            let path = directory.join(kind.file_name());
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(error) if kind.is_optional() && error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("{}: {error}", path.display())),
            };
            let bytes = read(file).map_err(|error| format!("{}: {error}", path.display()))?;
            // SAFETY: Both readers supply owned, stable, immutable bytes.
            let dictionary = unsafe { DictionaryData::from_immutable_bytes(bytes) }
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if dictionary.view().kind() != kind {
                return Err(format!("{}: incorrect dictionary kind", path.display()));
            }
            pack.push(dictionary);
        }
        let set = DictionarySet::new(pack.iter().map(DictionaryData::view))
            .map_err(|error| error.to_string())?;
        if set
            .get(Kind::ChineseBigram)
            .is_some_and(Dictionary::is_legacy_chinese_bigram)
        {
            eprintln!(
                "Warning: {}: 中文二元是旧格式（v1），使用旧版打分",
                directory.join(Kind::ChineseBigram.file_name()).display()
            );
        }
        Ok(pack)
    }

    pub fn views(&self) -> DictionarySet<'_> {
        match &self.0 {
            Storage::Owned(pack) => DictionarySet::from_data(pack),
            Storage::Mapped(pack) => DictionarySet::from_data(pack),
        }
        .expect("validated dictionary pack")
    }
}
