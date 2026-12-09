use std::{fmt::Write as _, path::PathBuf, time::SystemTime};

use crate::dictionary::format;
use crate::pinyin::SyllableId;

use super::*;

fn characters() -> impl Iterator<Item = char> {
    ('一'..).take(MIN_CHARACTERS)
}

fn readings() -> Vec<u8> {
    let mut pool = 4u16.to_le_bytes().to_vec();
    for spelling in ["yue", "yao"] {
        pool.extend(
            SyllableId::from_spelling(spelling)
                .unwrap()
                .raw()
                .to_le_bytes(),
        );
    }
    let mut index = Vec::new();
    for character in characters() {
        index.extend(u32::try_from(pool.len()).unwrap().to_le_bytes());
        index.extend(0u32.to_le_bytes());
        pool.extend(3u16.to_le_bytes());
        pool.extend(character.encode_utf8(&mut [0; 4]).as_bytes());
    }
    format::encode(
        Kind::KanjiMandarin,
        0,
        [b"{}", &pool, &index, &[], &[], &[], &[]],
    )
    .unwrap()
}

fn sound_shape() -> String {
    let mut text = String::from("# Synthetic input\n");
    for (index, c) in characters().enumerate() {
        match index % 4 {
            0 => writeln!(text, "{c}\tycj").unwrap(),
            1 => writeln!(text, "ytJK {c}").unwrap(),
            2 => writeln!(text, "{c}=ycjk").unwrap(),
            _ => writeln!(text, "ycjk,{c}").unwrap(),
        }
    }
    text
}

