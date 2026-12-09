use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use fusion_core::{
    Engine, Language, Query, Settings,
    candidates::page_range,
    dictionary::{
        Dictionary, DictionarySet, Error, Kind,
        format::{HEADER_LEN, SECTION_COUNT},
    },
    prediction::PredictionQuery,
    ranking::RankingOptions,
};

use super::{id, legacy_bigram_fixture, mixed_key};

const SEED: u32 = 0x2026_1207;
const QUERY_BUDGET: Duration = Duration::from_millis(100);

#[test]
fn corrupted_dictionary_queries() {
    exercise(16);
}

#[test]
#[ignore = "extended deterministic dictionary corruption test"]
fn corrupted_dictionary_queries_extended() {
    exercise(3072);
}

fn exercise(flips: usize) {
    let fixtures = super::super::fixtures().unwrap();
    let dictionaries: Vec<_> = fixtures
        .iter()
        .map(|bytes| Dictionary::from_bytes(bytes).unwrap())
        .collect();
    let lexicon = dictionaries
        .iter()
        .find(|view| view.kind() == Kind::Chinese)
        .unwrap();
    let (previous, next) = (
        lexicon.zh_word_id("我们").unwrap().unwrap(),
        lexicon.zh_word_id("的").unwrap().unwrap(),
    );
    let legacy = legacy_bigram_fixture();
    let mut rng = SEED;
    for original in fixtures.iter().chain([&legacy.bytes]) {
        let original_view = Dictionary::from_bytes_verified(original).unwrap();
        let kind = original_view.kind();
        let mut damaged = original.clone();
        let mut stats = Stats::default();
        let mut check = |bytes: &[u8]| {
            let Ok(dictionary) = Dictionary::from_bytes(bytes) else {
                stats.header_errors += 1;
                return;
            };
            let set = DictionarySet::new(
                dictionaries
                    .iter()
                    .copied()
                    .filter(|view| view.kind() != kind)
                    .chain([dictionary]),
            );
            if let Ok(set) = set {
                query_engine(set, &mut stats);
            } else {
                stats.pack_errors += 1;
            }
            stats.read_errors += stats.query("direct lookup", || {
                query_dictionary(dictionary, (previous, next))
            });
        };
        for _ in 0..flips {
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let offset = rng as usize % damaged.len();
            let bit = 1 << (rng >> 24 & 7);
            damaged[offset] ^= bit;
            check(&damaged);
            damaged[offset] ^= bit;
        }
        let mut section_changes = 0;
        for i in 0..SECTION_COUNT * 2 {
            let offset = 24 + i * 4;
            for value in [0, (HEADER_LEN - 1) as u32, u32::MAX] {
                // Some unused sections have a length of zero already.
                if damaged[offset..offset + 4] == value.to_le_bytes() {
                    continue;
                }
                damaged[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                check(&damaged);
                damaged[offset..offset + 4].copy_from_slice(&original[offset..offset + 4]);
                section_changes += 1;
            }
        }
        println!(
            "{kind:?} legacy={} seed={SEED:#010x} flips={flips} section_changes={section_changes} header_errors={} pack_errors={} read_errors={} queries={} max_ms={:.3} ({})",
            original_view.is_legacy_chinese_bigram(),
            stats.header_errors,
            stats.pack_errors,
            stats.read_errors,
            stats.queries,
            stats.slowest.as_secs_f64() * 1000.0,
            stats.slowest_query,
        );
        assert!(stats.header_errors > 0);
        assert!(stats.queries > 0);
    }
}

#[derive(Default)]
struct Stats {
    header_errors: usize,
    pack_errors: usize,
    read_errors: usize,
    queries: usize,
    slowest: Duration,
    slowest_query: &'static str,
}

impl Stats {
    fn query<T>(&mut self, name: &'static str, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = black_box(run());
        let elapsed = start.elapsed();
        assert!(elapsed < QUERY_BUDGET, "{name} took {elapsed:?}");
        self.queries += 1;
        if elapsed > self.slowest {
            self.slowest = elapsed;
            self.slowest_query = name;
        }
        result
    }
}

fn query_engine(set: DictionarySet<'_>, stats: &mut Stats) {
    let mut settings = Settings::default();
    settings.prediction.after_commit = true;
    settings.pinyin.auxiliary.enabled = true;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(set);
    for keys in [
        "nihaoshijie",
        "woxiangquchifan",
        "jintiantianqihenhao",
        "womenyiqiquchifan",
        "zhongguorenminshenghuo",
        "yao[j",
        "zhonghua",
        "chengri",
        "shiberu",
        "computer",
        "arubaito",
    ] {
        stats.query(keys, || {
            engine.candidates(Query {
                keys,
                context_before_cursor: "我们",
                limit: 9,
            })
        });
    }
    stats.query("rank and page Japanese mixed hits", || {
        let result = engine.ranked_candidates(
            Query {
                keys: "chengri",
                context_before_cursor: "",
                limit: usize::MAX,
            },
            RankingOptions {
                forced_language: Some(Language::Japanese),
                ..RankingOptions::default()
            },
        );
        black_box(&result.candidates[page_range(&result.candidates, 1, 3)]);
    });
    for (committed, language) in [
        ("我们", Language::Chinese),
        ("ありがとう", Language::Japanese),
        ("thank", Language::English),
    ] {
        stats.query(committed, || {
            engine.predict(PredictionQuery {
                committed,
                language,
                context_before_cursor: "",
                limit: 9,
                private_input: false,
            })
        });
    }
}

fn query_dictionary(dict: Dictionary<'_>, chinese_pair: (u32, u32)) -> usize {
    match dict.kind() {
        Kind::Chinese => {
            errors(dict.zh_exact(&[id("zhong"), id("guo")]))
                + errors(dict.zh_last_prefix(&[id("zhong")], "g"))
                + errors(dict.zh_initials(&["z", "g"], true))
        }
        Kind::ChineseBigram => usize::from(dict.zh_bigram(chinese_pair.0, chinese_pair.1).is_err()),
        Kind::Japanese => {
            errors(dict.ja_exact("うけたまわる"))
                + errors(dict.ja_prefix("あ"))
                + errors(dict.ja_loose("ほひ"))
        }
        Kind::KanjiMandarin => match dict.kanji_mandarin('承') {
            Ok(Some(ids)) => errors(Ok(ids)),
            Ok(None) => 0,
            Err(_) => 1,
        },
        Kind::Loanwords => {
            errors(dict.loanword_by_kana("コンピューター"))
                + errors(dict.loanword_by_original("arbeit"))
        }
        Kind::English => errors(dict.en_exact("computer")) + errors(dict.en_prefix("comp")),
        Kind::Auxiliary => usize::from(dict.auxiliary_code('钥').is_err()),
        Kind::JapaneseMixed => errors(dict.ja_mixed_exact(&mixed_key("cheng", "り"))),
        Kind::EnglishBigram => errors(dict.bigram_followers("thank")),
        Kind::JapaneseBigram => errors(dict.bigram_followers("ありがとう")),
    }
}

fn errors<T>(hits: Result<impl Iterator<Item = Result<T, Error>>, Error>) -> usize {
    match hits {
        Ok(hits) => hits.filter(Result::is_err).count(),
        Err(_) => 1,
    }
}
