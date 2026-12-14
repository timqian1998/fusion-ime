use std::{process::Command, sync::OnceLock};

use fusion_cli::DictionaryPack;
use fusion_core::{
    CandidateLanes, CandidateSource, Engine, FuzzyPair, InputMode, Language, Query,
    SelectionFeedback, Settings,
    candidates::page_range,
    composition::{Composition, Selection},
    ranking::RankingOptions,
};

fn settings_for_scheme(scheme: &str) -> Settings {
    let mut settings = Settings::default();
    if scheme != "quanpin" {
        settings.input_mode = InputMode::Shuangpin {
            scheme_id: scheme.into(),
        };
    }
    settings
}

fn query(keys: &str, scheme: &str, auxiliary: bool, limit: usize) -> CandidateLanes {
    let mut settings = settings_for_scheme(scheme);
    settings.pinyin.auxiliary.enabled = auxiliary;
    query_with_settings(keys, settings, limit)
}

fn query_with_settings(keys: &str, settings: Settings, limit: usize) -> CandidateLanes {
    fixture_engine(settings).candidate_lanes(Query {
        keys,
        context_before_cursor: "",
        limit,
    })
}

fn fixture_engine(settings: Settings) -> Engine<'static> {
    static PACK: OnceLock<DictionaryPack> = OnceLock::new();
    let pack = PACK.get_or_init(|| DictionaryPack::fixtures().unwrap());
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    engine
}

#[test]
fn next_initial_words_precede_opening_characters_and_corrections() {
    for (scheme, keys, word, character) in [
        ("quanpin", "zhongg", "中国", "中"),
        ("quanpin", "beij", "北京", "北"),
        ("quanpin", "xinh", "信号", "新"),
        ("quanpin", "kaich", "开车", "开"),
        ("quanpin", "fang'a", "方案", "方"),
        ("xiaohe", "wft", "问题", "问"),
        ("xiaohe", "fha", "方案", "方"),
        ("weiruan", "wft", "问题", "问"),
        ("weiruan", "fho", "方案", "方"),
    ] {
        let mut settings = settings_for_scheme(scheme);
        settings.languages.english = false;
        settings.languages.japanese = false;
        let engine = fixture_engine(settings);
        let query = Query {
            keys,
            context_before_cursor: "",
            limit: 9,
        };
        let ranked = engine.candidates(query);
        assert_eq!(ranked[0].text, word, "{scheme}: {keys}");
        assert_eq!(ranked[0].covered_keys, keys.len(), "{scheme}: {keys}");
        assert_eq!(engine.candidate_lanes(query).zh[0].text, word, "{keys}");
        let character = ranked
            .iter()
            .position(|entry| entry.text == character)
            .unwrap();
        assert!(
            ranked[..character]
                .iter()
                .all(|entry| entry.source != CandidateSource::Autocorrect)
        );
    }
}

#[test]
fn next_initial_word_respects_a_confirmed_opening_character_choice() {
    let mut engine = fixture_engine(settings_for_scheme("xiaohe"));
    let query = Query {
        keys: "wft",
        context_before_cursor: "",
        limit: 9,
    };
    let ranked = engine.candidates(query);
    assert_eq!(ranked[0].text, "问题");
    let opening = ranked
        .iter()
        .find(|entry| entry.text == "问")
        .unwrap()
        .clone();
    assert_eq!(opening.covered_keys, 2);
    let mut composition = Composition::default();
    for key in query.keys.chars() {
        composition.push(key);
    }
    assert!(matches!(
        composition.select(opening),
        Some(Selection::Continue)
    ));
    assert_eq!(engine.candidates(query)[0].text, "问题");
    composition.push('i');
    let final_character = engine
        .candidates(Query {
            keys: "ti",
            ..query
        })
        .into_iter()
        .find(|entry| entry.text == "题")
        .unwrap();
    let Some(Selection::Commit(commit)) = composition.select(final_character) else {
        panic!("the last character must commit the composition");
    };
    engine.record_composition(&commit, true);
    assert_eq!(engine.candidates(query)[0].text, "问");
    let forced = engine.candidate_page_with_prefix(
        query.keys,
        "",
        RankingOptions {
            forced_language: Some(Language::Chinese),
            ..RankingOptions::default()
        },
        "",
        0,
    );
    assert_eq!(forced.candidates[0].text, "问");
    engine.record_selection(SelectionFeedback {
        keys: query.keys,
        candidate: &ranked[0],
        allow_learning: true,
    });
    assert_eq!(engine.candidates(query)[0].text, "问题");
}

