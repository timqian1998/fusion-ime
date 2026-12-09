use std::{
    borrow::Cow,
    fmt,
    fs::{self, OpenOptions},
    io::{self, BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use encoding_rs::{GB18030, UTF_8, UTF_16BE, UTF_16LE};

use crate::{
    dictionary::{Dictionary, DictionarySet, Kind},
    pinyin,
};

use super::{MIN_CHARACTERS, Table, is_han, shape, single_han};

#[cfg(test)]
mod tests;

#[repr(u32)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    #[default]
    Unknown = 0,
    TwoColumn = 1,
    SoundShape = 2,
    Rime = 3,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    pub ignored: usize,
    pub malformed: usize,
    pub multi_character: usize,
    pub reading_mismatch: usize,
}

impl Skipped {
    pub fn total(&self) -> usize {
        self.ignored + self.malformed + self.multi_character + self.reading_mismatch
    }
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub format: Format,
    pub characters: usize,
    pub skipped: Skipped,
    /// Counts single-character rows before deduplication, for phonetic validation.
    pub phonetic_rows: usize,
    pub phonetic_matches: usize,
    pub first_issue: Option<(usize, String)>,
}

impl fmt::Display for ImportReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let format = match self.format {
            Format::Unknown => "未识别",
            Format::TwoColumn => "两列形码表",
            Format::SoundShape => "小鹤音形表",
            Format::Rime => "Rime 码表",
        };
        write!(
            f,
            "格式：{format}\n单字：{}\n跳过：{} 行（空行、表头或注释 {}，格式错误 {}，多字 {}，读音不符 {}）",
            self.characters,
            self.skipped.total(),
            self.skipped.ignored,
            self.skipped.malformed,
            self.skipped.multi_character,
            self.skipped.reading_mismatch,
        )?;
        if self.phonetic_rows > 0 {
            write!(
                f,
                "\n小鹤双拼吻合：{}/{}",
                self.phonetic_matches, self.phonetic_rows
            )?;
        }
        if let Some((line, summary)) = &self.first_issue {
            write!(f, "\n首处跳过的数据：第 {line} 行，{summary}")?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum ImportError {
    Read(io::Error),
    Encoding,
    NotXiaohe,
    Write(io::Error),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => write!(f, "无法读取源文件（{error}）"),
            Self::Encoding => {
                f.write_str("无法解码源文件，请使用 UTF-8、带 BOM 的 UTF-16，或 GB18030")
            }
            Self::NotXiaohe => {
                f.write_str("不像小鹤形码表：至少需要 2,000 个单字，音形表的读音吻合率至少为 90%")
            }
            Self::Write(error) => write!(f, "无法保存形码表（{error}）"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Validate the entire source before replacing the destination. The caller supplies both paths.
pub fn import(
    source: &Path,
    destination: &Path,
    dictionaries: DictionarySet<'_>,
) -> (ImportReport, Result<Table, ImportError>) {
    import_with_directory(source, destination, dictionaries, None)
}

/// For phonetic validation, use the attached Mandarin readings or read them from
/// the dictionary directory for this import only. Missing or invalid readings
/// files leave the attached Chinese dictionary as the fallback.
pub fn import_with_directory(
    source: &Path,
    destination: &Path,
    dictionaries: DictionarySet<'_>,
    dictionary_directory: Option<&Path>,
) -> (ImportReport, Result<Table, ImportError>) {
    let mut report = ImportReport::default();
    let result = fs::read(source)
        .map_err(ImportError::Read)
        .and_then(|bytes| {
            let text = decode(&bytes)?;
            parse(&text, dictionaries, dictionary_directory, &mut report)
        })
        .and_then(|table| {
            write_table(destination, &table).map_err(ImportError::Write)?;
            Ok(table)
        });
    (report, result)
}

fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, ImportError> {
    let (encoding, payload) = if let Some((encoding, bom)) = encoding_rs::Encoding::for_bom(bytes) {
        (encoding, &bytes[bom..])
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(Cow::Borrowed(text));
    } else {
        (GB18030, bytes)
    };
    debug_assert!([UTF_8, UTF_16LE, UTF_16BE, GB18030].contains(&encoding));
    encoding
        .decode_without_bom_handling_and_without_replacement(payload)
        .ok_or(ImportError::Encoding)
}

fn columns(line: &str, tabs: bool, rime: bool) -> (&str, &str) {
    if tabs {
        let mut fields = line.split('\t').map(str::trim);
        let word = fields.next().unwrap_or("");
        let code = fields.next().unwrap_or("");
        if rime {
            fields.next();
        }
        if fields.next().is_some() {
            return (word, "");
        }
        (word, code)
    } else {
        let mut fields = line
            .split(|c: char| c.is_whitespace() || matches!(c, '=' | ','))
            .filter(|field| !field.is_empty());
        let first = fields.next().unwrap_or("");
        let second = fields.next().unwrap_or("");
        if !first.is_empty() && first.chars().all(is_han) {
            (first, if fields.next().is_none() { second } else { "" })
        } else {
            (second, if fields.next().is_none() { first } else { "" })
        }
    }
}

fn ignored(line: &str) -> bool {
    if line.is_empty() || line.starts_with('#') {
        return true;
    }
    let (word, code) = columns(line, true, false);
    matches!(
        word.to_ascii_lowercase().as_str(),
        "字" | "汉字" | "文字" | "character" | "hanzi" | "text"
    ) && matches!(
        code.to_ascii_lowercase().as_str(),
        "形码" | "编码" | "辅助码" | "code" | "shape"
    )
}

fn phonetic_code(code: &str) -> Option<([u8; 2], [u8; 2])> {
    let first = shape(code.get(..2)?)?;
    let suffix = shape(code.get(2..)?)?;
    Some((first, suffix))
}

fn yaml_header(text: &str) -> Result<Option<usize>, usize> {
    let mut yaml_start = None;
    for (index, line) in text.lines().map(str::trim).enumerate() {
        if line == "..." {
            return Ok(Some(index + 1));
        }
        if line == "---" {
            yaml_start.get_or_insert(index + 1);
        }
        if yaml_start.is_none() {
            let (word, code) = columns(line, false, false);
            if single_han(word).is_some()
                && (shape(code).is_some() || phonetic_code(code).is_some())
            {
                break;
            }
        }
    }
    yaml_start.map_or(Ok(None), Err)
}

fn parse(
    text: &str,
    dictionaries: DictionarySet<'_>,
    dictionary_directory: Option<&Path>,
    report: &mut ImportReport,
) -> Result<Table, ImportError> {
    let yaml_end = match yaml_header(text) {
        Ok(end) => end,
        Err(line) => {
            report.format = Format::Rime;
            report.skipped.ignored = line - 1;
            report.skipped.malformed = text.lines().count() - line + 1;
            report.first_issue = Some((line, "YAML 表头缺少结束标记 ...".into()));
            return Err(ImportError::NotXiaohe);
        }
    };
    let rime = yaml_end.is_some();
    let header = yaml_end.unwrap_or(0);
    let (mut short, mut long) = (0, 0);
    for line in text
        .lines()
        .skip(header)
        .map(str::trim)
        .filter(|line| !ignored(line))
    {
        let (word, code) = columns(line, true, rime);
        if single_han(word).is_some() && shape(code).is_some() {
            short += 1;
        }
        let (word, code) = columns(line, rime, rime);
        if single_han(word).is_some() && phonetic_code(code).is_some() {
            long += 1;
        }
    }
    let phonetic = long > 0 && long >= short;
    report.format = if rime {
        Format::Rime
    } else if phonetic {
        Format::SoundShape
    } else if short > 0 {
        Format::TwoColumn
    } else {
        Format::Unknown
    };

    let attached_mandarin = dictionaries.get(Kind::KanjiMandarin);
    let temporary_mandarin = if phonetic
        && attached_mandarin.is_none()
        && let Some(directory) = dictionary_directory
    {
        fs::read(directory.join(Kind::KanjiMandarin.file_name())).ok()
    } else {
        None
    };
    let mandarin = attached_mandarin.or_else(|| {
        temporary_mandarin
            .as_deref()
            .and_then(|bytes| Dictionary::from_bytes(bytes).ok())
            .filter(|dict| dict.kind() == Kind::KanjiMandarin)
    });
    let chinese = dictionaries.get(Kind::Chinese);

    let mut entries = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if index < header || ignored(line) {
            report.skipped.ignored += 1;
            continue;
        }
        let (word, code) = columns(line, !phonetic || rime, rime);
        if let Some(character) = single_han(word) {
            if phonetic {
                report.phonetic_rows += 1;
                if let Some((sound, suffix)) = phonetic_code(code) {
                    if reading_matches(mandarin, chinese, character, sound) {
                        report.phonetic_matches += 1;
                        entries.push((character, suffix));
                        continue;
                    }
                    report.skipped.reading_mismatch += 1;
                } else {
                    report.skipped.malformed += 1;
                }
            } else if let Some(code) = shape(code) {
                entries.push((character, code));
                continue;
            } else {
                report.skipped.malformed += 1;
            }
        } else if !word.is_empty() && word.chars().all(is_han) {
            report.skipped.multi_character += 1;
        } else {
            report.skipped.malformed += 1;
        }
        if report.first_issue.is_none() {
            let summary = line
                .chars()
                .take(80)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            report.first_issue = Some((index + 1, summary));
        }
    }
    let table = Table::new(entries);
    report.characters = table.characters();
    if report.characters < MIN_CHARACTERS
        || phonetic && report.phonetic_matches * 10 < report.phonetic_rows * 9
    {
        return Err(ImportError::NotXiaohe);
    }
    Ok(table)
}

fn reading_matches(
    mandarin: Option<Dictionary<'_>>,
    chinese: Option<Dictionary<'_>>,
    character: char,
    sound: [u8; 2],
) -> bool {
    let mut text = [0; 4];
    let word = character.encode_utf8(&mut text);
    pinyin::xiaohe_readings(sound).any(|syllable| {
        mandarin
            .and_then(|dict| dict.kanji_mandarin(character).ok().flatten())
            .is_some_and(|mut ids| ids.any(|id| id == Ok(syllable)))
            || chinese.is_some_and(|dict| {
                dict.zh_exact(&[syllable])
                    .is_ok_and(|rows| rows.filter_map(Result::ok).any(|row| row.word == word))
            })
    })
}

fn write_table(destination: &Path, table: &Table) -> io::Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let (path, file) = loop {
        let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".aux-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new().create_new(true).write(true).open(&path) {
            Ok(file) => break (path, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let result = (|| {
        let mut writer = BufWriter::new(file);
        for &(character, [first, second]) in &*table.entries {
            write!(writer, "{character}\t{}", char::from(first))?;
            if second != 0 {
                writer.write_all(&[second])?;
            }
            writer.write_all(b"\n")?;
        }
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        fs::rename(&path, destination)
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}
