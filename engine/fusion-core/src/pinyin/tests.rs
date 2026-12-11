use std::collections::{BTreeMap, BTreeSet};

use crate::Engine;

use super::*;

type Vectors = BTreeMap<String, BTreeMap<String, Vec<String>>>;

fn vectors() -> Vectors {
    serde_json::from_str(include_str!(
        "../../../../data/fixtures/shuangpin_vectors.json"
    ))
    .unwrap()
}

fn shuangpin_settings(scheme_id: &str) -> Settings {
    Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: scheme_id.into(),
        },
        ..Settings::default()
    }
}

fn has_edge(
    lattice: &Lattice<'_>,
    start: usize,
    end: usize,
    syllable: &str,
    kind: EdgeKind,
) -> bool {
    lattice.edges_from(start).iter().any(|edge| {
        edge.end == end
            && edge.syllable == syllable
            && edge.kind == kind
            && edge.auxiliary.is_none()
    })
}

fn readings(path: &Segmentation<'_>) -> Vec<&'static str> {
    path.edges.iter().map(|edge| edge.syllable).collect()
}

#[test]
fn full_pinyin_preserves_ranked_ambiguity() {
    let engine = Engine::new(Settings::default());
    let lattice = engine.parse_pinyin("xian").unwrap();
    let paths = lattice.top_paths(2);
    assert_eq!(
        paths.iter().map(readings).collect::<Vec<_>>(),
        [vec!["xian"], vec!["xi", "an"]]
    );
    assert_eq!(
        paths.iter().map(|path| path.cost).collect::<Vec<_>>(),
        [0, 0]
    );
    assert!(lattice.top_paths(0).is_empty());
    let lattice = engine.parse_pinyin("fangan").unwrap();
    let paths = lattice.top_paths(2);
    let readings = paths.iter().map(readings).collect::<Vec<_>>();
    assert!(readings.contains(&vec!["fang", "an"]));
    assert!(readings.contains(&vec!["fan", "gan"]));
    assert!(paths.iter().all(|path| path.cost == 0));
}

#[test]
fn apostrophes_force_boundaries_and_keep_original_offsets() {
    let engine = Engine::new(Settings::default());
    let lattice = engine.parse_pinyin("xi'an").unwrap();
    let paths = lattice.top_paths(20);
    assert_eq!(paths.len(), 1);
    assert_eq!(readings(&paths[0]), ["xi", "an"]);
    assert_eq!((paths[0].edges[0].start, paths[0].edges[0].end), (0, 2));
    assert_eq!(lattice.next_offset(&paths[0].edges[0]), 3);
    assert_eq!((paths[0].edges[1].start, paths[0].edges[1].end), (3, 5));
    assert_eq!(
        readings(&engine.parse_pinyin("xi'").unwrap().top_paths(1)[0]),
        ["xi"]
    );
    for keys in ["'xi", "xi''an", "'", "", "你", "!"] {
        assert!(
            engine.parse_pinyin(keys).unwrap().top_paths(5).is_empty(),
            "{keys:?}"
        );
    }
    let lattice = engine.parse_pinyin("xi'zhon").unwrap();
    assert!(has_edge(&lattice, 3, 7, "zhong", EdgeKind::Incomplete));
    let lattice = engine.parse_pinyin("zhon'an").unwrap();
    assert!(!has_edge(&lattice, 0, 4, "zhong", EdgeKind::Incomplete));
}

#[test]
fn next_initial_requires_full_leading_syllables() {
    for (settings, keys, tail, expected) in [
        (Settings::default(), "kaich", 3, ["kai", "che"]),
        (Settings::default(), "fang'a", 5, ["fang", "an"]),
        (shuangpin_settings("xiaohe"), "fha", 2, ["fang", "an"]),
        (shuangpin_settings("weiruan"), "fho", 2, ["fang", "an"]),
    ] {
        let lattice = parse(keys, &settings).unwrap();
        let (restricted, offset) = lattice.with_next_initial(true).unwrap();
        assert_eq!(offset, tail, "{keys}");
        assert!(
            restricted
                .top_paths(128)
                .iter()
                .any(|path| readings(path) == expected),
            "{keys}"
        );
    }
    for keys in ["bj", "t", "zhon", "tsunami"] {
        let lattice = parse(keys, &Settings::default()).unwrap();
        assert!(lattice.with_next_initial(true).is_none(), "{keys}");
    }
}

#[test]
fn full_pinyin_supports_initials_prefixes_and_v() {
    let mut engine = Engine::new(Settings::default());
    for (typed, retroflex) in [("z", "zh"), ("c", "ch"), ("s", "sh")] {
        let keys = format!("{typed}g");
        let lattice = engine.parse_pinyin(&keys).unwrap();
        assert!(has_edge(&lattice, 0, 1, typed, EdgeKind::Initial));
        assert!(has_edge(&lattice, 0, 1, retroflex, EdgeKind::Initial));
        assert!(has_edge(&lattice, 1, 2, "g", EdgeKind::Initial));
        let keys = format!("{retroflex}g");
        assert!(has_edge(
            &engine.parse_pinyin(&keys).unwrap(),
            0,
            2,
            retroflex,
            EdgeKind::Initial
        ));
    }

    let mut settings = Settings::default();
    settings.pinyin.expand_retroflex_initials = false;
    engine.update_settings(settings);
    let lattice = engine.parse_pinyin("zg").unwrap();
    assert!(!has_edge(&lattice, 0, 1, "zh", EdgeKind::Initial));

    let lattice = engine.parse_pinyin("zhon").unwrap();
    assert!(has_edge(&lattice, 0, 4, "zhong", EdgeKind::Incomplete));
    for keys in ["lv", "lve", "nv", "nve"] {
        assert!(has_edge(
            &engine.parse_pinyin(keys).unwrap(),
            0,
            keys.len(),
            keys,
            EdgeKind::Exact
        ));
    }
}

#[test]
fn full_pinyin_lue_and_nue_share_the_canonical_readings() {
    let engine = Engine::new(Settings::default());
    for (keys, canonical, split) in [("lue", "lve", "lu"), ("nue", "nve", "nu")] {
        let lattice = engine.parse_pinyin(keys).unwrap();
        assert_eq!(readings(&lattice.top_paths(1)[0]), [canonical]);
        assert!(has_edge(&lattice, 0, 2, split, EdgeKind::Exact));
        assert!(has_edge(&lattice, 2, 3, "e", EdgeKind::Exact));
    }
    let invalid = engine.parse_pinyin("lvan").unwrap();
    assert!(invalid.edges_from(0).iter().all(|edge| edge.end < 4));
    for keys in ["luan", "juan", "quan", "xuan", "yuan"] {
        let lattice = engine.parse_pinyin(keys).unwrap();
        assert_eq!(readings(&lattice.top_paths(1)[0]), [keys]);
    }

    let double = Engine::new(shuangpin_settings("xiaohe"));
    let lattice = double.parse_pinyin("lue").unwrap();
    assert!(!has_edge(&lattice, 0, 3, "lve", EdgeKind::Exact));
}

#[test]
fn all_shuangpin_schemes_match_every_generated_vector() {
    let vectors = vectors();
    assert_eq!(vectors.len(), 18);
    assert_eq!(data::schemes().len(), 18);
    let mut code_count = 0;
    for scheme in data::schemes() {
        let engine = Engine::new(shuangpin_settings(scheme.id));
        let syllables = &vectors[scheme.id];
        assert_eq!(syllables.len(), 410);
        let mut by_code = BTreeMap::<&str, BTreeSet<&str>>::new();
        let mut missing = Vec::new();
        for (syllable, codes) in syllables {
            if codes.is_empty() {
                missing.push(syllable.as_str());
            }
            for code in codes {
                by_code.entry(code).or_default().insert(syllable);
                code_count += 1;
            }
        }
        if scheme.id == "yage" {
            assert_eq!(
                missing,
                [
                    "a", "ai", "an", "ang", "ao", "e", "ei", "en", "eng", "er", "o", "ou"
                ]
            );
        } else {
            assert!(missing.is_empty(), "{}: {missing:?}", scheme.id);
        }

        assert_eq!(scheme.index().exact.len(), by_code.len(), "{}", scheme.id);
        for (code, expected) in by_code {
            let lattice = engine.parse_pinyin(code).unwrap();
            let actual: BTreeSet<_> = lattice
                .edges_from(0)
                .iter()
                .filter(|edge| edge.end == code.len() && edge.kind == EdgeKind::Exact)
                .map(|edge| edge.syllable)
                .collect();
            assert_eq!(actual, expected, "{}: {code}", scheme.id);
        }
    }
    assert!(code_count > 18 * 410); // Includes alternate spellings in addition to primary codes.
}

#[test]
fn xiaohe_and_weiruan_cover_focus_keys_and_collisions() {
    for (scheme, cases) in [
        (
            "xiaohe",
            [
                ("aa", "a"),
                ("ai", "ai"),
                ("ad", "ai"),
                ("er", "er"),
                ("ah", "ang"),
                ("jv", "ju"),
                ("lt", "lve"),
            ],
        ),
        (
            "weiruan",
            [
                ("oa", "a"),
                ("ol", "ai"),
                ("ob", "ou"),
                ("or", "er"),
                ("b;", "bing"),
                ("jy", "ju"),
                ("lt", "lve"),
            ],
        ),
    ] {
        let engine = Engine::new(shuangpin_settings(scheme));
        for (code, syllable) in cases {
            assert!(
                has_edge(
                    &engine.parse_pinyin(code).unwrap(),
                    0,
                    2,
                    syllable,
                    EdgeKind::Exact
                ),
                "{scheme}: {code}"
            );
        }
        let lattice = engine.parse_pinyin("lo").unwrap();
        assert_eq!(
            lattice
                .top_paths(2)
                .iter()
                .map(readings)
                .collect::<Vec<_>>(),
            [vec!["luo"], vec!["lo"]]
        );
        let lattice = engine.parse_pinyin("loj").unwrap();
        assert!(has_edge(&lattice, 2, 3, "jia", EdgeKind::Incomplete));
        assert!(!has_edge(&lattice, 2, 3, "jia", EdgeKind::Exact));
    }

    let engine = Engine::new(shuangpin_settings("weiruan"));
    assert!(engine.parse_pinyin(";").unwrap().top_paths(5).is_empty());
    assert!(has_edge(
        &engine.parse_pinyin("o").unwrap(),
        0,
        1,
        "ai",
        EdgeKind::Incomplete
    ));
    assert!(matches!(
        Engine::new(shuangpin_settings("unknown")).parse_pinyin("lo"),
        Err(ParseError::UnknownScheme(_))
    ));
}

#[test]
fn all_fuzzy_switches_work_independently_in_both_directions_and_modes() {
    let pairs = [
        ("z-zh", "za", "zha"),
        ("c-ch", "ca", "cha"),
        ("s-sh", "sa", "sha"),
        ("n-l", "ni", "li"),
        ("h-f", "han", "fan"),
        ("r-l", "rou", "lou"),
        ("an-ang", "ban", "bang"),
        ("en-eng", "ben", "beng"),
        ("in-ing", "bin", "bing"),
        ("ian-iang", "lian", "liang"),
        ("uan-uang", "guan", "guang"),
        ("fa-hua", "fa", "hua"),
        ("fan-huan", "fan", "huan"),
        ("fang-huang", "fang", "huang"),
        ("fei-hui", "fei", "hui"),
        ("fen-hun", "fen", "hun"),
        ("feng-hong", "feng", "hong"),
        ("fo-huo", "fo", "huo"),
        ("fu-hu", "fu", "hu"),
    ];
    let vectors = vectors();
    for scheme in ["quanpin", "xiaohe", "weiruan"] {
        for (name, left, right) in pairs {
            let pair = FuzzyPair::from_name(name).unwrap();
            for (typed, fuzzy) in [(left, right), (right, left)] {
                let keys = if scheme == "quanpin" {
                    typed
                } else {
                    &vectors[scheme][typed][0]
                };
                let mut settings = if scheme == "quanpin" {
                    Settings::default()
                } else {
                    shuangpin_settings(scheme)
                };
                let mut engine = Engine::new(settings);
                let lattice = engine.parse_pinyin(keys).unwrap();
                assert!(!has_edge(&lattice, 0, keys.len(), fuzzy, EdgeKind::Fuzzy));
                settings = if scheme == "quanpin" {
                    Settings::default()
                } else {
                    shuangpin_settings(scheme)
                };
                settings.fuzzy_pairs.push(pair);
                engine.update_settings(settings);
                let lattice = engine.parse_pinyin(keys).unwrap();
                assert!(has_edge(&lattice, 0, keys.len(), typed, EdgeKind::Exact));
                assert!(
                    has_edge(&lattice, 0, keys.len(), fuzzy, EdgeKind::Fuzzy),
                    "{scheme}: {name} {keys} -> {fuzzy}"
                );
            }
        }
    }
}

#[test]
fn fuzzy_edges_are_ranked_and_only_expand_to_valid_syllables() {
    let engine = Engine::new(Settings {
        fuzzy_pairs: vec![
            FuzzyPair::ZZh,
            FuzzyPair::AnAng,
            FuzzyPair::RL,
            FuzzyPair::NL,
        ],
        ..Settings::default()
    });
    let lattice = engine.parse_pinyin("zan").unwrap();
    for fuzzy in ["zhan", "zang", "zhang"] {
        assert!(has_edge(&lattice, 0, 3, fuzzy, EdgeKind::Fuzzy));
    }
    let paths = lattice.top_paths(12);
    assert_eq!(readings(&paths[0]), ["zan"]);
    assert!(
        paths[1..4]
            .iter()
            .all(|path| path.edges[0].kind == EdgeKind::Fuzzy)
    );
    assert!(paths.windows(2).all(|pair| pair[0].cost <= pair[1].cost));
    let lattice = engine.parse_pinyin("na").unwrap();
    assert!(!has_edge(&lattice, 0, 2, "ra", EdgeKind::Fuzzy));
    let lattice = engine.parse_pinyin("nou").unwrap();
    assert!(!has_edge(&lattice, 0, 3, "rou", EdgeKind::Fuzzy));
}

#[test]
fn shuangpin_auxiliary_keeps_the_phonetic_alternatives() {
    let mut settings = shuangpin_settings("xiaohe");
    for enabled in [false, true] {
        settings.pinyin.auxiliary.enabled = enabled;
        let engine = Engine::new(settings);
        for (keys, suffix, next_reading, next_kind) in [
            ("ycj", "j", "jia", EdgeKind::Incomplete),
            ("ycjn", "jn", "jiao", EdgeKind::Exact),
        ] {
            let lattice = engine.parse_pinyin(keys).unwrap();
            assert!(has_edge(&lattice, 0, 2, "yao", EdgeKind::Exact));
            assert!(has_edge(&lattice, 2, keys.len(), next_reading, next_kind));
            let paths = lattice.top_paths(100);
            assert!(
                paths
                    .iter()
                    .any(|path| readings(path) == ["yao", next_reading])
            );
            assert_eq!(
                paths.iter().any(|path| path.edges.len() == 1
                    && path.edges[0].syllable == "yao"
                    && path.edges[0].auxiliary
                        == Some(AuxiliaryCode {
                            phonetic_end: 2,
                            keys: suffix
                        })),
                enabled
            );
        }
        settings = shuangpin_settings("xiaohe");
    }
}

#[test]
fn full_pinyin_auxiliary_requires_a_free_guide_and_complete_reading() {
    let mut settings = Settings::default();
    assert!(!settings.pinyin.auxiliary.enabled);
    assert_eq!(settings.pinyin.auxiliary.guide, '[');
    assert!(
        Engine::new(Settings::default())
            .parse_pinyin("yao[j")
            .unwrap()
            .top_paths(5)
            .is_empty()
    );
    settings.pinyin.auxiliary.enabled = true;
    let mut engine = Engine::new(settings);
    for invalid in ["yaoj", "yao[", "yao[jkl", "yao[;", "yao[ji["] {
        let paths = engine.parse_pinyin(invalid).unwrap().top_paths(100);
        assert!(
            paths
                .iter()
                .flat_map(|path| &path.edges)
                .all(|edge| edge.auxiliary.is_none()),
            "{invalid}"
        );
    }
    let lattice = engine.parse_pinyin("yao[j").unwrap();
    assert_eq!(readings(&lattice.top_paths(1)[0]), ["yao"]);
    assert_eq!(
        lattice.top_paths(1)[0].edges[0].auxiliary,
        Some(AuxiliaryCode {
            phonetic_end: 3,
            keys: "j"
        })
    );
    let lattice = engine.parse_pinyin("niyao[jk").unwrap();
    let best = &lattice.top_paths(1)[0];
    assert_eq!(readings(best), ["ni", "yao"]);
    assert_eq!(
        best.edges[1].auxiliary,
        Some(AuxiliaryCode {
            phonetic_end: 5,
            keys: "jk"
        })
    );

    let mut settings = Settings::default();
    settings.pinyin.auxiliary = AuxiliaryOptions {
        enabled: true,
        guide: ']',
        ..AuxiliaryOptions::default()
    };
    engine.update_settings(settings);
    assert_eq!(
        engine.parse_pinyin("yao]j").unwrap().top_paths(1)[0].edges[0]
            .auxiliary
            .unwrap()
            .keys,
        "j"
    );
    for (mode, guide) in [
        (InputMode::FullPinyin, 'a'),
        (InputMode::FullPinyin, '\''),
        (shuangpin_settings("weiruan").input_mode, ';'),
    ] {
        let settings = Settings {
            input_mode: mode,
            pinyin: PinyinOptions {
                auxiliary: AuxiliaryOptions {
                    enabled: true,
                    guide,
                    ..AuxiliaryOptions::default()
                },
                ..PinyinOptions::default()
            },
            ..Settings::default()
        };
        assert!(
            matches!(Engine::new(settings).parse_pinyin("yao"), Err(ParseError::InvalidAuxiliaryGuide(key)) if key == guide)
        );
    }
}

#[test]
#[ignore = "timing benchmark, run with cargo test --release"]
fn benchmark_keystroke_path() {
    use std::{hint::black_box, time::Instant};

    for (scheme, settings, short) in [
        ("quanpin", Settings::default(), "zhongguorenminfangan"),
        (
            "xiaohe",
            shuangpin_settings("xiaohe"),
            "vsgorfmbfhanlvlorfnn",
        ),
        (
            "weiruan",
            shuangpin_settings("weiruan"),
            "vsgorfmnfhojlylorfnc",
        ),
    ] {
        let engine = Engine::new(settings);
        assert_eq!(short.len(), 20);
        for keys in [short.to_owned(), short.repeat(2)] {
            let paths = engine.parse_pinyin(&keys).unwrap().top_paths(10);
            assert_eq!(paths[0].cost, 0);
            for _ in 0..1_000 {
                black_box(engine.parse_pinyin(black_box(&keys)).unwrap().top_paths(10));
            }
            let mut samples = Vec::with_capacity(10_000);
            for _ in 0..10_000 {
                let start = Instant::now();
                black_box(engine.parse_pinyin(black_box(&keys)).unwrap().top_paths(10));
                samples.push(start.elapsed().as_nanos());
            }
            samples.sort_unstable();
            println!(
                "{scheme} {} keys: median {:.2} us, p95 {:.2} us",
                keys.len(),
                samples[4_999] as f64 / 1_000.0,
                samples[9_499] as f64 / 1_000.0
            );
        }
    }
}