#[test]
#[ignore = "requires the full production dictionaries under FUSION_IME_HOME/dict"]
fn next_initial_words_in_full_dictionary() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    for (scheme, keys, auxiliary, first, position, word) in [
        ("quanpin", "went", false, "went", 2, "问题"),
        ("quanpin", "dianm", false, "店面", 1, "店面"),
        ("quanpin", "diann", false, "电脑", 1, "电脑"),
        ("quanpin", "womenzaik", false, "我们再看", 1, "我们再看"),
        ("quanpin", "tsunami", false, "津波", 1, "津波"),
        ("xiaohe", "xtx", false, "学习", 1, "学习"),
        ("xiaohe", "key", false, "key", 9, "可以"),
        ("xiaohe", "wfti", false, "问题", 1, "问题"),
        ("xiaohe", "wftk", false, "闻听", 1, "闻听"),
        ("xiaohe", "bwj", true, "钡", 3, "北京"),
        ("xiaohe", "uij", true, "事", 4, "时间"),
    ] {
        let mut settings = settings_for_scheme(scheme);
        settings.pinyin.auxiliary.enabled = auxiliary;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        assert_eq!(ranked.candidates[0].text, first, "{keys}");
        assert_eq!(ranked.candidates[position - 1].text, word, "{keys}");
    }
}

#[test]
#[ignore = "requires the Wikidata supplements under FUSION_IME_HOME/dict"]
fn famous_people_appear_on_the_first_page() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    let mut engine = Engine::new(settings_for_scheme("quanpin"));
    engine.attach_dictionaries(pack.views());
    let page = |keys| {
        engine
            .candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0)
            .candidates
    };
    for (keys, name) in [
        ("wangyibo", "王一博"),
        ("caixukun", "蔡徐坤"),
        ("yangmi", "杨幂"),
        ("baideng", "拜登"),
        ("chuanpu", "川普"),
        ("lusuo", "卢梭"),
        ("rongge", "荣格"),
        ("gongjun", "龚俊"),
        ("liudehua", "刘德华"),
        ("tailesiweifute", "泰勒·斯威夫特"),
        ("liming", "黎明"),
        ("wangyi", "网易"),
        ("weiji", "危机"),
        ("dashu", "大叔"),
        ("jiayi", "加以"),
        ("yuju", "语句"),
    ] {
        assert_eq!(page(keys)[0].text, name, "{keys}");
    }
    for (keys, name) in [
        ("libai", "李白"),
        ("tuling", "图灵"),
        ("xuelai", "雪莱"),
        ("mengtian", "蒙田"),
        ("kimuratakuya", "木村拓哉"),
        ("murakamiharuki", "村上春樹"),
        ("miyazakihayao", "宮崎駿"),
        ("ootanishouhei", "大谷翔平"),
        ("kitanotakeshi", "北野武"),
        ("kawabatayasunari", "川端康成"),
        ("natsumesouseki", "夏目漱石"),
        ("einstein", "Einstein"),
        ("taylorswift", "Taylor Swift"),
    ] {
        assert!(
            page(keys).iter().any(|entry| entry.text == name),
            "{keys}: {name}"
        );
    }
    assert_eq!(page("libai")[0].text, "礼拜");
    // Japanese words can take the rest of the page. An ordinary word still
    // leads a person with practically the same frequency.
    let sushi = engine.ranked_candidates(
        Query {
            keys: "sushi",
            context_before_cursor: "",
            limit: 30,
        },
        RankingOptions::default(),
    );
    let position = |text| {
        let lane = &sushi.lanes.zh;
        lane.iter().position(|entry| entry.text == text).unwrap()
    };
    assert_eq!(position("素食"), 0);
    assert_eq!(position("苏轼"), 1);
    let jinyong = page("jinyong");
    let position = |text| jinyong.iter().position(|entry| entry.text == text).unwrap();
    assert!(position("金庸") < position("金勇"));
    let next = engine.candidate_page_with_prefix("sushi", "", RankingOptions::default(), "", 1);
    let second = page_range(&next.candidates, 1, engine.settings().ranking.page_size);
    assert!(
        next.candidates[second]
            .iter()
            .all(|entry| entry.text != "苏轼")
    );
}

