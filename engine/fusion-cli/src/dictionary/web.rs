//! Prune compiled tables while retaining the desktop file format and source scores.

use std::{ffi::OsString, fs, path::Path};

use fusion_core::dictionary::{Dictionary, Kind, format};
use serde_json::{Value, json};

use super::{
    path_error,
    tables::{Index, Tables, append, size},
    verify_bytes,
};

const MAX_BYTES: usize = 30_000_000;
const MAX_FILE_BYTES: usize = 20_000_000;
const ZH_WORD_MIN_COUNT: u32 = 4;
const ZH_LEGACY_MIN_COUNT: u32 = 8;
const JA_ROWS: usize = 27_000;
const MIXED_ROWS: usize = 28_000;
const EN_ROWS: usize = 45_000;
// Keep common demo readings, including the lower-frequency spelling variants
// and loanword compounds that are displayed in the desktop's first four slots.
const JA_KEEP: &[&str] = &["津波", "津浪", "海嘯", "アルバイト所得", "アルバイト代"];
const MIXED_KEEP: &[&str] = &["咲く", "効く", "承り", "抛る", "繕う"];

pub fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    if matches!(args.as_slice(), [option] if option == "--help" || option == "-h") {
        println!("Usage: fusion-cli web-dict FULL_DIR OUT_DIR");
        return Ok(());
    }
    let [source, destination] = args.as_slice() else {
        return Err("expected FULL_DIR and OUT_DIR".into());
    };
    build(Path::new(source), Path::new(destination))
}

fn build(source: &Path, destination: &Path) -> Result<(), String> {
    // The input files stay untouched even if a caller selects the full pack as output.
    fs::create_dir_all(destination).map_err(|err| path_error(destination, err))?;
    let resolved = |path: &Path| path.canonicalize().map_err(|err| path_error(path, err));
    if resolved(source)? == resolved(destination)? {
        return Err("output directory must differ from the input pack".into());
    }

    let mut output = Vec::new();
    // After-commit prediction uses the optional Japanese/English models. It
    // is disabled by default, so these two files are unnecessary for the web.
    for kind in Kind::ALL.into_iter().filter(|kind| !kind.is_optional()) {
        let path = source.join(kind.file_name());
        let bytes = fs::read(&path).map_err(|err| path_error(&path, err))?;
        let dict = verify_bytes(&path, kind, &bytes)?;
        let sections = Sections::new(&bytes);
        let filtered = match kind {
            Kind::ChineseBigram => sections.chinese_bigram(dict)?,
            Kind::Japanese => sections.japanese()?,
            Kind::JapaneseMixed => sections.mixed()?,
            Kind::English => sections.english()?,
            _ => bytes,
        };
        if filtered.len() > MAX_FILE_BYTES {
            return Err(format!("{} exceeds the 20 MB limit", kind.file_name()));
        }
        output.push((kind, filtered));
    }
    let total: usize = output.iter().map(|(_, bytes)| bytes.len()).sum();
    if total > MAX_BYTES {
        return Err(format!(
            "dictionary pack exceeds the 30 MB limit: {total} bytes"
        ));
    }

    let mut entries = Vec::new();
    for (kind, bytes) in output {
        let path = destination.join(kind.file_name());
        let dict = verify_bytes(&path, kind, &bytes)?;
        fs::write(&path, &bytes).map_err(|err| path_error(&path, err))?;
        entries.push(json!({
            "kind": kind as u16, "file": kind.file_name(),
            "entries": dict.entry_count(), "bytes": bytes.len(),
        }));
    }
    println!("{}", json!(entries));
    Ok(())
}

struct Sections<'a> {
    metadata: &'a [u8],
    pool: &'a [u8],
    keys: &'a [u8],
    rows: &'a [u8],
    alias_keys: &'a [u8],
    alias_rows: &'a [u8],
    aux: &'a [u8],
}

