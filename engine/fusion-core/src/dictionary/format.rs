//! Shared format constants and serialization for the offline compiler.

use super::Error;

pub const MAGIC: &[u8; 8] = b"FIMEDICT";
pub const SECTION_COUNT: usize = 7;
pub const HEADER_LEN: usize = 24 + SECTION_COUNT * 8;
pub(super) const CHINESE_WORD_MODEL_VERSION: u16 = 2;
pub(super) const LEGACY_PERSON_NAMES_VERSION: u16 = 2;
pub(super) const LEGACY_PERSON_FLAG: u32 = 1 << 31;
// The two lowest mantissa bits keep the v1 frequency a valid nonnegative f32.
// IDs and section layouts remain readable by engines unaware of these flags.
pub const CHINESE_PERSON_FLAG: u32 = 1;
pub const CHINESE_WHOLE_INPUT_FLAG: u32 = 2;
pub const CHINESE_PERSON_FLAGS: u32 = CHINESE_PERSON_FLAG | CHINESE_WHOLE_INPUT_FLAG;
pub const ENGLISH_PERSON_SEPARATOR: char = '\0';
pub const JAPANESE_PERSON_POS: &str = "名詞,固有名詞,人名,フルネーム+wikidata-famous-people";
pub const JAPANESE_PERSON_PREFIX: char = '\0';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Kind {
    Chinese = 1,
    ChineseBigram = 2,
    Japanese = 3,
    KanjiMandarin = 4,
    Loanwords = 5,
    English = 6,
    Auxiliary = 7,
    JapaneseMixed = 8,
    EnglishBigram = 9,
    JapaneseBigram = 10,
}

impl Kind {
    pub(super) fn version(self) -> u16 {
        match self {
            Self::Japanese => 2,
            Self::JapaneseMixed => 3,
            _ => 1,
        }
    }

    pub const ALL: [Self; 10] = [
        Self::Chinese,
        Self::ChineseBigram,
        Self::Japanese,
        Self::KanjiMandarin,
        Self::Loanwords,
        Self::English,
        Self::Auxiliary,
        Self::JapaneseMixed,
        Self::EnglishBigram,
        Self::JapaneseBigram,
    ];

    pub fn file_name(self) -> &'static str {
        match self {
            Self::Chinese => "zh_lexicon.dict",
            Self::ChineseBigram => "zh_bigram.dict",
            Self::Japanese => "ja_lexicon.dict",
            Self::KanjiMandarin => "ja_kanji_mandarin.dict",
            Self::Loanwords => "loanwords.dict",
            Self::English => "en_words.dict",
            Self::Auxiliary => "radical_aux.dict",
            Self::JapaneseMixed => "ja_mixed.dict",
            Self::EnglishBigram => "en_bigram.dict",
            Self::JapaneseBigram => "ja_bigram.dict",
        }
    }

    pub fn is_optional(self) -> bool {
        matches!(self, Self::EnglishBigram | Self::JapaneseBigram)
    }

    pub fn enabled_for(self, languages: crate::LanguageOptions) -> bool {
        match self {
            Self::Chinese | Self::ChineseBigram | Self::Auxiliary => true,
            Self::English | Self::EnglishBigram => languages.english,
            Self::Japanese
            | Self::KanjiMandarin
            | Self::Loanwords
            | Self::JapaneseMixed
            | Self::JapaneseBigram => languages.japanese,
        }
    }

    pub(super) fn from_raw(value: u16) -> Result<Self, Error> {
        Self::ALL
            .into_iter()
            .find(|kind| *kind as u16 == value)
            .ok_or(Error::UnsupportedKind(value))
    }

    // Fixed row widths of the main, secondary, and auxiliary tables.
    pub(super) fn widths(self) -> [usize; 3] {
        match self {
            Self::Chinese => [8, 8, 4],
            Self::ChineseBigram | Self::EnglishBigram | Self::JapaneseBigram => [12, 0, 0],
            Self::Japanese => [16, 8, 12],
            Self::KanjiMandarin | Self::English | Self::Auxiliary => [0, 0, 0],
            Self::Loanwords => [4, 4, 28],
            Self::JapaneseMixed => [16, 0, 0],
        }
    }

    pub(super) fn inline_values(self) -> bool {
        matches!(self, Self::KanjiMandarin | Self::English | Self::Auxiliary)
    }
}