#[test]
#[ignore = "requires the Wikidata supplements under FUSION_IME_HOME/dict"]
fn two_character_names_stay_near_the_top() {
    // Pairs of characters that merely sound alike once pushed these names down.
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    let mut engine = Engine::new(settings_for_scheme("quanpin"));
    engine.attach_dictionaries(pack.views());
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/famous_people.tsv");
    let source = std::fs::read_to_string(source).unwrap();
    let mut total = 0;
    let mut near_top = 0;
    for line in source.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let ["zh", name, reading, sitelinks, ..] = fields.as_slice() else {
            continue;
        };
        if name.chars().count() != 2 || sitelinks.parse::<u32>().unwrap_or(0) < 80 {
            continue;
        }
        let keys = reading.replace(' ', "");
        let lanes = engine.candidate_lanes(Query {
            keys: &keys,
            context_before_cursor: "",
            limit: 9,
        });
        total += 1;
        near_top += usize::from(lanes.zh.iter().take(3).any(|entry| entry.text == *name));
    }
    assert!(total > 200, "{total}");
    assert!(near_top * 100 >= total * 78, "{near_top} of {total}");
}

#[test]
#[ignore = "requires the modern Chinese word supplement under FUSION_IME_HOME/dict"]
fn modern_chinese_words_rank_ahead_of_weak_compositions() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    for (scheme, keys, expected) in [
        ("xiaohe", "xrku", &["炫酷"][..]),
        ("xiaohe", "sihx", &["丝滑", "四化"][..]),
        ("quanpin", "gaojigan", &["高级感"][..]),
    ] {
        let mut settings = settings_for_scheme(scheme);
        settings.fuzzy_pairs = vec![FuzzyPair::EnEng, FuzzyPair::InIng];
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        let page = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        let mut ranks = expected.iter().map(|text| {
            page.candidates
                .iter()
                .position(|candidate| {
                    candidate.language == Language::Chinese && candidate.text == *text
                })
                .unwrap_or_else(|| panic!("{keys}: missing {text} on page 1"))
        });
        let first = ranks.next().unwrap();
        if let Some(second) = ranks.next() {
            assert!(first < second, "{keys}: {first} >= {second}");
        } else {
            assert_eq!(first, 0, "{keys}");
        }
    }
}

