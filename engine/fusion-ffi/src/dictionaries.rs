use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

use fusion_core::{
    Engine, LanguageOptions, Settings,
    dictionary::{Dictionary, DictionarySet, Kind},
};
use memmap2::Mmap;

use super::{Status, input_slice};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DictBytes {
    pub data: *const u8,
    pub len: usize,
}

pub(crate) struct EngineState {
    // The extended view lifetimes stay inside this engine. Drop the engine first.
    pub(crate) engine: Engine<'static>,
    pub(crate) sessions: usize,
    pub(crate) directory: Option<PathBuf>,
    mappings: Vec<Mapped>,
}

struct Mapped {
    view: Dictionary<'static>,
    _mapping: Mmap,
}

impl EngineState {
    pub(crate) fn new(settings: Settings) -> Self {
        Self {
            engine: Engine::new(settings),
            sessions: 0,
            directory: None,
            mappings: Vec::new(),
        }
    }

    // The caller keeps the mapped files immutable while they are attached.
    pub(crate) unsafe fn attach_directory(&mut self, directory: &Path) -> Result<(), Status> {
        let directory = fs::canonicalize(directory).map_err(|_| Status::IoError)?;
        let languages = self.engine.settings().languages;
        let (set, mappings) = Self::load(&directory, languages, &[])?;
        if mappings.is_empty() {
            return Err(Status::IoError);
        }
        self.engine.attach_dictionaries(set);
        self.mappings = mappings;
        self.directory = Some(directory);
        Ok(())
    }

    pub(crate) fn update_settings(&mut self, settings: Settings) -> Result<(), Status> {
        let previous = self.engine.settings().languages;
        let languages = settings.languages;
        if previous != languages
            && let Some(directory) = &self.directory
        {
            let (set, mut added) = Self::load(directory, languages, &self.mappings)?;
            self.engine.attach_dictionaries(set);
            self.mappings
                .retain(|entry| entry.view.kind().enabled_for(languages));
            self.mappings.append(&mut added);
        }
        self.engine.update_settings(settings);
        Ok(())
    }

    fn load(
        directory: &Path,
        languages: LanguageOptions,
        existing: &[Mapped],
    ) -> Result<(DictionarySet<'static>, Vec<Mapped>), Status> {
        let mut mappings = Vec::new();
        let mut views = Vec::new();
        for kind in Kind::ALL
            .into_iter()
            .filter(|kind| kind.enabled_for(languages))
        {
            if let Some(mapped) = existing.iter().find(|entry| entry.view.kind() == kind) {
                views.push(mapped.view);
                continue;
            }
            let file = match fs::File::open(directory.join(kind.file_name())) {
                Ok(file) => file,
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(_) => return Err(Status::IoError),
            };
            let metadata = file.metadata().map_err(|_| Status::IoError)?;
            if !metadata.is_file()
                || metadata.len() < fusion_core::dictionary::format::HEADER_LEN as u64
                || metadata.len() > u64::from(u32::MAX)
            {
                return Err(Status::InvalidDictionary);
            }
            // SAFETY: The ABI requires mapped files to remain immutable.
            let map = unsafe { Mmap::map(&file) }.map_err(|_| Status::IoError)?;
            // SAFETY: The map's address is stable when moved, and the view is
            // either discarded here or kept by the engine together with the map.
            let bytes = unsafe { input_slice(map.as_ptr(), map.len())? };
            let view = parse_dictionary(bytes)?;
            if view.kind() != kind {
                return Err(Status::InvalidDictionary);
            }
            mappings.push(Mapped {
                view,
                _mapping: map,
            });
            views.push(view);
        }
        let set = DictionarySet::new(views).map_err(|_| Status::InvalidDictionary)?;
        if existing.is_empty() {
            report_dictionary_format(set);
        }
        Ok((set, mappings))
    }

    // The caller keeps successful attachments valid until replacement or destruction.
    pub(crate) unsafe fn attach_bytes(&mut self, blocks: &[DictBytes]) -> Result<(), Status> {
        let views = blocks
            .iter()
            .map(|block| {
                // SAFETY: The caller keeps these bytes immutable and alive
                // for as long as the engine uses the dictionary views.
                let bytes = unsafe { input_slice(block.data, block.len)? };
                parse_dictionary(bytes)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let set = DictionarySet::new(views).map_err(|_| Status::InvalidDictionary)?;
        report_dictionary_format(set);
        // Switch views before dropping the previous mappings.
        self.engine.attach_dictionaries(set);
        self.mappings.clear();
        self.directory = None;
        Ok(())
    }
}

fn parse_dictionary(bytes: &[u8]) -> Result<Dictionary<'_>, Status> {
    Dictionary::from_bytes(bytes).map_err(|error| {
        let _ = writeln!(io::stderr().lock(), "Fusion IME: {error}");
        Status::InvalidDictionary
    })
}

fn report_dictionary_format(set: DictionarySet<'_>) {
    if set
        .get(Kind::ChineseBigram)
        .is_some_and(Dictionary::is_legacy_chinese_bigram)
    {
        let _ = writeln!(
            io::stderr().lock(),
            "Fusion IME: 中文二元是旧格式（v1），使用旧版打分"
        );
    }
}
