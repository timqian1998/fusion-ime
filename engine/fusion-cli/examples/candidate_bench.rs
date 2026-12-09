//! Measures a complete three-lane query after loading the full dictionaries.

use std::{env, hint::black_box, path::PathBuf, time::Instant};

use fusion_cli::DictionaryPack;
use fusion_core::{Engine, FuzzyPair, Query, Settings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").ok_or("load scripts/env first")?);
    let pack = DictionaryPack::load(&home.join("dict"))?;
    let fuzzy_pairs = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => Vec::new(),
        [flag] if flag == "--fuzzy" => FuzzyPair::all().collect(),
        _ => return Err("usage: candidate_bench [--fuzzy]".into()),
    };
    println!("Enabled fuzzy pairs: {}", fuzzy_pairs.len());
    let mut engine = Engine::new(Settings {
        fuzzy_pairs,
        ..Settings::default()
    });
    engine.attach_dictionaries(pack.views());
    for keys in [
        "z",
        "zhonghua",
        "yishengyi",
        "zhongguode",
        "zhongguodezhongguode",
        "konpyu-ta-",
        "konnichihakonnichiha",
    ] {
        let query = || {
            black_box(engine.candidates(Query {
                keys: black_box(keys),
                context_before_cursor: "",
                limit: 9,
            }));
        };
        for _ in 0..100 {
            query();
        }
        let mut samples = Vec::with_capacity(1000);
        for _ in 0..1000 {
            let start = Instant::now();
            query();
            samples.push(start.elapsed());
        }
        samples.sort_unstable();
        println!(
            "{} keys {keys}: median {:.2} us, p95 {:.2} us",
            keys.len(),
            samples[500].as_secs_f64() * 1e6,
            samples[949].as_secs_f64() * 1e6
        );
    }
    Ok(())
}
