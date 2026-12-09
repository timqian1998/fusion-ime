//! Measures read-only mappings of dictionaries produced by build-dict.

use std::{
    env,
    fs::OpenOptions,
    hint::black_box,
    io::{self, Write},
    path::PathBuf,
    time::Instant,
};

use fusion_core::{
    dictionary::{Dictionary, Error, Kind},
    pinyin::SyllableId,
};
use memmap2::MmapOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let name = args
        .next()
        .ok_or("supply a dictionary filename from FUSION_IME_HOME/dict")?;
    let kind = Kind::ALL
        .into_iter()
        .find(|kind| kind.file_name() == name)
        .ok_or("unknown dictionary filename")?;
    let sample = args
        .next()
        .is_some_and(|argument| argument == "--sample-memory");
    let home = PathBuf::from(
        env::var_os("FUSION_IME_HOME").ok_or("set FUSION_IME_HOME with scripts/env first")?,
    );
    let path = home.join("dict").join(kind.file_name());

    checkpoint(sample, "baseline")?;
    let start = Instant::now();
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Allow readers and replacement by rename, but disallow opening this file for writes.
        options.share_mode(0x1 | 0x4);
    }
    let file = options.open(path)?;
    // SAFETY: This harness maps generated dictionary files. build-dict publishes
    // by rename, so an existing mapping retains its original, immutable file.
    // Run the measurement with no other writers editing those files in place.
    let mapping = unsafe { MmapOptions::new().map(&file)? };
    println!("open_map_ms {:.4}", start.elapsed().as_secs_f64() * 1000.0);
    checkpoint(sample, "mapped")?;

    let start = Instant::now();
    let dict = Dictionary::from_bytes(&mapping)?;
    println!("validate_ms {:.4}", start.elapsed().as_secs_f64() * 1000.0);
    if dict.kind() != kind {
        return Err("dictionary kind differs from filename".into());
    }
    checkpoint(sample, "validated")?;

    bench(dict, &mapping)?;
    checkpoint(sample, "queried")?;
    Ok(())
}

fn checkpoint(sample: bool, label: &str) -> io::Result<()> {
    if sample {
        println!("memory {label}");
        io::stdout().flush()?;
        io::stdin().read_line(&mut String::new())?;
    }
    Ok(())
}

fn bench(dict: Dictionary<'_>, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    match dict.kind() {
        Kind::Chinese => {
            let zhong = SyllableId::from_spelling("zhong").unwrap();
            let guo = SyllableId::from_spelling("guo").unwrap();
            assert!(
                dict.zh_exact(&[zhong, guo])?
                    .any(|word| word.is_ok_and(|w| w.word == "中国"))
            );
            time("zh_exact", || hits(dict.zh_exact(black_box(&[zhong, guo]))));
            time("zh_last_prefix", || {
                hits(dict.zh_last_prefix(black_box(&[zhong]), black_box("gu")))
            });
            time("zh_initials", || {
                hits(dict.zh_initials(black_box(&["z", "g"]), true))
            });
        }
        Kind::ChineseBigram => {
            // Select a present pair without mapping the lexicon merely to resolve its IDs.
            let rows_offset = u32::from_le_bytes(bytes[48..52].try_into()?) as usize;
            let row = rows_offset + 12 * (dict.entry_count() / 2);
            let pair = bytes.get(row..row + 8).ok_or("no bigram to measure")?;
            let previous = u32::from_le_bytes(pair[..4].try_into()?);
            let next = u32::from_le_bytes(pair[4..].try_into()?);
            assert!(dict.zh_bigram(previous, next)?.is_some());
            time("zh_bigram", || {
                black_box(
                    dict.zh_bigram(black_box(previous), black_box(next))
                        .unwrap(),
                );
            });
        }
        Kind::Japanese => {
            assert!(
                dict.ja_exact("うけたまわる")?
                    .any(|word| word.is_ok_and(|w| w.surface == "承る"))
            );
            time("ja_exact", || {
                hits(dict.ja_exact(black_box("うけたまわる")))
            });
            time("ja_prefix", || {
                hits(dict.ja_prefix(black_box("うけたまわ")))
            });
        }
        Kind::KanjiMandarin => {
            assert!(dict.kanji_mandarin('承')?.is_some());
            time("kanji_mandarin", || {
                for id in dict.kanji_mandarin(black_box('承')).unwrap().unwrap() {
                    black_box(id.unwrap());
                }
            });
        }
        Kind::Loanwords => {
            assert!(
                dict.loanword_by_original("computer")?
                    .any(|word| word.is_ok_and(|w| w.katakana == "コンピューター"))
            );
            time("loanword_loose_key", || {
                hits(dict.loanword_by_loose_key(black_box("こんぴゅた")))
            });
            time("loanword_by_kana", || {
                hits(dict.loanword_by_kana(black_box("コンピューター")))
            });
            time("loanword_by_original", || {
                hits(dict.loanword_by_original(black_box("computer")))
            });
        }
        Kind::English => {
            assert!(dict.en_exact("computer")?.next().transpose()?.is_some());
            time("en_exact", || hits(dict.en_exact(black_box("computer"))));
            time("en_prefix", || hits(dict.en_prefix(black_box("comp"))));
        }
        Kind::Auxiliary => {
            assert_eq!(dict.auxiliary_code('钥')?, Some("J"));
            time("auxiliary_code", || {
                black_box(dict.auxiliary_code(black_box('钥')).unwrap());
            });
        }
        Kind::JapaneseMixed => {
            let cheng = SyllableId::from_spelling("cheng").unwrap();
            let mut key = vec![0];
            key.extend(cheng.raw().to_le_bytes());
            key.extend("り".as_bytes());
            assert!(
                dict.ja_mixed_exact(&key)?
                    .any(|word| word.is_ok_and(|w| w.surface == "承り"))
            );
            time("ja_mixed_exact", || {
                hits(dict.ja_mixed_exact(black_box(&key)))
            });
        }
        Kind::EnglishBigram | Kind::JapaneseBigram => {
            let previous = if dict.kind() == Kind::EnglishBigram {
                "thank"
            } else {
                "ありがとう"
            };
            assert!(
                dict.bigram_followers(previous)?
                    .next()
                    .transpose()?
                    .is_some()
            );
            time("bigram_followers", || {
                hits(dict.bigram_followers(black_box(previous)))
            });
        }
    }
    Ok(())
}

fn hits<T>(result: Result<impl Iterator<Item = Result<T, Error>>, Error>) {
    for item in result.unwrap().take(8) {
        black_box(item.unwrap());
    }
}

fn time(label: &str, mut query: impl FnMut()) {
    const CALLS: u32 = 30_000;
    query();
    let mut batches = [0.0; 7];
    for batch in &mut batches {
        let start = Instant::now();
        for _ in 0..CALLS {
            query();
        }
        *batch = start.elapsed().as_secs_f64() * 1_000_000_000.0 / f64::from(CALLS);
    }
    batches.sort_by(f64::total_cmp);
    println!("{label}_ns {:.1}", batches[batches.len() / 2]);
}
