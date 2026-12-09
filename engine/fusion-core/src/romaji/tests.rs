use super::*;

fn one(keys: &str) -> Reading {
    let readings = parse(keys).unwrap();
    let [reading]: [Reading; 1] = readings.try_into().expect("one reading");
    reading
}

#[test]
fn reads_hepburn_kunrei_and_nihon_spellings() {
    for (keys, kana) in [
        ("shichitsufujishiwo", "しちつふじしを"),
        ("sitituhuzisiwo", "しちつふじしを"),
        ("didu", "ぢづ"),
        ("TOKYO", "ときょ"),
    ] {
        let reading = one(keys);
        assert_eq!(reading.hiragana, kana, "{keys}");
        assert_eq!(reading.cost, 0, "{keys}");
        assert!(reading.incomplete.is_none(), "{keys}");
    }
}

#[test]
fn reads_yoon_and_ime_aliases_for_each_row() {
    for (keys, kana) in [
        ("kyagyushoryu", "きゃぎゅしょりゅ"),
        ("syusyoshasho", "しゅしょしゃしょ"),
        ("chatyucyo", "ちゃちゅちょ"),
        ("jajyuzyo", "じゃじゅじょ"),
        ("dyahyubyupyo", "ぢゃひゅびゅぴょ"),
        ("myorya", "みょりゃ"),
    ] {
        assert_eq!(one(keys).hiragana, kana, "{keys}");
    }
    assert!(one("cya").cost > one("cha").cost);
    assert!(one("jya").cost > one("ja").cost);
}

#[test]
fn distinguishes_nonstandard_spellings_from_other_parse_costs() {
    for keys in ["ci", "cika", "nci", "cya"] {
        assert!(one(keys).uses_alias, "{keys}");
    }
    for keys in ["shi", "si", "kan", "konnichiha"] {
        for reading in parse(keys).unwrap() {
            assert!(!reading.uses_alias, "{keys}: {reading:?}");
        }
    }
}

#[test]
fn reads_sokuon_and_aligns_it_separately() {
    for (keys, kana) in [
        ("kka", "っか"),
        ("tte", "って"),
        ("ssa", "っさ"),
        ("matcha", "まっちゃ"),
        ("matchi", "まっち"),
        ("cchi", "っち"),
    ] {
        assert_eq!(one(keys).hiragana, kana, "{keys}");
    }
    let reading = one("matcha");
    assert_eq!(reading.kana_spans, [0..2, 2..3, 3..6, 3..6]);
    let preview = one("tch");
    assert_eq!(preview.hiragana, "っち");
    assert_eq!(preview.kana_spans, [0..1, 1..3]);
    assert_eq!(preview.incomplete, Some(1..3));
}

#[test]
fn reads_explicit_and_implicit_nasals() {
    for (keys, kana) in [
        ("nn", "ん"),
        ("n'", "ん"),
        ("hon'ya", "ほんや"),
        ("kan'i", "かんい"),
        ("kanpai", "かんぱい"),
        ("kannpai", "かんぱい"),
        ("kana", "かな"),
        ("n-", "んー"),
    ] {
        let reading = one(keys);
        assert_eq!(reading.hiragana, kana, "{keys}");
        assert!(reading.incomplete.is_none(), "{keys}");
    }
    let reading = one("kan");
    assert_eq!(reading.hiragana, "かん");
    assert_eq!(reading.kana_spans, [0..2, 2..3]);
    assert_eq!(reading.incomplete, Some(2..3));
    assert!(reading.cost > one("kann").cost);
}

#[test]
fn enumerates_and_aligns_ambiguous_nasals() {
    let [standard, alternative]: [Reading; 2] = parse("konnichiha").unwrap().try_into().unwrap();
    assert_eq!(standard.hiragana, "こんにちは");
    assert_eq!(standard.kana_spans, [0..2, 2..3, 3..5, 5..8, 8..10]);
    assert_eq!(alternative.hiragana, "こんいちは");
    assert_eq!(alternative.kana_spans, [0..2, 2..4, 4..5, 5..8, 8..10]);
    assert!(standard.cost < alternative.cost);

    let [standard, alternative]: [Reading; 2] = parse("kanyuu").unwrap().try_into().unwrap();
    assert_eq!(standard.hiragana, "かにゅう");
    assert_eq!(standard.kana_spans, [0..2, 2..5, 2..5, 5..6]);
    assert_eq!(alternative.hiragana, "かんゆう");
    assert_eq!(alternative.kana_spans, [0..2, 2..3, 3..5, 5..6]);
    assert!(standard.cost < alternative.cost);
    assert_eq!(parse("kanyukanyuu").unwrap().len(), 4);
}

