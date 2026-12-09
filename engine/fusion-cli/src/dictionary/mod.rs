use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use fusion_core::dictionary::{Dictionary, Kind};
use serde_json::{Value, json};

mod compile;
mod mixed;
mod tables;
mod web;

pub use web::run as web_dict;

#[cfg(test)]
mod tests;

const HELP: &str = concat!(
    "Usage: fusion-cli build-dict\n\n",
    "Read bundle-eligible TSVs and metadata from FUSION_IME_HOME/build\n",
    "and write the default dictionaries to FUSION_IME_HOME/dict."
);

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    match (args.next(), args.next()) {
        (Some(option), None) if option == "--help" || option == "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        (None, None) => {}
        _ => return Err("invalid build-dict arguments".into()),
    }
    let home =
        env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?;
    build(&PathBuf::from(home))
}

pub fn verify(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let directory = match (args.next(), args.next()) {
        (Some(option), None) if option == "--help" || option == "-h" => {
            println!(
                "Usage: fusion-cli verify-dict [DIRECTORY]\n\nDefaults to FUSION_IME_HOME/dict."
            );
            return Ok(());
        }
        (Some(directory), None) => PathBuf::from(directory),
        (None, None) => PathBuf::from(
            env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?,
        )
        .join("dict"),
        _ => return Err("invalid verify-dict arguments".into()),
    };
    let mut errors = Vec::new();
    let mut verified = 0;
    for kind in Kind::ALL {
        let path = directory.join(kind.file_name());
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if kind.is_optional() && error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                errors.push(path_error(&path, error));
                continue;
            }
        };
        match verify_bytes(&path, kind, &bytes) {
            Ok(_) => {
                println!("Verified {}", path.display());
                verified += 1;
            }
            Err(error) => errors.push(error),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    println!("Verified {verified} dictionaries");
    Ok(())
}

fn verify_bytes<'a>(path: &Path, kind: Kind, bytes: &'a [u8]) -> Result<Dictionary<'a>, String> {
    let dictionary = Dictionary::from_bytes_verified(bytes).map_err(|err| path_error(path, err))?;
    if dictionary.kind() != kind {
        return Err(path_error(path, "incorrect dictionary kind"));
    }
    Ok(dictionary)
}

fn build(home: &Path) -> Result<(), String> {
    let input = home.join("build");
    let output = home.join("dict");
    let mut staged = Staging::new(&output)?;

    let lexicon = match Input::optional(&input, "zh_lexicon_merged.tsv")? {
        Some(merged) => merged,
        None => Input::required(&input, "zh_lexicon.tsv")?,
    };
    let bigrams = Input::required(&input, "zh_bigram.tsv")?;
    let word_model = Input::optional(&input, "zh_bigram_witten_bell.tsv")?;
    for compiled in compile::chinese_with_model(&lexicon, &bigrams, word_model.as_ref())? {
        staged.write(compiled)?;
    }

    let unidic = Input::optional(&input, "loanwords_unidic.tsv")?;
    let wold = Input::optional(&input, "loanwords.tsv")?;
    if unidic.is_none() && wold.is_none() {
        return Err(format!(
            "{}: expected loanwords_unidic.tsv or loanwords.tsv",
            input.display()
        ));
    }
    staged.write(compile::loanwords(unidic.as_ref(), wold.as_ref())?)?;

    let lexicon = Input::required(&input, "ja_lexicon.tsv")?;
    let frequency = Input::optional(&input, "ja_word_freq.tsv")?;
    if frequency.is_none() {
        eprintln!(
            "Warning: {} missing; Japanese ranking falls back to Sudachi cost",
            input.join("ja_word_freq.tsv").display()
        );
    }
    let japanese = compile::JapaneseInput::new(&lexicon, frequency.as_ref())?;
    let kanji = Input::required(&input, "ja_kanji_mandarin.tsv")?;
    let rare = Input::optional(&input, "ja_kanji_mandarin_rare.tsv")?;
    staged.write(compile::japanese(&japanese)?)?;
    staged.write(compile::kanji(&kanji)?)?;
    staged.write(mixed::compile(&japanese, &kanji, rare.as_ref())?)?;

    let english = Input::required(&input, "en_words.tsv")?;
    let names = Input::optional(&input, "en_famous_people.tsv")?;
    staged.write(compile::english(&english, names.as_ref())?)?;
    staged.write(compile::auxiliary(&Input::required(
        &input,
        "radical_aux.tsv",
    )?)?)?;
    for (name, kind) in [
        ("en_bigram.tsv", Kind::EnglishBigram),
        ("ja_bigram.tsv", Kind::JapaneseBigram),
    ] {
        if let Some(bigrams) = Input::optional(&input, name)? {
            staged.write(compile::bigrams(&bigrams, kind)?)?;
        }
    }
    staged.publish(&output)?;
    println!(
        "Wrote {} dictionaries to {}",
        staged.reports.len(),
        output.display()
    );
    Ok(())
}

