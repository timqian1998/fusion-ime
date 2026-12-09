use std::{
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    Entry, MemoryErrorCode as Code, MemoryImportReport, MemoryIssue, RememberedSelection, Row,
    Selections, UserWord, index,
    store::{invalid, replace_file, suffixed},
};
use crate::Language;

const VERSION: &str = "# fusion-ime-memory-tsv\t1";
const COLUMNS: &str =
    "kind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins";
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ROWS: usize = 4096;
static EXPORT_ID: AtomicU64 = AtomicU64::new(0);

pub(super) fn write(path: &Path, selections: &Selections) -> io::Result<u32> {
    let staging = suffixed(
        path,
        &format!(
            ".{}-{}.tmp",
            std::process::id(),
            EXPORT_ID.fetch_add(1, Ordering::Relaxed),
        ),
    );
    let mut written = 0;
    replace_file(path, &staging, |file| {
        let mut output = BufWriter::new(file);
        writeln!(output, "{VERSION}\n{COLUMNS}")?;
        for row in selections.rows().filter(Row::valid) {
            match row {
                Row::Selection(keys, entry) => {
                    let selection = entry.value;
                    let choice = selection.choices[index(selection.primary)]
                        .as_ref()
                        .ok_or_else(|| invalid("missing remembered candidate"))?;
                    writeln!(
                        output,
                        "selection\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t\t{}",
                        json(&selection.scheme)?,
                        json(&keys)?,
                        json(&choice.text)?,
                        json(&choice.reading)?,
                        entry.count,
                        entry.modified,
                        json(&selection.primary)?,
                        json(&selection.choices)?,
                    )?;
                }
                Row::App(app, entry) => writeln!(
                    output,
                    "app\t\t\t\t\t{}\t{}\t{}\t{}\t",
                    entry.count,
                    entry.modified,
                    json(&entry.value)?,
                    json(&app)?,
                )?,
                Row::Word(word) => writeln!(
                    output,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t\"zh\"\t\t",
                    if word.pending { "pending_word" } else { "word" },
                    json(&word.scheme)?,
                    json(&word.keys)?,
                    json(&word.text)?,
                    json(&word.reading)?,
                    word.count,
                    word.last_used,
                )?,
            }
            written += 1;
        }
        output.flush()
    })?;
    Ok(written)
}

pub(super) fn read(
    path: &Path,
    strict: bool,
    report: &mut MemoryImportReport,
) -> Result<Vec<Row>, MemoryIssue> {
    let io_issue = |error: io::Error| MemoryIssue::from_io(&error);
    let file = File::open(path).map_err(io_issue)?;
    if file.metadata().map_err(io_issue)?.len() > MAX_BYTES {
        return Err(MemoryIssue::new(Code::LimitExceeded, 0));
    }
    let mut reader = BufReader::new(file.take(MAX_BYTES + 1));
    let mut line = Vec::new();
    let mut bytes = 0;
    for (index, header) in [VERSION.as_bytes(), COLUMNS.as_bytes()]
        .into_iter()
        .enumerate()
    {
        bytes += reader.read_until(b'\n', &mut line).map_err(io_issue)? as u64;
        let mut content = line_content(&line);
        if index == 0 {
            content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
        }
        if bytes > MAX_BYTES {
            return Err(MemoryIssue::new(Code::LimitExceeded, index as u32 + 1));
        }
        if content != header {
            return Err(MemoryIssue::new(Code::InvalidHeader, index as u32 + 1));
        }
        line.clear();
    }
    let mut rows = Vec::new();
    let mut line_number = 2;
    let mut records = 0;
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line).map_err(io_issue)?;
        if read == 0 {
            break;
        }
        line_number += 1;
        bytes += read as u64;
        if bytes > MAX_BYTES || strict && rows.len() == MAX_ROWS {
            return Err(MemoryIssue::new(Code::LimitExceeded, line_number));
        }
        let content = line_content(&line);
        if content.is_empty() {
            continue;
        }
        records += 1;
        if records > MAX_ROWS {
            return Err(MemoryIssue::new(Code::LimitExceeded, line_number));
        }
        let parsed = std::str::from_utf8(content)
            .map_err(|_| "Memory TSV record is not valid UTF-8.")
            .and_then(parse);
        match parsed {
            Ok(row) => rows.push(row),
            Err(message) => {
                report.skipped += 1;
                let issue = MemoryIssue {
                    code: Code::InvalidRow,
                    message,
                    line: line_number,
                };
                report.first_issue.get_or_insert(issue);
                if strict {
                    return Err(issue);
                }
            }
        }
    }
    Ok(rows)
}

fn line_content(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n")
        .map_or(line, |line| line.strip_suffix(b"\r").unwrap_or(line))
}

fn parse(line: &str) -> Result<Row, &'static str> {
    let columns: Vec<_> = line.splitn(11, '\t').collect();
    let [
        kind,
        scheme,
        keys,
        text,
        reading,
        count,
        time,
        language,
        app,
        origins,
    ] = columns[..]
    else {
        return Err("Expected ten tab-separated columns.");
    };
    let count = count.parse().map_err(|_| "Invalid memory count.")?;
    let modified = time.parse().map_err(|_| "Invalid memory timestamp.")?;
    let language: Language = from_json(language)?;
    let row = match kind {
        "selection" => {
            let mut choice = RememberedSelection {
                scheme: from_json(scheme)?,
                primary: language,
                choices: from_json(origins)?,
            };
            let text: String = from_json(text)?;
            // Text is the same for all lane origins. The reading column edits the primary lane.
            for origin in choice.choices.iter_mut().flatten() {
                origin.text.clone_from(&text);
            }
            if let Some(primary) = &mut choice.choices[index(language)] {
                primary.reading = from_json(reading)?;
            }
            Row::Selection(
                from_json(keys)?,
                Entry {
                    value: choice,
                    count,
                    modified,
                    history: None,
                },
            )
        }
        "app" => Row::App(
            from_json(app)?,
            Entry {
                value: language,
                count,
                modified,
                history: None,
            },
        ),
        "word" | "pending_word" if language == Language::Chinese => Row::Word(UserWord {
            scheme: from_json(scheme)?,
            keys: from_json(keys)?,
            text: from_json(text)?,
            reading: from_json(reading)?,
            count,
            last_used: modified,
            pending: kind == "pending_word",
            history: None,
        }),
        _ => return Err("Unknown memory TSV record type or incompatible language."),
    };
    if row.valid() {
        Ok(row)
    } else {
        Err("Memory TSV record has out-of-range or inconsistent fields.")
    }
}

fn from_json<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, &'static str> {
    serde_json::from_str(value).map_err(|_| "Malformed JSON field in memory TSV record.")
}

fn json(value: &impl serde::Serialize) -> io::Result<String> {
    Ok(serde_json::to_string(value)?)
}