#[test]
fn limits_readings_by_cost_and_preserves_tie_order() {
    let keys = "kanyuukanyuu";
    let readings = parse_with_limit(keys, usize::MAX).unwrap();
    let kana_and_costs: Vec<_> = readings
        .iter()
        .map(|reading| (reading.hiragana.as_str(), reading.cost))
        .collect();
    assert_eq!(
        kana_and_costs,
        [
            ("かにゅうかにゅう", 0),
            ("かにゅうかんゆう", 2),
            ("かんゆうかにゅう", 2),
            ("かんゆうかんゆう", 4),
        ]
    );
    for limit in 0..readings.len() {
        assert_eq!(parse_with_limit(keys, limit).unwrap(), readings[..limit]);
    }
    assert_eq!(parse_with_limit("ka!", 0), parse("ka!"));

    let keys = "kanyuu".repeat(5);
    let expanded = parse_with_limit(&keys, 32).unwrap();
    assert_eq!(expanded.len(), 32);
    assert_eq!(parse(&keys).unwrap(), expanded[..16]);
}

#[test]
fn returns_bounded_readings_for_long_inputs() {
    for (keys, first_reading, expected_readings) in [
        ("kanyuu".repeat(20), "かにゅう".repeat(20), 16),
        ("konnichiha".repeat(20), "こんにちは".repeat(20), 16),
        ("n".repeat(200), "ん".repeat(100), 1),
    ] {
        let readings = parse(&keys).unwrap();
        assert_eq!(readings.len(), expected_readings);
        assert_eq!(readings[0].hiragana, first_reading);
        assert_eq!(readings[0].cost, 0);
        assert_eq!(readings[0].incomplete, None);
    }
}

#[test]
fn reads_x_and_l_small_kana() {
    for keys in ["xaxixuxexoxyaxyuxyoxtuxwa", "lalilulelolyalyulyoltsulwa"] {
        assert_eq!(one(keys).hiragana, "ぁぃぅぇぉゃゅょっゎ", "{keys}");
    }
    assert_eq!(one("xkalkextsultu").hiragana, "ゕゖっっ");
}

#[test]
fn reads_loanword_spelling_families() {
    for (keys, kana) in [
        ("thathithuthetho", "てゃてぃてゅてぇてょ"),
        ("dhadhidhudhedho", "でゃでぃでゅでぇでょ"),
        ("twatwitwutwetwo", "とぁとぃとぅとぇとぉ"),
        ("dwadwidwudwedwo", "どぁどぃどぅどぇどぉ"),
        (
            "fafifufefofyafyufyohwyu",
            "ふぁふぃふふぇふぉふゃふゅふょふゅ",
        ),
        ("vavivuvevovyavyuvyo", "ゔぁゔぃゔゔぇゔぉゔゃゔゅゔょ"),
        ("wiweyeshecheje", "うぃうぇいぇしぇちぇじぇ"),
        ("tsatsitsutsetso", "つぁつぃつつぇつぉ"),
        ("kwakwikwukwekwo", "くぁくぃくぅくぇくぉ"),
        ("gwagwigwugwegwo", "ぐぁぐぃぐぅぐぇぐぉ"),
        ("qaswizwu", "くぁすぃずぅ"),
    ] {
        assert_eq!(one(keys).hiragana, kana, "{keys}");
    }
    assert_eq!(one("thi").kana_spans, [0..3, 0..3]);
}

#[test]
fn reads_medial_and_final_long_marks_with_their_own_spans() {
    let reading = one("ko-hi-");
    assert_eq!(reading.hiragana, "こーひー");
    assert_eq!(reading.kana_spans, [0..2, 2..3, 3..5, 5..6]);
    assert!(reading.incomplete.is_none());
}