#[test]
#[ignore = "requires the modern Chinese word supplement under FUSION_IME_HOME/dict"]
fn listed_words_stay_ahead_of_opening_characters() {
    // Guesses and single characters once pushed these words off the first page.
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    let mut engine = Engine::new(settings_for_scheme("quanpin"));
    engine.attach_dictionaries(pack.views());
    for (keys, expected) in [
        ("xingtu", "醒图"),
        ("xianjiao", "线椒"),
        ("bingxiu", "冰袖"),
        ("ermen", "耳闷"),
        ("lianzuo", "连座"),
        ("guoxi", "果昔"),
        ("fanhong", "反红"),
        ("zhidai", "指代"),
        ("jiamian", "加冕"),
        ("huiyan", "汇演"),
    ] {
        let page = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        assert!(
            page.candidates.iter().any(|entry| entry.text == expected),
            "{keys}: missing {expected} on page 1"
        );
    }

    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut total = 0;
    let mut near_top = 0;
    for name in ["zh_daily_words", "zh_internet_words", "zh_modern_words"] {
        let source = std::fs::read_to_string(data.join(format!("{name}.tsv"))).unwrap();
        for line in source.lines().skip(1) {
            let mut fields = line.split('\t');
            let (Some(word), Some(reading)) = (fields.next(), fields.next()) else {
                continue;
            };
            if word.chars().count() != 2 {
                continue;
            }
            let lanes = engine.candidate_lanes(Query {
                keys: &reading.replace(' ', ""),
                context_before_cursor: "",
                limit: 9,
            });
            total += 1;
            near_top += usize::from(lanes.zh.iter().take(6).any(|entry| entry.text == word));
        }
    }
    assert!(total > 1000, "{total}");
    assert!(near_top * 100 >= total * 95, "{near_top} of {total}");
}

#[test]
fn fuzzy_pinyin_competes_with_exact_words_in_all_three_schemes() {
    use FuzzyPair::*;
    for (keys, group, rank, text) in [
        ("zongguo", ZZh, 0, "中国"),
        ("zidao", ZZh, 0, "知道"),
        ("cifan", CCh, 0, "吃饭"),
        ("sijie", SSh, 0, "世界"),
        ("suohua", SSh, 0, "说话"),
        ("lihao", NL, 0, "你好"),
        ("niulai", NL, 0, "牛奶"),
        ("naoshi", NL, 0, "老师"),
        ("huzhuang", HF, 0, "服装"),
        ("lichang", RL, 1, "日常"),
        ("fanfa", AnAng, 0, "方法"),
        ("zhanghao", AnAng, 1, "账号"),
        ("fenzhong", EnEng, 0, "分钟"),
        ("zhenming", EnEng, 0, "证明"),
        ("xinqi", InIng, 0, "星期"),
        ("minbai", InIng, 0, "明白"),
        ("guangli", UanUang, 0, "管理"),
        ("fuanxin", HF, 0, "欢心"),
    ] {
        let lanes = query_with_settings(
            keys,
            Settings {
                fuzzy_pairs: vec![group],
                ..Settings::default()
            },
            9,
        );
        assert_eq!(lanes.zh[rank].text, text, "{keys}");
        let needs_fuzzy = !matches!(keys, "zhanghao" | "fenzhong");
        assert_eq!(lanes.zh[rank].annotation.is_some(), needs_fuzzy, "{keys}");
    }
    for scheme_id in ["xiaohe", "weiruan"] {
        let lanes = query_with_settings(
            "zsgo",
            Settings {
                input_mode: InputMode::Shuangpin {
                    scheme_id: scheme_id.into(),
                },
                fuzzy_pairs: vec![ZZh],
                ..Settings::default()
            },
            9,
        );
        assert_eq!(lanes.zh[0].text, "中国", "{scheme_id}");
        assert_eq!(lanes.zh[0].annotation.as_deref(), Some("模糊音 z/zh"));
    }
}

