use std::{fs, io, path::Path};

use fusion_core::{
    dictionary::{Kind, format},
    pinyin::SyllableId,
};

fn pool_entry(pool: &mut Vec<u8>, bytes: &[u8]) -> [u8; 4] {
    let offset = pool.len() as u32;
    pool.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    pool.extend_from_slice(bytes);
    offset.to_le_bytes()
}

pub fn chinese() -> Vec<u8> {
    let mut pool = Vec::new();
    let word = pool_entry(&mut pool, "中国".as_bytes());
    let mut reading = Vec::new();
    for syllable in ["zhong", "guo"] {
        reading.extend_from_slice(
            &SyllableId::from_spelling(syllable)
                .unwrap()
                .raw()
                .to_le_bytes(),
        );
    }
    let reading = pool_entry(&mut pool, &reading);
    let mut index = reading.to_vec();
    index.extend_from_slice(&0u32.to_le_bytes());
    let mut row = 0u32.to_le_bytes().to_vec();
    row.extend_from_slice(&5000f32.to_le_bytes());
    // CRC of the single length-prefixed vocabulary entry.
    let word_crc = format::crc32(&pool[..2 + "中国".len()]);
    format::encode(
        Kind::Chinese,
        word_crc,
        [b"{}", &pool, &index, &row, &[], &[], &word],
    )
    .unwrap()
}

pub fn english() -> Vec<u8> {
    let mut pool = Vec::new();
    let mut index = pool_entry(&mut pool, b"zhongguo").to_vec();
    index.extend_from_slice(&1000u32.to_le_bytes());
    format::encode(Kind::English, 0, [b"{}", &pool, &index, &[], &[], &[], &[]]).unwrap()
}

pub fn english_bigram() -> Vec<u8> {
    let mut pool = Vec::new();
    let mut index = pool_entry(&mut pool, b"thank").to_vec();
    index.extend_from_slice(&0u32.to_le_bytes());
    let mut row = pool_entry(&mut pool, b"you").to_vec();
    row.extend_from_slice(&30u32.to_le_bytes());
    row.extend_from_slice(&30u32.to_le_bytes());
    format::encode(
        Kind::EnglishBigram,
        0,
        [b"{}", &pool, &index, &row, &[], &[], &[]],
    )
    .unwrap()
}

pub fn write(directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    fs::write(directory.join(Kind::Chinese.file_name()), chinese())?;
    fs::write(directory.join(Kind::English.file_name()), english())?;
    fs::write(
        directory.join(Kind::EnglishBigram.file_name()),
        english_bigram(),
    )
}
