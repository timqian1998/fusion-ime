//! Selectable single-character shape codes and the user's portable table.

use std::{
    borrow::Cow,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use serde::{Deserialize, Serialize};

use crate::{dictionary::Dictionary, pinyin::AuxiliaryOptions};

mod import;

pub use import::{Format, ImportError, ImportReport, Skipped, import, import_with_directory};

pub const XIAOHE_FILENAME: &str = "aux_xiaohe.tsv";
const MIN_CHARACTERS: usize = 2_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    #[default]
    Radical,
    Xiaohe,
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Off = 0,
    Radical = 1,
    Xiaohe = 2,
    RadicalFallback = 3,
}

#[derive(Debug)]
pub struct Table {
    // Two bytes per shape, with 0 padding one-letter codes. Sorting keeps
    // lookup allocation-free and preserves every distinct code for a character.
    entries: Box<[(char, [u8; 2])]>,
}

/// Cache an imported table for shells that recreate their engine between keys.
pub struct TableFile {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    table: Option<Arc<Table>>,
}

impl TableFile {
    pub fn new(path: PathBuf) -> Self {
        let mut file = Self {
            path,
            stamp: None,
            table: None,
        };
        file.refresh();
        file
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn table(&self) -> Option<Arc<Table>> {
        self.table.clone()
    }

    /// Reload a changed file, including a new import from another process.
    pub fn refresh(&mut self) -> bool {
        let metadata = fs::metadata(&self.path).ok();
        let stamp = metadata
            .filter(fs::Metadata::is_file)
            .and_then(|metadata| Some((metadata.modified().ok()?, metadata.len())));
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        self.table = stamp
            .and_then(|_| Table::load(&self.path).ok())
            .map(Arc::new);
        true
    }
}

impl Table {
    fn new(mut entries: Vec<(char, [u8; 2])>) -> Self {
        entries.sort_unstable();
        entries.dedup();
        Self {
            entries: entries.into_boxed_slice(),
        }
    }

    fn characters(&self) -> usize {
        self.entries
            .iter()
            .enumerate()
            .filter(|&(index, &(character, _))| {
                index == 0 || self.entries[index - 1].0 != character
            })
            .count()
    }

    /// Heap bytes used by the resident entries, excluding the shared owner.
    pub fn heap_bytes(&self) -> usize {
        std::mem::size_of_val(self.entries.as_ref())
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        let mut entries = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let entry = line
                .split_once('\t')
                .and_then(|(word, code)| Some((single_han(word)?, shape(code)?)));
            entries.push(entry.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid shape row {}", index + 1),
                )
            })?);
        }
        let table = Self::new(entries);
        if table.characters() < MIN_CHARACTERS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "too few shape characters",
            ));
        }
        Ok(table)
    }

    fn codes_for(&self, character: char) -> impl Iterator<Item = [u8; 2]> + '_ {
        let start = self.entries.partition_point(|&(word, _)| word < character);
        self.entries[start..]
            .iter()
            .take_while(move |&&(word, _)| word == character)
            .map(|&(_, code)| code)
    }

    fn matches(&self, character: char, keys: &str) -> bool {
        self.codes_for(character)
            .any(|code| prefix_matches(&code, keys))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Lookup<'t, 'd> {
    Off,
    Radical(Option<Dictionary<'d>>),
    Xiaohe(&'t Table),
    RadicalFallback(Option<Dictionary<'d>>),
}

impl<'t, 'd> Lookup<'t, 'd> {
    pub(crate) fn new(
        options: &AuxiliaryOptions,
        table: Option<&'t Table>,
        radical: Option<Dictionary<'d>>,
    ) -> Self {
        match (options.enabled, options.scheme, table) {
            (false, _, _) => Self::Off,
            (true, Scheme::Radical, _) => Self::Radical(radical),
            (true, Scheme::Xiaohe, Some(table)) => Self::Xiaohe(table),
            (true, Scheme::Xiaohe, None) => Self::RadicalFallback(radical),
        }
    }

    pub(crate) fn source(self) -> Source {
        match self {
            Self::Off => Source::Off,
            Self::Radical(_) => Source::Radical,
            Self::Xiaohe(_) => Source::Xiaohe,
            Self::RadicalFallback(_) => Source::RadicalFallback,
        }
    }

    pub(crate) fn matches(self, character: char, keys: &str) -> bool {
        match self {
            Self::Off => false,
            Self::Xiaohe(table) => table.matches(character, keys),
            Self::Radical(dict) | Self::RadicalFallback(dict) => radical_code(dict, character)
                .is_some_and(|code| prefix_matches(code.as_bytes(), keys)),
        }
    }

    pub(crate) fn hint(self, text: &str) -> Option<Cow<'d, str>> {
        let character = single_han(text)?;
        match self {
            Self::Off => None,
            Self::Radical(dict) | Self::RadicalFallback(dict) => {
                let code = radical_code(dict, character)?;
                shape(code)?;
                Some(if code.bytes().any(|byte| byte.is_ascii_uppercase()) {
                    Cow::Owned(code.to_ascii_lowercase())
                } else {
                    Cow::Borrowed(code)
                })
            }
            Self::Xiaohe(table) => {
                let mut codes = table.codes_for(character).take(3).peekable();
                codes.peek()?;
                let mut hint = String::with_capacity(8);
                for [first, second] in codes {
                    if !hint.is_empty() {
                        hint.push('/');
                    }
                    hint.push(char::from(first));
                    if second != 0 {
                        hint.push(char::from(second));
                    }
                }
                Some(Cow::Owned(hint))
            }
        }
    }
}

fn radical_code(dict: Option<Dictionary<'_>>, character: char) -> Option<&str> {
    dict?.auxiliary_code(character).ok().flatten()
}

fn prefix_matches(code: &[u8], keys: &str) -> bool {
    code.get(..keys.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(keys.as_bytes()))
}

fn shape(code: &str) -> Option<[u8; 2]> {
    match code.as_bytes() {
        [a] if a.is_ascii_alphabetic() => Some([a.to_ascii_lowercase(), 0]),
        [a, b] if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() => {
            Some([a.to_ascii_lowercase(), b.to_ascii_lowercase()])
        }
        _ => None,
    }
}

fn is_han(c: char) -> bool {
    matches!(c,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' |
        '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{2ee5f}' |
        '\u{2f800}'..='\u{2fa1f}' | '\u{30000}'..='\u{3347f}'
    )
}

fn single_han(word: &str) -> Option<char> {
    let mut chars = word.chars();
    chars
        .next()
        .filter(|&c| is_han(c) && chars.next().is_none())
}