#[test]
fn disabled_fuzzy_preserves_exact_candidates_and_partial_selection() {
    for (scheme, keys, auxiliary, expected) in [
        (
            "quanpin",
            "zhongguoren",
            false,
            ["中国人", "中国", "中", "种", "重"],
        ),
        (
            "quanpin",
            "zhongguor",
            false,
            ["中国人", "中国", "中", "种", "重"],
        ),
        ("quanpin", "zg", false, ["中国", "这个", "整个", "中", "种"]),
        ("weiruan", "vsgo", false, ["中国", "中", "种", "重", "钟"]),
        ("xiaohe", "ycj", true, ["钥", "要", "药", "咬", "腰"]),
    ] {
        let candidates = query(keys, scheme, auxiliary, 5).zh;
        assert_eq!(
            candidates
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(candidates.iter().all(|c| c.annotation.is_none()));
    }
}

#[test]
fn required_first_choices_in_each_lane() {
    for (keys, text) in [("zhongguo", "中国"), ("ku", "哭"), ("zg", "中国")] {
        assert_eq!(query(keys, "quanpin", false, 9).zh[0].text, text, "{keys}");
    }
    for (keys, text) in [
        ("taberu", "食べる"),
        ("tsunami", "津波"),
        ("made", "まで"),
        ("tabeta", "食べた"),
        ("chengri", "承り"),
        ("chengru", "承る"),
        ("shiberu", "食べる"),
        ("dumu", "読む"),
        ("shibeta", "食べた"),
        ("dunda", "読んだ"),
    ] {
        assert_eq!(query(keys, "quanpin", false, 9).ja[0].text, text, "{keys}");
    }
    for (keys, text) in [
        ("tsunami", "tsunami"),
        ("comp", "computer"),
        ("Tokyo", "Tokyo"),
        ("xyzxyz", "xyzxyz"),
    ] {
        assert_eq!(query(keys, "quanpin", false, 9).en[0].text, text, "{keys}");
    }
}

#[test]
fn both_shuangpin_schemes_use_mandarin_codes_and_keep_romaji() {
    for scheme in ["xiaohe", "weiruan"] {
        assert_eq!(query("vsgo", scheme, false, 9).zh[0].text, "中国");
        assert_eq!(query("ku", scheme, false, 9).zh[0].text, "哭");
        for (keys, text) in [("igri", "承り"), ("uiberu", "食べる"), ("dumu", "読む")] {
            let lanes = query(keys, scheme, false, 9);
            assert_eq!(lanes.ja[0].text, text, "{scheme} {keys}");
            assert_eq!(lanes.ja[0].source, CandidateSource::MixedReading);
        }
        assert_eq!(query("taberu", scheme, false, 9).ja[0].text, "食べる");
    }
    let lanes = query("ycj", "xiaohe", true, 9);
    assert_eq!(lanes.zh[0].text, "钥");
    let lanes = query("ycj", "xiaohe", false, 9);
    assert_ne!(lanes.zh[0].text, "钥");
}

#[test]
fn kokuji_project_reading_reaches_the_first_page_in_all_schemes() {
    for scheme in ["quanpin", "xiaohe", "weiruan"] {
        let settings = settings_for_scheme(scheme);
        let page_size = settings.ranking.page_size;
        let engine = fixture_engine(settings);
        for (keys, text, source) in [
            ("rumu", "込む", CandidateSource::MixedReading),
            ("yumu", "込む", CandidateSource::MixedReading),
            ("komu", "込む", CandidateSource::Dictionary),
            ("rumi", "込み", CandidateSource::MixedReading),
            ("ruminasai", "込みなさい", CandidateSource::MixedReading),
        ] {
            let ranked =
                engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
            let first_page = page_range(&ranked.candidates, 0, page_size);
            assert!(
                ranked.candidates[first_page].iter().any(|candidate| {
                    candidate.text == text
                        && candidate.language == Language::Japanese
                        && candidate.source == source
                        && candidate.covered_keys == keys.len()
                }),
                "{scheme} {keys}: {:?}",
                ranked.candidates
            );
            assert!(
                ranked
                    .lanes
                    .zh
                    .iter()
                    .all(|candidate| !candidate.text.contains('込'))
            );
        }
    }
}

#[test]
fn japanese_auxiliaries_compose_only_after_compatible_forms() {
    for scheme in ["quanpin", "xiaohe", "weiruan"] {
        for (keys, text, reading, source) in [
            (
                "tabeteiru",
                "食べている",
                "たべている",
                CandidateSource::Dictionary,
            ),
            (
                "tabemasen",
                "食べません",
                "たべません",
                CandidateSource::Dictionary,
            ),
            (
                "dundari",
                "読んだり",
                "よんだり",
                CandidateSource::MixedReading,
            ),
        ] {
            let hits = query(keys, scheme, false, 9).ja;
            assert_eq!(hits[0].text, text, "{scheme} {keys}");
            assert_eq!(hits[0].reading, reading);
            assert_eq!(hits[0].source, source);
            assert_eq!(hits[0].covered_keys, keys.len());
        }
        for (keys, invalid) in [
            ("tabeda", "食べだ"),
            ("yonte", "読んて"),
            ("dundate", "読んだて"),
            ("tabeteirux", "食べている"),
        ] {
            let hits = query(keys, scheme, false, 9).ja;
            assert!(
                hits.iter().all(|hit| hit.text != invalid),
                "{scheme} {keys}"
            );
        }
        let hits = query("tabeta", scheme, false, 9).ja;
        assert_eq!(hits[0].text, "食べた");
        assert_eq!(hits.iter().filter(|hit| hit.text == "食べた").count(), 1);
    }
}

#[test]
#[ignore = "requires the aligned Japanese mixed dictionary under FUSION_IME_HOME/dict"]
fn japanese_compounds_keep_standard_spelling_on_the_first_page() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("set FUSION_IME_HOME for this test");
    let pack = DictionaryPack::load(&std::path::Path::new(&home).join("dict")).unwrap();
    let mut settings = settings_for_scheme("xiaohe");
    settings.fuzzy_pairs = vec![FuzzyPair::EnEng, FuzzyPair::InIng];
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    for (keys, standard, alternate) in [
        ("jmniau", "間に合う", "間にあう"),
        ("iashikomu", "差し込む", "差しこむ"),
        ("ufshikomu", "申し込む", "申しこむ"),
        ("lochitsuku", "落ち着く", "落ちつく"),
        ("siidasu", "思い出す", "思いだす"),
        ("lichiagaru", "立ち上がる", "立ちあがる"),
    ] {
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        assert_eq!(ranked.candidates[0].text, standard, "{keys}");
        assert!(
            ranked.candidates[1..]
                .iter()
                .any(|entry| entry.text == alternate),
            "{keys}"
        );
    }
    for keys in ["ybxtuytsu", "ybltuytsu", "hixtuytsu", "hiltuytsu"] {
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        assert!(
            ranked
                .candidates
                .iter()
                .any(|entry| entry.text == "引っ越す"),
            "{keys}"
        );
    }
}

