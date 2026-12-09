use std::ffi::OsString;

use fusion_core::romaji::{hiragana_to_katakana, loose_key, parse};

const HELP: &str = "Usage: fusion-cli romaji KEYS\n\n  -h, --help        Print help";

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let keys = args
        .next()
        .ok_or("missing key string")?
        .into_string()
        .map_err(|_| "invalid UTF-8 argument")?;
    if args.next().is_some() {
        return Err("expected one key string".into());
    }
    if keys == "--help" || keys == "-h" {
        println!("{HELP}");
        return Ok(());
    }

    let readings = parse(&keys).map_err(|error| error.to_string())?;
    if readings.is_empty() {
        println!("No reading.");
    }
    for (index, reading) in readings.iter().enumerate() {
        println!(
            "{}. cost={} hiragana={} katakana={} loose={}",
            index + 1,
            reading.cost,
            reading.hiragana,
            hiragana_to_katakana(&reading.hiragana),
            loose_key(&reading.hiragana),
        );
        print!("   spans={:?}", reading.kana_spans);
        if let Some(suffix) = &reading.incomplete {
            print!(" incomplete={suffix:?}");
        }
        println!();
    }
    Ok(())
}