#[test]
fn recognizes_content_and_counts_each_skipped_reason() {
    let binary = readings();
    let dictionaries = DictionarySet::new([Dictionary::from_bytes(&binary).unwrap()]).unwrap();
    let mut tsv = String::from("汉字\t形码\n");
    let mut rime = String::from("# Rime dictionary\n---\nname: synthetic\n...\n");
    let mut short_rime = String::from("---\nmetadata: |\n  字 ab\n...\n");
    for c in characters() {
        writeln!(tsv, "{c}\tJK").unwrap();
        writeln!(rime, "{c}\tycjk\t20").unwrap();
        writeln!(short_rime, "{c}\tjk\t50").unwrap();
    }
    tsv.push_str("一起\tjk\n一\tj\n一\tjk\n一\t3\n");
    rime.push_str("一起\tycjk\t99\n");
    let mut sound = sound_shape();
    sound.push_str("一起 ycjk\n一 yxjk\n一 yc3\n");
    for (input, expected_format, ignored, mismatches, malformed, entries) in [
        (tsv, Format::TwoColumn, 1, 0, 1, 2001),
        (sound, Format::SoundShape, 1, 1, 1, 2000),
        (rime, Format::Rime, 4, 0, 0, 2000),
    ] {
        let mut report = ImportReport::default();
        let table = parse(&input, dictionaries, None, &mut report).unwrap();
        assert_eq!(report.format, expected_format);
        assert_eq!(report.characters, 2000);
        assert_eq!(
            report.skipped,
            Skipped {
                ignored,
                malformed,
                multi_character: 1,
                reading_mismatch: mismatches,
            }
        );
        assert_eq!(report.first_issue.as_ref().unwrap().0, ignored + 2001);
        assert!(report.first_issue.as_ref().unwrap().1.contains("一起"));
        assert!(table.matches('一', "J"));
        assert_eq!(
            table.matches('一', "jk"),
            expected_format != Format::SoundShape
        );
        assert!(!table.matches('一', "ja"));
        assert_eq!(table.heap_bytes(), entries * 8);
    }
    let mut report = ImportReport::default();
    assert!(
        parse(&short_rime, dictionaries, None, &mut report)
            .unwrap()
            .matches('一', "jk")
    );
    assert_eq!(
        (report.format, report.skipped.ignored, report.phonetic_rows),
        (Format::Rime, 4, 0)
    );
    let missing_end = short_rime.replacen("...\n", "", 1);
    let mut report = ImportReport::default();
    assert!(matches!(
        parse(&missing_end, dictionaries, None, &mut report),
        Err(ImportError::NotXiaohe)
    ));
    assert_eq!(report.first_issue.unwrap().0, 1);
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fusion-aux-{}-{stamp}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn decodes_supported_encodings_and_keeps_old_table_on_rejection() {
    let scratch = Scratch::new();
    let input = scratch.0.join("source.bin");
    let output = scratch.0.join("nested/aux_xiaohe.tsv");
    let mut normalized = String::new();
    for c in characters().chain(['𠀀']) {
        writeln!(normalized, "{c}\tjk").unwrap();
    }
    let mut gb = GB18030.new_encoder();
    let mut gb_bytes = Vec::with_capacity(normalized.len() * 2);
    let (status, used, errors) = gb.encode_from_utf8_to_vec(&normalized, &mut gb_bytes, true);
    assert_eq!(status, encoding_rs::CoderResult::InputEmpty);
    assert_eq!(used, normalized.len());
    assert!(!errors);
    let utf16 = |le| {
        let mut bytes = if le {
            vec![0xff, 0xfe]
        } else {
            vec![0xfe, 0xff]
        };
        for unit in normalized.encode_utf16() {
            bytes.extend(if le {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        bytes
    };
    for bytes in [
        normalized.as_bytes().to_vec(),
        [b"\xef\xbb\xbf", normalized.as_bytes()].concat(),
        utf16(true),
        utf16(false),
        gb_bytes,
    ] {
        fs::write(&input, bytes).unwrap();
        let (report, result) = import(&input, &output, DictionarySet::default());
        assert_eq!(report.format, Format::TwoColumn);
        assert_eq!(report.characters, 2001);
        assert!(result.unwrap().matches('𠀀', "jk"));
        assert_eq!(fs::read_to_string(&output).unwrap(), normalized);
        assert!(Table::load(&output).unwrap().matches('𠀀', "j"));
    }

    fs::write(&input, "一\tjk\n".repeat(2000)).unwrap();
    let (report, result) = import(&input, &output, DictionarySet::default());
    assert_eq!(report.characters, 1);
    assert!(matches!(result, Err(ImportError::NotXiaohe)));
    assert_eq!(fs::read_to_string(&output).unwrap(), normalized);
    fs::write(&input, [0xff, 0xfe, 0x00, 0xd8]).unwrap();
    assert!(matches!(
        import(&input, &output, DictionarySet::default()).1,
        Err(ImportError::Encoding)
    ));
    assert_eq!(fs::read_to_string(&output).unwrap(), normalized);

    let binary = readings();
    let dictionaries = DictionarySet::new([Dictionary::from_bytes(&binary).unwrap()]).unwrap();
    let mut low_match = sound_shape();
    low_match.push_str(&"一 yxjk\n".repeat(223));
    fs::write(&input, low_match).unwrap();
    let (report, result) = import(&input, &output, dictionaries);
    assert_eq!(
        (
            report.characters,
            report.phonetic_matches,
            report.phonetic_rows
        ),
        (2000, 2000, 2223)
    );
    assert!(matches!(result, Err(ImportError::NotXiaohe)));
    assert_eq!(fs::read_to_string(&output).unwrap(), normalized);
    assert_eq!(fs::read_dir(output.parent().unwrap()).unwrap().count(), 1);

    let exact = sound_shape() + &"一 ycja\n".repeat(7) + &"一 yxjk\n".repeat(223);
    fs::write(&input, exact).unwrap();
    let (report, result) = import(&input, &output, dictionaries);
    assert_eq!(report.phonetic_matches * 10, report.phonetic_rows * 9);
    assert!(result.unwrap().matches('一', "ja"));
    assert_ne!(fs::read_to_string(output).unwrap(), normalized);
}