#[test]
#[ignore = "requires updated full dictionaries under FUSION_IME_HOME/dict"]
fn japanese_spelling_variants_keep_common_inflections() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("set FUSION_IME_HOME for this test");
    let pack = DictionaryPack::load(&std::path::Path::new(&home).join("dict")).unwrap();
    let dicts = pack.views();

    let settings = Settings::default();
    let page_size = settings.ranking.page_size;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(dicts);
    for (keys, first, absent) in [
        ("kaita", "書いた", &["開た"][..]),
        ("takakatta", "高かった", &["高価かった", "高かかった"][..]),
    ] {
        for page in 0..2 {
            let ranked =
                engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", page);
            let range = page_range(&ranked.candidates, page, page_size);
            if page == 0 {
                assert_eq!(ranked.candidates[0].text, first, "{keys}");
            }
            assert!(
                ranked.candidates[range]
                    .iter()
                    .all(|candidate| !absent.contains(&candidate.text.as_str())),
                "{keys} page {}: {:?}",
                page + 1,
                ranked.candidates
            );
        }
    }
    for (keys, text) in [
        ("mitsukereba", "見つければ"),
        ("dekakereba", "出かければ"),
        ("orisaseru", "降りさせる"),
        ("kidukeba", "気づけば"),
        ("moteamashita", "持てあました"),
        ("kakisusumeta", "書きすすめた"),
    ] {
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        let range = page_range(&ranked.candidates, 0, page_size);
        assert!(
            ranked.candidates[range]
                .iter()
                .any(|candidate| candidate.language == Language::Japanese && candidate.text == text),
            "{keys} missing {text} on the first page: {:?}",
            ranked.candidates
        );
    }
    for (keys, text) in [
        ("aketa", "開けた"),
        ("hiraketa", "開けた"),
        ("tabemasu", "食べます"),
        ("moushikomi", "申込"),
        ("uketsuke", "受付"),
        ("mitsuketa", "見つけた"),
        ("mitsukenagara", "見つけながら"),
        ("dekaketa", "出かけた"),
        ("dekakenagara", "出かけながら"),
        ("kiduitara", "気づいたら"),
        ("kiitara", "聴いたら"),
        ("nobottara", "登ったら"),
    ] {
        let hits = engine.candidate_lanes(Query {
            keys,
            context_before_cursor: "",
            limit: page_size,
        });
        assert!(
            hits.ja.iter().any(|hit| hit.text == text),
            "{keys}: {:?}",
            hits.ja
        );
        if keys == "aketa" {
            assert!(
                hits.ja.iter().all(|hit| hit.text != "明た"),
                "{:?}",
                hits.ja
            );
        }
    }
}

