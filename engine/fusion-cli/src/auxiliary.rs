use std::{env, ffi::OsString, path::PathBuf};

use fusion_cli::DictionaryPack;
use fusion_core::{LanguageOptions, auxiliary, dictionary::DictionarySet};

const HELP: &str = "Usage: fusion-cli import-aux SOURCE DESTINATION [--dict-dir PATH]\nReads a local table. Pass FUSION_IME_HOME/playground/aux_xiaohe.tsv as DESTINATION for the playground. For sound-shape validation, dictionaries default to FUSION_IME_HOME/dict.";

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.collect();
    if args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    let (source, destination, dictionary) = match args.as_slice() {
        [source, destination] => (source, destination, None),
        [source, destination, flag, directory] if flag == "--dict-dir" => {
            (source, destination, Some(PathBuf::from(directory)))
        }
        _ => return Err("expected SOURCE DESTINATION [--dict-dir PATH]".into()),
    };
    let directory = dictionary.or_else(|| {
        env::var_os("FUSION_IME_HOME")
            .map(|home| PathBuf::from(home).join("dict"))
            .filter(|path| path.is_dir())
    });
    let languages = LanguageOptions {
        english: false,
        japanese: false,
    };
    let pack = directory
        .as_deref()
        .map(|path| DictionaryPack::load_with_languages(path, languages))
        .transpose()?;
    let (report, result) = auxiliary::import_with_directory(
        &PathBuf::from(source),
        &PathBuf::from(destination),
        pack.as_ref()
            .map_or_else(DictionarySet::default, DictionaryPack::views),
        directory.as_deref(),
    );
    match result {
        Ok(table) => {
            println!("{report}\n形码条目占用：{} 字节", table.heap_bytes());
            Ok(())
        }
        Err(error) => Err(format!("{error}\n{report}")),
    }
}