impl<'a> Sections<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        let [metadata, pool, keys, rows, alias_keys, alias_rows, aux] = std::array::from_fn(|i| {
            let offset = word(bytes, 24 + 8 * i) as usize;
            &bytes[offset..offset + word(bytes, 28 + 8 * i) as usize]
        });
        Self {
            metadata,
            pool,
            keys,
            rows,
            alias_keys,
            alias_rows,
            aux,
        }
    }

    fn metadata(&self, statistics: Value) -> Result<Vec<u8>, String> {
        let mut metadata: Value =
            serde_json::from_slice(self.metadata).map_err(|err| err.to_string())?;
        metadata["web_pruning"] = statistics;
        serde_json::to_vec(&metadata).map_err(|err| err.to_string())
    }

    fn value(&self, offset: u32) -> Result<&'a [u8], String> {
        let offset = offset as usize;
        let len = self
            .pool
            .get(offset..offset + 2)
            .ok_or("invalid pool offset")?;
        let len = u16::from_le_bytes(len.try_into().unwrap()) as usize;
        self.pool
            .get(offset + 2..offset + 2 + len)
            .ok_or_else(|| "invalid pool length".into())
    }

    fn groups(
        keys: &'a [u8],
        width: usize,
        row_count: usize,
    ) -> impl Iterator<Item = (&'a [u8], std::ops::Range<usize>)> {
        keys.chunks_exact(width).enumerate().map(move |(i, key)| {
            let start = word(key, 4) as usize;
            let end = keys
                .get((i + 1) * width..(i + 2) * width)
                .map_or(row_count, |next| word(next, 4) as usize);
            (key, start..end)
        })
    }

    fn chinese_bigram(&self, dict: Dictionary<'_>) -> Result<Vec<u8>, String> {
        let mut contexts = Vec::new();
        let mut pairs = Vec::new();
        let mut legacy = Vec::new();
        let crc = dict.vocabulary_crc().expect("Chinese bigram vocabulary");
        let metadata = self.metadata(json!({
            "word_min_count": ZH_WORD_MIN_COUNT, "legacy_min_count": ZH_LEGACY_MIN_COUNT,
        }))?;
        let legacy_source = if dict.is_legacy_chinese_bigram() {
            self.rows
        } else {
            self.alias_rows
        };
        for pair in legacy_source
            .as_chunks::<12>()
            .0
            .iter()
            .filter(|&row| word(row, 8) >= ZH_LEGACY_MIN_COUNT)
        {
            legacy.extend_from_slice(pair);
        }
        if dict.is_legacy_chinese_bigram() {
            return format::encode(
                Kind::ChineseBigram,
                crc,
                [&metadata, &[], &[], &legacy, &[], &[], &[]],
            )
            .map_err(|err| err.to_string());
        }
        for (context, range) in Self::groups(self.keys, 12, self.rows.len() / 8) {
            let start = pairs.len();
            let mut total = 0u32;
            for index in range {
                let row = self
                    .rows
                    .get(index * 8..index * 8 + 8)
                    .ok_or("invalid bigram row")?;
                let count = word(row, 4);
                if count >= ZH_WORD_MIN_COUNT {
                    pairs.extend_from_slice(row);
                    total = total.checked_add(count).ok_or("bigram total exceeds u32")?;
                }
            }
            if total != 0 {
                append(&mut contexts, [word(context, 0), size(start / 8)?, total]);
            }
        }
        // Keep the vocabulary IDs and the unigram distribution intact.
        format::encode_chinese_word_model(
            crc,
            [&metadata, &[], &contexts, &pairs, &[], &legacy, self.aux],
        )
        .map_err(|err| err.to_string())
    }

    fn japanese(&self) -> Result<Vec<u8>, String> {
        let mut tables = Tables::default();
        let mut index = Index::new();
        let mut aliases = Index::new();
        let mut remapped = vec![None; self.rows.len() / 16];
        let kept = keep_rows(
            self.rows.as_chunks::<16>().0,
            JA_ROWS,
            |row| (false, word(row, 12) as i32, (word(row, 8) >> 16) as i16),
            |row| self.is_pinned(row, JA_KEEP),
        )?;

        for (key, range) in Self::groups(self.keys, 8, remapped.len()) {
            for i in range.filter(|&i| kept.get(i).copied().unwrap_or(false)) {
                let row = &self.rows[i * 16..i * 16 + 16];
                let reading = tables.pool.intern(self.value(word(key, 0))?)?;
                let surface = tables.pool.intern(self.value(word(row, 0))?)?;
                let original_lemma = word(row, 4);
                let lemma = if original_lemma == u32::MAX {
                    u32::MAX
                } else {
                    tables.pool.intern(self.value(original_lemma)?)?
                };
                remapped[i] = Some(size(index.0.len())?);
                index.push(reading, [surface, lemma, word(row, 8), word(row, 12)]);
            }
        }
        for (key, range) in Self::groups(self.alias_keys, 8, self.alias_rows.len() / 8) {
            for i in range {
                let row = self
                    .alias_rows
                    .get(i * 8..i * 8 + 8)
                    .ok_or("invalid alias row")?;
                if let Some(&Some(new_id)) = remapped.get(word(row, 4) as usize) {
                    let alias = tables.pool.intern(self.value(word(key, 0))?)?;
                    let reading = tables.pool.intern(self.value(word(row, 0))?)?;
                    aliases.push(alias, [reading, new_id]);
                }
            }
        }
        // Preserve Japanese feature IDs and remap their string offsets.
        for offset in self.aux.as_chunks::<4>().0 {
            append(
                &mut tables.auxiliary,
                [tables.pool.intern(self.value(word(offset, 0))?)?],
            );
        }
        tables.main = index.emit()?;
        tables.secondary = aliases.emit()?;
        self.encode(
            Kind::Japanese,
            tables,
            json!({"frequency_rows": JA_ROWS, "kept_spellings": JA_KEEP}),
        )
    }

    fn mixed(&self) -> Result<Vec<u8>, String> {
        let mut tables = Tables::default();
        let mut index = Index::new();
        let kept = keep_rows(
            self.rows.as_chunks::<16>().0,
            MIXED_ROWS,
            |row| {
                let flags = word(row, 8);
                (flags & (1 << 16) != 0, word(row, 12) as i32, flags as i16)
            },
            |row| self.is_pinned(row, MIXED_KEEP),
        )?;
        for (key, range) in Self::groups(self.keys, 8, kept.len()) {
            for i in range.filter(|&i| kept.get(i).copied().unwrap_or(false)) {
                let row = &self.rows[i * 16..i * 16 + 16];
                let key = tables.pool.intern(self.value(word(key, 0))?)?;
                let surface = tables.pool.intern(self.value(word(row, 0))?)?;
                let reading = tables.pool.intern(self.value(word(row, 4))?)?;
                index.push(key, [surface, reading, word(row, 8), word(row, 12)]);
            }
        }
        tables.main = index.emit()?;
        self.encode(
            Kind::JapaneseMixed,
            tables,
            json!({"frequency_rows": MIXED_ROWS, "kept_spellings": MIXED_KEEP}),
        )
    }

    fn english(&self) -> Result<Vec<u8>, String> {
        let mut rows: Vec<_> = self.keys.as_chunks::<8>().0.iter().enumerate().collect();
        rows.sort_unstable_by_key(|&(i, row)| (std::cmp::Reverse(word(row, 4)), i));
        rows.truncate(EN_ROWS);
        rows.sort_unstable_by_key(|&(i, _)| i);
        let mut tables = Tables::default();
        let mut index = Index::new();
        for (_, row) in rows {
            let key = tables.pool.intern(self.value(word(row, 0))?)?;
            index.push(key, [word(row, 4)]);
        }
        tables.main = index.emit_inline()?;
        self.encode(Kind::English, tables, json!({"frequency_rows": EN_ROWS}))
    }

    fn is_pinned(&self, row: &[u8], spellings: &[&str]) -> Result<bool, String> {
        let surface = self.value(word(row, 0))?;
        Ok(spellings.iter().any(|word| surface == word.as_bytes()))
    }

    fn encode(&self, kind: Kind, tables: Tables, statistics: Value) -> Result<Vec<u8>, String> {
        let metadata = self.metadata(statistics)?;
        Ok(tables.encode(kind, &metadata, false)?.bytes)
    }
}

fn keep_rows(
    rows: &[[u8; 16]],
    limit: usize,
    priority: impl Fn(&[u8]) -> (bool, i32, i16),
    pinned: impl Fn(&[u8]) -> Result<bool, String>,
) -> Result<Vec<bool>, String> {
    let mut kept = vec![false; rows.len()];
    let mut ranking = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        ranking.push((priority(row), i));
        kept[i] = pinned(row)?;
    }
    if ranking.len() > limit {
        ranking.select_nth_unstable(limit);
    }
    for (_, i) in ranking.into_iter().take(limit) {
        kept[i] = true;
    }
    Ok(kept)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