#[test]
fn includes_opening_words_and_both_kana_scripts() {
    let lanes = query("zhongguoren", "quanpin", false, 9);
    assert_eq!(lanes.zh[0].text, "中国人");
    assert!(lanes.zh.iter().any(|item| item.text == "中国"));
    assert!(lanes.zh.iter().any(|item| item.text == "中"));
    let lanes = query("zhongguor", "quanpin", false, 9);
    assert_eq!(lanes.zh[0].text, "中国人");
    assert!(lanes.zh.iter().any(|item| item.text == "中国"));
    let lanes = query("tsunami", "quanpin", false, 3);
    assert_eq!(
        lanes
            .ja
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["津波", "つなみ", "ツナミ"]
    );
    let lanes = query("Taberu", "quanpin", false, 1);
    assert_eq!(lanes.en[0].text, "Taberu");
    assert_eq!(lanes.ja[0].text, "食べる");
}

#[test]
fn loanwords_keep_known_language_and_match_long_vowel_spellings() {
    let lanes = query("computer", "quanpin", false, 9);
    assert!(lanes.ja.iter().any(|item| item.text == "コンピューター"));
    for keys in ["konpyuuta", "konpyu-ta-", "konpyuta"] {
        let lanes = query(keys, "quanpin", false, 9);
        assert!(
            lanes.ja.iter().any(|item| item.text == "コンピューター"),
            "{keys}"
        );
        assert!(
            lanes.en.iter().any(|item| item.text == "computer"),
            "{keys}"
        );
    }
    let lanes = query("arubaito", "quanpin", false, 9);
    assert_eq!(lanes.en[0].text, "Arbeit");
    assert_eq!(lanes.en[0].annotation.as_deref(), Some("〔德〕Arbeit"));
    assert_eq!(lanes.ja[0].annotation.as_deref(), Some("〔德〕Arbeit"));
}

#[test]
fn cli_prints_fixture_lanes_in_one_table() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args([
            "candidates",
            "--dict",
            "fixtures",
            "--scheme",
            "xiaohe",
            "--limit",
            "3",
            "igri",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let output = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output
            .lines()
            .next()
            .unwrap()
            .split('|')
            .map(str::trim)
            .collect::<Vec<_>>(),
        ["ZH", "JA", "EN"]
    );
    assert!(output.lines().nth(1).unwrap().contains("承り"));
}
