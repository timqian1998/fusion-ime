use std::{env, fs, path::PathBuf};

fn main() {
    const WORDS: &str = "../../data/zh_internet_words.tsv";
    println!("cargo:rerun-if-changed={WORDS}");
    let words = fs::read_to_string(WORDS).expect("read internet word list");
    let mut entries = Vec::new();
    for line in words.lines().skip(1) {
        let fields: Vec<_> = line.split('\t').collect();
        let [key, _, _, category, _, kind, expansion, _] = fields.as_slice() else {
            panic!("expected eight columns in internet word list: {line}");
        };
        if *category == "字母缩写"
            && *kind == "direct"
            && key.len() >= 2
            && key.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && key.bytes().any(|byte| byte.is_ascii_lowercase())
        {
            entries.push((*key, *expansion));
        }
    }
    entries.sort_unstable();
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("abbreviations.rs"), format!("&{entries:?}"))
        .expect("write abbreviation table");
}