pub fn encode(
    kind: Kind,
    vocabulary_crc: u32,
    sections: [&[u8]; SECTION_COUNT],
) -> Result<Vec<u8>, Error> {
    encode_version(kind, kind.version(), vocabulary_crc, sections)
}

pub fn encode_chinese_word_model(
    vocabulary_crc: u32,
    sections: [&[u8]; SECTION_COUNT],
) -> Result<Vec<u8>, Error> {
    encode_version(
        Kind::ChineseBigram,
        CHINESE_WORD_MODEL_VERSION,
        vocabulary_crc,
        sections,
    )
}

fn encode_version(
    kind: Kind,
    version: u16,
    vocabulary_crc: u32,
    sections: [&[u8]; SECTION_COUNT],
) -> Result<Vec<u8>, Error> {
    let mut descriptors = Vec::with_capacity(SECTION_COUNT);
    let mut end = HEADER_LEN as u32;
    for bytes in sections {
        let length = u32::try_from(bytes.len()).map_err(|_| Error::TooLarge)?;
        descriptors.push((end, length));
        end = end.checked_add(length).ok_or(Error::TooLarge)?;
    }

    let mut output = Vec::with_capacity(end as usize);
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&version.to_le_bytes());
    output.extend_from_slice(&(kind as u16).to_le_bytes());
    output.extend_from_slice(&end.to_le_bytes());
    output.extend_from_slice(&0u32.to_le_bytes());
    output.extend_from_slice(&vocabulary_crc.to_le_bytes());
    for (offset, length) in descriptors {
        output.extend_from_slice(&offset.to_le_bytes());
        output.extend_from_slice(&length.to_le_bytes());
    }
    for bytes in sections {
        output.extend_from_slice(bytes);
    }
    let crc = file_crc(&output);
    output[16..20].copy_from_slice(&crc.to_le_bytes());
    Ok(output)
}

const fn crc_tables() -> [[u32; 256]; 8] {
    let mut result = [[0; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 0 { 0 } else { 0xedb8_8320 };
            bit += 1;
        }
        result[0][i] = crc;
        i += 1;
    }
    let mut table = 1;
    while table < 8 {
        let mut i = 0;
        while i < 256 {
            let crc = result[table - 1][i];
            result[table][i] = (crc >> 8) ^ result[0][(crc & 0xff) as usize];
            i += 1;
        }
        table += 1;
    }
    result
}

const CRC_TABLES: [[u32; 256]; 8] = crc_tables();

pub fn crc32(bytes: &[u8]) -> u32 {
    !update_crc(!0, bytes)
}

pub(super) fn file_crc(bytes: &[u8]) -> u32 {
    let crc = update_crc(!0, &bytes[..16]);
    let crc = update_crc(crc, &[0; 4]);
    !update_crc(crc, &bytes[20..])
}

fn update_crc(mut crc: u32, bytes: &[u8]) -> u32 {
    let (blocks, tail) = bytes.as_chunks::<8>();
    for &[a, b, c, d, e, f, g, h] in blocks {
        let [a, b, c, d] = (crc ^ u32::from_le_bytes([a, b, c, d])).to_le_bytes();
        crc = CRC_TABLES[7][usize::from(a)]
            ^ CRC_TABLES[6][usize::from(b)]
            ^ CRC_TABLES[5][usize::from(c)]
            ^ CRC_TABLES[4][usize::from(d)]
            ^ CRC_TABLES[3][usize::from(e)]
            ^ CRC_TABLES[2][usize::from(f)]
            ^ CRC_TABLES[1][usize::from(g)]
            ^ CRC_TABLES[0][usize::from(h)];
    }
    for &byte in tail {
        crc = (crc >> 8) ^ CRC_TABLES[0][usize::from(crc as u8 ^ byte)];
    }
    crc
}