#[test]
fn accepts_only_valid_unfinished_suffixes() {
    for (keys, kana, suffix) in [
        ("k", "", 0..1),
        ("kak", "か", 2..3),
        ("kash", "か", 2..4),
        ("sokk", "そっ", 3..4),
        ("sotc", "そ", 2..4),
    ] {
        let reading = one(keys);
        assert_eq!(reading.hiragana, kana, "{keys}");
        assert_eq!(reading.incomplete, Some(suffix), "{keys}");
    }
    assert!(parse("").unwrap().is_empty());
}

#[test]
fn reports_the_unreadable_original_byte_position() {
    for (keys, offset, character) in [
        ("-ka", 0, '-'),
        ("kaqz", 2, 'q'),
        ("KA#ni", 2, '#'),
        ("KAé", 2, 'é'),
        ("ka'na", 2, '\''),
        ("kan!", 3, '!'),
        ("kanpa k", 5, ' '),
        ("konny#", 4, 'y'),
    ] {
        assert_eq!(parse(keys), Err(ParseError { offset, character }), "{keys}");
    }
    let invalid = "kanyuu".repeat(30) + "!";
    assert_eq!(parse(&invalid).unwrap_err().offset, 180);
}

#[test]
fn converts_between_full_width_scripts_in_mixed_text() {
    let hiragana = "あぢゔゃゕゖゐゑゝゞわ\u{3099}を\u{3099}ー・漢ABCｶ";
    let katakana = "アヂヴャヵヶヰヱヽヾヷヺー・漢ABCｶ";
    assert_eq!(hiragana_to_katakana(hiragana), katakana);
    assert_eq!(katakana_to_hiragana(katakana), hiragana);
    assert_eq!(hiragana_to_katakana("カタカナ"), "カタカナ");
    assert_eq!(katakana_to_hiragana("ひらがな"), "ひらがな");
}

#[test]
fn folds_long_vowels_in_loanwords_and_documents_other_mergers() {
    for (dictionary, spellings, expected) in [
        (
            "コンピューター",
            &["konpyuuta", "konpyu-ta-", "konpyuta"][..],
            "こんぴゅた",
        ),
        ("コーヒー", &["koohii", "kouhii", "kohi"], "こひ"),
    ] {
        assert_eq!(loose_key(dictionary), expected);
        for keys in spellings {
            assert_eq!(loose_key(&one(keys).hiragana), expected, "{keys}");
        }
    }
    assert_eq!(loose_key("おばさん"), loose_key("おばあさん"));
    assert_eq!(loose_key("セイ"), loose_key("せえ"));
    assert_eq!(loose_key("ファア"), "ふぁ");
    assert_eq!(loose_key("こい・こうんう・えっえ"), "こい・こんう・えっえ");
    assert_eq!(loose_key("トウキョウ"), loose_key(&loose_key("トウキョウ")));
}

#[test]
#[ignore = "timing benchmark, run with cargo test --release"]
fn benchmark_romaji_conversion() {
    use std::{hint::black_box, time::Instant};

    const SAMPLES: usize = 10_000;
    let single_reading = "sushiryokoutoukyouka";
    let ambiguous = "konnichiha";
    let workloads = [
        (single_reading, 1, 20, 1),
        (single_reading, 2, 40, 1),
        (ambiguous, 2, 20, 4),
        (ambiguous, 4, 40, 16),
        ("kanyuu", 20, 120, 16),
        (ambiguous, 20, 200, 16),
        ("n", 200, 200, 1),
    ];
    for (unit, repeats, length, expected_readings) in workloads {
        let keys = unit.repeat(repeats);
        assert_eq!(keys.len(), length);
        assert_eq!(parse(&keys).unwrap().len(), expected_readings);
        for _ in 0..1_000 {
            black_box(parse(black_box(&keys)).unwrap());
        }
        let mut samples = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let start = Instant::now();
            black_box(parse(black_box(&keys)).unwrap());
            samples.push(start.elapsed().as_nanos());
        }
        samples.sort_unstable();
        println!(
            "{unit} x {repeats}, {length} letters, {expected_readings} readings: median {:.2} us, p95 {:.2} us",
            samples[SAMPLES / 2 - 1] as f64 / 1_000.0,
            samples[SAMPLES * 95 / 100 - 1] as f64 / 1_000.0,
        );
    }
}