pub(super) fn fixtures() -> Result<Vec<Vec<u8>>, String> {
    fn fixture(name: &'static str, tsv: &str) -> Input {
        Input {
            name,
            tsv: tsv.into(),
            summary: json!({
                "tsv": name, "bytes": tsv.len(),
                "provenance": {
                    "bundle_ok": true, "source_ids": ["fixture"],
                    "license": {"fixture": "See data/fixtures/NOTICE.md"},
                },
            }),
        }
    }
    macro_rules! input {
        ($name:literal) => {
            fixture(
                concat!($name, ".tsv"),
                include_str!(concat!("../../../../data/fixtures/", $name, ".tsv")),
            )
        };
    }
    let [zh, bigram] = compile::chinese_with_model(
        &input!("zh_lexicon"),
        &input!("zh_bigram"),
        Some(&input!("zh_bigram_witten_bell")),
    )?;
    let lexicon = input!("ja_lexicon");
    let frequency = input!("ja_word_freq");
    let japanese = compile::JapaneseInput::new(&lexicon, Some(&frequency))?;
    let kanji = input!("ja_kanji_mandarin");
    Ok([
        zh,
        bigram,
        compile::japanese(&japanese)?,
        compile::kanji(&kanji)?,
        compile::loanwords(
            Some(&input!("loanwords_unidic")),
            Some(&input!("loanwords")),
        )?,
        compile::english(&input!("en_words"), None)?,
        compile::auxiliary(&input!("radical_aux"))?,
        mixed::compile(&japanese, &kanji, Some(&input!("ja_kanji_mandarin_rare")))?,
        compile::bigrams(&input!("en_bigram"), Kind::EnglishBigram)?,
        compile::bigrams(&input!("ja_bigram"), Kind::JapaneseBigram)?,
    ]
    .into_iter()
    .map(|compiled| compiled.bytes)
    .collect())
}

struct Input {
    name: &'static str,
    tsv: String,
    summary: Value,
}

impl Input {
    fn required(root: &Path, name: &'static str) -> Result<Self, String> {
        Self::optional(root, name)?
            .ok_or_else(|| format!("{}: missing TSV", root.join(name).display()))
    }

    fn optional(root: &Path, name: &'static str) -> Result<Option<Self>, String> {
        let path = root.join(name);
        let tsv = match fs::read_to_string(&path) {
            Ok(tsv) => tsv,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(path_error(&path, err)),
        };
        let meta_path = path.with_extension("meta.json");
        let metadata = fs::read_to_string(&meta_path).map_err(|err| path_error(&meta_path, err))?;
        let metadata: Value =
            serde_json::from_str(&metadata).map_err(|err| path_error(&meta_path, err))?;
        let sources = metadata["source_ids"]
            .as_array()
            .filter(|sources| !sources.is_empty())
            .ok_or_else(|| path_error(&meta_path, "missing source IDs"))?;
        if metadata["bundle_ok"].as_bool() != Some(true) {
            return Err(path_error(
                &meta_path,
                "source is not eligible for the default dictionaries",
            ));
        }
        if sources.iter().any(|id| {
            id.as_str()
                .and_then(|id| metadata["license"].get(id))
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        }) {
            return Err(path_error(
                &meta_path,
                "every source must have a license summary",
            ));
        }

        let summary = json!({"tsv": name, "bytes": tsv.len(), "provenance": metadata});
        Ok(Some(Self { name, tsv, summary }))
    }

    fn rows<'a, const N: usize>(
        &'a self,
        header: [&str; N],
        mut read: impl FnMut([&'a str; N]) -> Result<(), String>,
    ) -> Result<usize, String> {
        let mut lines = self.tsv.lines();
        if !lines.next().is_some_and(|line| line.split('\t').eq(header)) {
            return Err(format!("{}: unexpected TSV header", self.name));
        }
        let mut count = 0;
        for (i, line) in lines.enumerate() {
            let context = |message| format!("{}:{}: {message}", self.name, i + 2);
            let mut columns = line.split('\t');
            let mut fields = [""; N];
            for field in &mut fields {
                *field = columns
                    .next()
                    .ok_or_else(|| context("too few fields".into()))?;
            }
            if columns.next().is_some() {
                return Err(context("too many fields".into()));
            }
            read(fields).map_err(context)?;
            count += 1;
        }
        if self.summary["provenance"]["entry_count"]
            .as_u64()
            .is_some_and(|expected| expected != count as u64)
        {
            return Err(format!(
                "{}: TSV row count differs from metadata",
                self.name
            ));
        }
        Ok(count)
    }
}

struct Staging {
    path: PathBuf,
    reports: Vec<(Kind, String)>,
}

impl Staging {
    fn new(output: &Path) -> Result<Self, String> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(output).map_err(|err| path_error(output, err))?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|err| err.to_string())?
            .as_nanos();
        let mut retries = 7;
        let path = loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = output.join(format!(".build-{}-{timestamp}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && retries > 0 => {
                    retries -= 1;
                }
                Err(error) => return Err(path_error(&path, error)),
            }
        };
        Ok(Self {
            path,
            reports: Vec::new(),
        })
    }

    fn write(&mut self, content: tables::Compiled) -> Result<(), String> {
        let tables::Compiled { kind, bytes } = content;
        let name = kind.file_name();
        let path = self.path.join(name);
        fs::write(&path, bytes).map_err(|err| path_error(&path, err))?;
        let bytes = fs::read(&path).map_err(|err| path_error(&path, err))?;
        let dict = verify_bytes(&path, kind, &bytes)?;
        let report = format!(
            "{name}: {} entries, {} bytes\n  {}",
            dict.entry_count(),
            bytes.len(),
            dict.metadata(),
        );
        self.reports.push((kind, report));
        Ok(())
    }

    fn publish(&self, output: &Path) -> Result<(), String> {
        let lock_path = output.join(".build-lock");
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|err| path_error(&lock_path, err))?;
        lock.try_lock().map_err(|err| path_error(&lock_path, err))?;
        for (kind, report) in &self.reports {
            let destination = output.join(kind.file_name());
            fs::rename(self.path.join(kind.file_name()), &destination)
                .map_err(|err| path_error(&destination, err))?;
            println!("{report}");
        }
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        for kind in Kind::ALL {
            let _ = fs::remove_file(self.path.join(kind.file_name()));
        }
        let _ = fs::remove_dir(&self.path);
    }
}

fn path_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}
