//! Read-only dictionary views over bytes owned by the caller.

use std::fmt;

use crate::pinyin::{Edge, EdgeKind, SyllableId, matching_syllables};

#[doc(hidden)]
pub mod format;
mod index;
mod pack;

pub use format::Kind;
use format::{CHINESE_WORD_MODEL_VERSION, HEADER_LEN, MAGIC, SECTION_COUNT};
use index::{Hits, Index, Pool, Table, lower_bound, text};
pub use pack::{DictionaryData, DictionarySet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidMagic,
    UnsupportedVersion(u16),
    UnsupportedKind(u16),
    Checksum,
    WrongKind { expected: Kind, actual: Kind },
    Malformed(&'static str),
    TooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => f.write_str("invalid dictionary magic"),
            Self::UnsupportedVersion(version) => {
                write!(
                    f,
                    "unsupported dictionary version {version}; rebuild with the matching fusion-cli build-dict"
                )
            }
            Self::UnsupportedKind(kind) => write!(f, "unsupported dictionary kind {kind}"),
            Self::Checksum => f.write_str("dictionary checksum mismatch"),
            Self::WrongKind { expected, actual } => {
                write!(f, "expected {expected:?}, got {actual:?}")
            }
            Self::Malformed(section) => write!(f, "malformed dictionary: {section}"),
            Self::TooLarge => f.write_str("dictionary exceeds the format size limit"),
        }
    }
}

impl std::error::Error for Error {}

pub type WordId = u32;

#[derive(Clone, Copy)]
pub(crate) struct ZhFollowers<'a>(&'a [[u8; 12]]);

impl<'a> ZhFollowers<'a> {
    pub(crate) fn iter(self) -> impl Iterator<Item = (WordId, u32)> + Clone + use<'a> {
        let previous = self.0.first().map(Self::previous_word);
        self.0
            .iter()
            .take_while(move |row| Some(Self::previous_word(row)) == previous)
            .map(|row| (Self::next_word(row), Self::frequency(row)))
    }

    pub(crate) fn count(self, next: WordId) -> u32 {
        let start = self.0.partition_point(|row| Self::next_word(row) < next);
        self.0
            .get(start)
            .filter(|row| Self::next_word(row) == next)
            .map_or(0, Self::frequency)
    }

    fn next_word(row: &[u8; 12]) -> WordId {
        u32::from_le_bytes(row[4..8].try_into().unwrap())
    }

    fn previous_word(row: &[u8; 12]) -> WordId {
        u32::from_le_bytes(row[..4].try_into().unwrap())
    }

    fn frequency(row: &[u8; 12]) -> u32 {
        u32::from_le_bytes(row[8..].try_into().unwrap())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZhWord<'a> {
    pub id: WordId,
    pub word: &'a str,
    pub frequency: f32,
    pub is_person_name: bool,
    pub whole_input_only: bool,
}

impl ZhWord<'_> {
    pub(crate) fn low_evidence(&self) -> bool {
        self.whole_input_only && !self.is_person_name
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct JaWord<'a> {
    pub surface: &'a str,
    pub reading: &'a str,
    pub pos: &'a str,
    pub conjugation_type: &'a str,
    pub conjugation_form: &'a str,
    pub lemma: &'a str,
    pub cost: i16,
    /// Negative when the corpus supplies frequency evidence.
    pub rank_cost: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MixedWord<'a> {
    pub surface: &'a str,
    pub reading: &'a str,
    pub cost: i16,
    pub rank_cost: i32,
    pub rare_reading: bool,
    /// At least one kanji uses the Japanese reading aligned by the compiler.
    pub aligned_reading: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Loanword<'a> {
    pub katakana: &'a str,
    /// Surface variants separated by a vertical bar.
    pub variants: &'a str,
    pub original: &'a str,
    pub original_note: &'a str,
    pub pos: &'a str,
    pub language: &'a str,
    pub wasei_eigo: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct EnWord<'a> {
    pub word: &'a str,
    pub frequency: u32,
}

/// Loading checks the header and section layout without reading the section data.
/// Queries validate the referenced spans and decode fields as the caller iterates.
#[derive(Clone, Copy)]
pub struct Dictionary<'a> {
    kind: Kind,
    version: u8,
    packed_person_names: bool,
    metadata: &'a [u8],
    vocabulary_crc: u32,
    main: Index<'a>,
    secondary: Index<'a>,
    auxiliary: Table<'a>,
}

impl<'a> Dictionary<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() < HEADER_LEN {
            return Err(Error::Malformed("truncated header"));
        }
        if bytes.get(..MAGIC.len()) != Some(MAGIC) {
            return Err(Error::InvalidMagic);
        }
        let version = read_u16(bytes, 8)?;
        let kind = Kind::from_raw(read_u16(bytes, 10)?)?;
        let chinese_word_model =
            kind == Kind::ChineseBigram && version == CHINESE_WORD_MODEL_VERSION;
        let legacy_person_names = matches!(kind, Kind::Chinese | Kind::English)
            && version == format::LEGACY_PERSON_NAMES_VERSION;
        if version != kind.version()
            && !chinese_word_model
            && !legacy_person_names
            && !(kind == Kind::JapaneseMixed && version == 2)
        {
            return Err(Error::UnsupportedVersion(version));
        }
        if read_u32(bytes, 12)? as usize != bytes.len() {
            return Err(Error::Malformed("file size"));
        }
        let vocabulary_crc = read_u32(bytes, 20)?;
        let mut sections = [&[][..]; SECTION_COUNT];
        let mut previous_end = HEADER_LEN;
        for (i, section) in sections.iter_mut().enumerate() {
            let field = 24 + i * 8;
            let offset = read_u32(bytes, field)? as usize;
            let length = read_u32(bytes, field + 4)? as usize;
            let end = offset
                .checked_add(length)
                .ok_or(Error::Malformed("section bounds"))?;
            if offset != previous_end {
                return Err(Error::Malformed("section order"));
            }
            *section = bytes
                .get(offset..end)
                .ok_or(Error::Malformed("section bounds"))?;
            previous_end = end;
        }
        if previous_end != bytes.len() {
            return Err(Error::Malformed("trailing data"));
        }
        let [
            metadata,
            pool,
            main_keys,
            main_rows,
            secondary_keys,
            secondary_rows,
            aux,
        ] = sections;
        let [main_width, secondary_width, auxiliary_width] = if chinese_word_model {
            [8, 12, 4]
        } else if legacy_person_names && kind == Kind::English {
            [0, 8, 0]
        } else {
            kind.widths()
        };
        let pool = Pool(pool);
        let main = Index {
            pool,
            keys: Table::new(main_keys, if chinese_word_model { 12 } else { 8 })?,
            rows: Table::new(main_rows, main_width)?,
            inline_values: kind.inline_values(),
        };
        let secondary = Index {
            pool,
            keys: Table::new(secondary_keys, 8)?,
            rows: Table::new(secondary_rows, secondary_width)?,
            inline_values: false,
        };
        if chinese_word_model {
            // The main tables encode contexts and word pairs. The secondary
            // rows retain the legacy pairs, and aux holds total + unigrams.
            if main_keys.is_empty() != main_rows.is_empty()
                || !secondary_keys.is_empty()
                || !pool.0.is_empty()
                || aux.is_empty()
            {
                return Err(Error::Malformed("Chinese word model sections"));
            }
        } else if kind == Kind::ChineseBigram && !main_keys.is_empty()
            || kind != Kind::ChineseBigram
                && !kind.inline_values()
                && main_keys.is_empty() != main_rows.is_empty()
            || secondary_keys.is_empty() != secondary_rows.is_empty()
        {
            return Err(Error::Malformed("missing index or rows"));
        }
        if secondary_width == 0 && !secondary_keys.is_empty() {
            return Err(Error::Malformed("unexpected secondary index"));
        }
        Ok(Self {
            kind,
            version: version as u8,
            // The compiler writes compact JSON. Old dictionaries have no marker,
            // so their ordinary float mantissas never get decoded as flags.
            packed_person_names: matches!(kind, Kind::Chinese | Kind::English | Kind::Japanese)
                && version == kind.version()
                && metadata
                    .windows(b"\"packed_person_names\":true".len())
                    .any(|window| window == b"\"packed_person_names\":true"),
            metadata,
            vocabulary_crc,
            main,
            secondary,
            auxiliary: Table::new(aux, auxiliary_width)?,
        })
    }

    /// Check the complete file checksum for offline verification.
    pub fn from_bytes_verified(bytes: &'a [u8]) -> Result<Self, Error> {
        let dictionary = Self::from_bytes(bytes)?;
        if read_u32(bytes, 16)? != format::file_crc(bytes) {
            return Err(Error::Checksum);
        }
        text(dictionary.metadata)?;
        Ok(dictionary)
    }

    pub fn kind(self) -> Kind {
        self.kind
    }

    pub fn is_legacy_chinese_bigram(self) -> bool {
        self.kind == Kind::ChineseBigram && self.version == 1
    }

    /// JSON source and license summary, or an empty string if its UTF-8 is invalid.
    pub fn metadata(self) -> &'a str {
        text(self.metadata).unwrap_or_default()
    }

    pub fn entry_count(self) -> usize {
        match self.kind {
            Kind::Loanwords => self.auxiliary.len(),
            kind if kind.inline_values() => self.main.keys.len(),
            _ => self.main.rows.len(),
        }
    }

    /// Chinese lexicon and bigram files built against the same word IDs have
    /// the same vocabulary checksum.
    pub fn vocabulary_crc(self) -> Option<u32> {
        matches!(self.kind, Kind::Chinese | Kind::ChineseBigram).then_some(self.vocabulary_crc)
    }

    pub fn zh_word_id(self, word: &str) -> Result<Option<WordId>, Error> {
        self.require(Kind::Chinese)?;
        let len = self.auxiliary.len();
        let index = lower_bound(0..len, |i| Ok(self.word_at(i)? < word))?;
        if index < len && self.word_at(index)? == word {
            Ok(Some(index as WordId))
        } else {
            Ok(None)
        }
    }

    pub fn zh_word(self, id: WordId) -> Result<Option<&'a str>, Error> {
        self.require(Kind::Chinese)?;
        let index = id as usize;
        (index < self.auxiliary.len())
            .then(|| self.word_at(index))
            .transpose()
    }

    pub fn zh_exact(
        self,
        reading: &[SyllableId],
    ) -> Result<impl Iterator<Item = Result<ZhWord<'a>, Error>> + use<'a>, Error> {
        self.require(Kind::Chinese)?;
        let hits = self.zh_hits(reading, None)?;
        Ok(self.zh_words(hits))
    }

    // The initial index is a coarse prefix filter when a word mixes exact syllables
    // and initials. Check every syllable against the phonetic row on a hit.
    pub(crate) fn zh_pattern(
        self,
        edges: &[Edge<'_>],
        visit_words: bool,
        mut visit: impl FnMut(ZhWord<'a>, &'a [u8]),
    ) -> Result<bool, Error> {
        let uses_initials = edges.iter().any(|edge| edge.kind == EdgeKind::Initial);
        let mut key = Vec::with_capacity(edges.len() * 2);
        let mut exact_ids = Vec::new();
        let mut leading = Vec::new();
        for edge in edges {
            if uses_initials {
                let Some(&initial) = edge.syllable.as_bytes().first() else {
                    return Ok(false);
                };
                key.push(initial);
                let id = if edge.kind == EdgeKind::Initial {
                    None
                } else {
                    SyllableId::from_spelling(edge.syllable)
                };
                if leading.len() == exact_ids.len() * 2
                    && let Some(id) = id
                {
                    leading.extend_from_slice(&id.raw().to_le_bytes());
                }
                exact_ids.push(id);
            } else if let Some(id) = SyllableId::from_spelling(edge.syllable) {
                key.extend_from_slice(&id.raw().to_le_bytes());
            } else {
                return Ok(false);
            }
        }
        let index = if uses_initials {
            self.secondary
        } else {
            self.main
        };
        if !visit_words {
            return index.has_longer_key(&key);
        }
        let (hits, longer) = index.exact_with_longer(&key)?;
        // The compiler preserves main index order within each initials group.
        // Use the fixed leading syllables to skip unrelated phonetic rows.
        let hits = if leading.is_empty() {
            hits
        } else {
            hits.narrow_group(|row| {
                let phonetic = self.main.pool.bytes(read_u32(row, 4)?)?;
                Ok(phonetic
                    .get(..leading.len())
                    .unwrap_or(phonetic)
                    .cmp(&leading))
            })?
        };
        for hit in hits {
            let (mut phonetic, mut row) = hit?;
            if uses_initials {
                phonetic = self.main.pool.bytes(read_u32(row, 4)?)?;
                let mut syllables = SyllableIds::new(phonetic)?;
                if syllables.0.len() != edges.len()
                    || !syllables.by_ref().zip(edges.iter().zip(&exact_ids)).all(
                        |(id, (edge, exact))| {
                            id.is_ok_and(|id| {
                                if edge.kind == EdgeKind::Initial {
                                    initial_sound(id) == edge.syllable
                                } else {
                                    Some(id) == *exact
                                }
                            })
                        },
                    )
                {
                    continue;
                }
                row = self.main.rows.row(read_u32(row, 0)? as usize)?;
            }
            visit(self.zh_row(row)?, phonetic);
        }
        Ok(longer)
    }

    /// Require all earlier syllables to match and complete just the last one.
    pub fn zh_last_prefix<'q>(
        self,
        earlier: &'q [SyllableId],
        prefix: &str,
    ) -> Result<impl Iterator<Item = Result<ZhWord<'a>, Error>> + use<'a, 'q>, Error> {
        self.require(Kind::Chinese)?;
        Ok(matching_syllables(prefix).flat_map(move |last| {
            let (error, hits) = match self.zh_hits(earlier, Some(last)) {
                Ok(hits) => (None, Some(self.zh_words(hits))),
                Err(error) => (Some(Err(error)), None),
            };
            error.into_iter().chain(hits.into_iter().flatten())
        }))
    }

    fn zh_hits(self, earlier: &[SyllableId], last: Option<SyllableId>) -> Result<Hits<'a>, Error> {
        self.main.search(false, |key| {
            if !key.len().is_multiple_of(2) {
                return Err(Error::Malformed("pinyin key length"));
            }
            let query = earlier.iter().copied().chain(last);
            Ok(key
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .cmp(query.map(|id| id.raw().to_le_bytes())))
        })
    }

    fn zh_words(self, hits: Hits<'a>) -> impl Iterator<Item = Result<ZhWord<'a>, Error>> {
        hits.map(move |hit| self.zh_row(hit?.1))
    }

    /// Query one sound per syllable, for example `&["z", "g"]`. With
    /// expansion enabled, z/c/s also accept zh/ch/sh, respectively.
    pub fn zh_initials<'q>(
        self,
        initials: &'q [&'q str],
        expand_retroflex: bool,
    ) -> Result<impl Iterator<Item = Result<ZhWord<'a>, Error>> + use<'a, 'q>, Error> {
        self.require(Kind::Chinese)?;
        let hits = self.secondary.search(false, |key| {
            let letters = initials
                .iter()
                .map(|sound| sound.bytes().next().unwrap_or(0));
            Ok(key.iter().copied().cmp(letters))
        })?;
        Ok(hits.filter_map(move |hit| {
            self.initial_hit(hit, initials, expand_retroflex)
                .transpose()
        }))
    }

    fn initial_hit(
        self,
        hit: Result<(&'a [u8], &'a [u8]), Error>,
        initials: &[&str],
        expand_retroflex: bool,
    ) -> Result<Option<ZhWord<'a>>, Error> {
        let (_, row) = hit?;
        let phonetic = self.main.pool.bytes(read_u32(row, 4)?)?;
        if phonetic.len() / 2 != initials.len() || !phonetic.len().is_multiple_of(2) {
            return Err(Error::Malformed("initial reading length"));
        }
        for (candidate, query) in SyllableIds::new(phonetic)?.zip(initials) {
            let candidate = candidate?;
            let sound = initial_sound(candidate);
            if sound != *query && !(expand_retroflex && sound.len() == 2 && &sound[..1] == *query) {
                return Ok(None);
            }
        }
        self.zh_row(self.main.rows.row(read_u32(row, 0)? as usize)?)
            .map(Some)
    }

    fn word_at(self, index: usize) -> Result<&'a str, Error> {
        let word = self
            .main
            .pool
            .text(read_u32(self.auxiliary.row(index)?, 0)?)?;
        if word.is_empty() {
            return Err(Error::Malformed("empty Chinese word"));
        }
        Ok(word)
    }

    fn zh_row(self, row: &[u8]) -> Result<ZhWord<'a>, Error> {
        let packed_id = read_u32(row, 0)?;
        let score = read_u32(row, 4)?;
        let (id, score, is_person_name, whole_input_only) = if self.packed_person_names {
            (
                packed_id,
                score & !format::CHINESE_PERSON_FLAGS,
                score & format::CHINESE_PERSON_FLAG != 0,
                score & format::CHINESE_WHOLE_INPUT_FLAG != 0,
            )
        } else if u16::from(self.version) == format::LEGACY_PERSON_NAMES_VERSION {
            (
                packed_id & !format::LEGACY_PERSON_FLAG,
                score & !format::LEGACY_PERSON_FLAG,
                score & format::LEGACY_PERSON_FLAG != 0,
                packed_id & format::LEGACY_PERSON_FLAG != 0,
            )
        } else {
            (packed_id, score, false, false)
        };
        let frequency = f32::from_bits(score);
        if !frequency.is_finite() || frequency < 0.0 {
            return Err(Error::Malformed("Chinese frequency"));
        }
        Ok(ZhWord {
            id,
            word: self.word_at(id as usize)?,
            frequency,
            is_person_name,
            whole_input_only,
        })
    }

    pub fn zh_bigram(self, previous: WordId, next: WordId) -> Result<Option<u32>, Error> {
        self.require(Kind::ChineseBigram)?;
        let pair = (previous, next);
        let read_pair = |row: &[u8]| Ok((read_u32(row, 0)?, read_u32(row, 4)?));
        let rows = self.zh_legacy_rows();
        let index = lower_bound(0..rows.len(), |i| Ok(read_pair(rows.row(i)?)? < pair))?;
        if index == rows.len() {
            return Ok(None);
        }
        let row = rows.row(index)?;
        if read_pair(row)? == pair {
            Ok(Some(read_u32(row, 8)?))
        } else {
            Ok(None)
        }
    }

    /// Iterate the existing Chinese model's outgoing edges in word ID order.
    pub(crate) fn zh_followers(
        self,
        previous: WordId,
    ) -> Result<impl Iterator<Item = Result<(WordId, u32), Error>> + Clone + use<'a>, Error> {
        self.require(Kind::ChineseBigram)?;
        Ok(self.zh_follower_rows(previous).iter().map(Ok))
    }

    pub(crate) fn zh_follower_rows(self, previous: WordId) -> ZhFollowers<'a> {
        debug_assert_eq!(self.kind, Kind::ChineseBigram);
        let rows = self.zh_legacy_rows().fixed_rows::<12>();
        let predecessor = ZhFollowers::previous_word;
        let start = rows.partition_point(|row| predecessor(row) < previous);
        let suffix = &rows[start..];
        if suffix
            .first()
            .is_none_or(|row| predecessor(row) != previous)
        {
            return ZhFollowers(&[]);
        }
        let end = suffix.partition_point(|row| predecessor(row) <= previous);
        let rows = &suffix[..end];
        // If a damaged predecessor disrupts the ordering, binary search can
        // span other groups. Check the boundary before using the range.
        if rows.last().is_none_or(|row| predecessor(row) != previous) {
            return ZhFollowers(&[]);
        }
        ZhFollowers(rows)
    }

    fn zh_legacy_rows(self) -> Table<'a> {
        if self.is_legacy_chinese_bigram() {
            self.main.rows
        } else {
            self.secondary.rows
        }
    }

    pub(crate) fn zh_word_model(self) -> Option<ZhWordModel<'a>> {
        (self.kind == Kind::ChineseBigram && u16::from(self.version) == CHINESE_WORD_MODEL_VERSION)
            .then(|| ZhWordModel {
                contexts: self.main.keys.fixed_rows(),
                pairs: self.main.rows.fixed_rows(),
                unigrams: self.auxiliary.fixed_rows(),
            })
    }

    /// Each hit is a surface, its count, and the sum of counts for this predecessor.
    /// The compiler orders the group by descending count and then by surface.
    pub fn bigram_followers(
        self,
        previous: &str,
    ) -> Result<impl Iterator<Item = Result<(&'a str, u32, u32), Error>> + use<'a>, Error> {
        if !self.kind.is_optional() {
            return Err(Error::Malformed("expected English or Japanese bigram"));
        }
        Ok(self.main.by_text(previous, false)?.map(move |hit| {
            let (_, row) = hit?;
            let word = self.main.pool.text(read_u32(row, 0)?)?;
            let count = read_u32(row, 4)?;
            let total = read_u32(row, 8)?;
            if word.is_empty() || count < 3 || count > total {
                return Err(Error::Malformed("bigram counts"));
            }
            Ok((word, count, total))
        }))
    }

    pub(crate) fn zh_longer_words(
        self,
        reading: &[SyllableId],
    ) -> Result<impl Iterator<Item = Result<(&'a [u8], ZhWord<'a>), Error>> + use<'a>, Error> {
        self.require(Kind::Chinese)?;
        let key: Vec<_> = reading
            .iter()
            .flat_map(|id| id.raw().to_le_bytes())
            .collect();
        let length = key.len();
        Ok(self
            .main
            .by_bytes(&key, true)?
            .filter_map(move |hit| match hit {
                Ok((key, row)) if key.len() > length => {
                    Some(self.zh_row(row).map(|word| (key, word)))
                }
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            }))
    }

    pub fn ja_exact(
        self,
        reading: &str,
    ) -> Result<impl Iterator<Item = Result<JaWord<'a>, Error>> + use<'a>, Error> {
        self.ja_search(reading, false)
    }

    pub fn ja_prefix(
        self,
        reading: &str,
    ) -> Result<impl Iterator<Item = Result<JaWord<'a>, Error>> + use<'a>, Error> {
        self.ja_search(reading, true)
    }

    /// Candidate lookup only needs the surface, rank, and exact-match POS.
    pub(crate) fn ja_candidates<'q>(
        self,
        reading: &'q str,
        prefix: bool,
        classify_exact: bool,
    ) -> Result<impl Iterator<Item = Result<JaCandidateWord<'a>, Error>> + use<'a, 'q>, Error> {
        self.require(Kind::Japanese)?;
        // Rows in the same group borrow the same reading from the string pool.
        let mut previous_key: &[u8] = &[];
        let mut previous_reading = Ok("");
        let mut exact = false;
        let query = self.main.by_text(reading, prefix)?;
        let person_prefix = format::JAPANESE_PERSON_PREFIX;
        let names = (!prefix && self.packed_person_names)
            .then(|| {
                self.main
                    .by_text(&format!("{person_prefix}{reading}"), false)
            })
            .transpose()?;
        let reading = classify_exact.then_some(reading.as_bytes());
        Ok(query.chain(names.into_iter().flatten()).map(move |hit| {
            let (key, row) = hit?;
            if !std::ptr::eq(key, previous_key) {
                previous_key = key;
                let key = key.strip_prefix(&[person_prefix as u8]).unwrap_or(key);
                previous_reading = text(key);
                exact = reading == Some(key);
            }
            let proper_name = if exact {
                let tag = self.auxiliary.row(usize::from(read_u16(row, 8)?))?;
                self.main
                    .pool
                    .text(read_u32(tag, 0)?)?
                    .starts_with("名詞,固有名詞,")
            } else {
                false
            };
            Ok(JaCandidateWord {
                surface: self.main.pool.text(read_u32(row, 0)?)?,
                reading: previous_reading?,
                rank_cost: i32::from_le_bytes(read_array(row, 12)?),
                proper_name,
            })
        }))
    }

    /// Look up long-vowel variants by `romaji::loose_key`.
    pub fn ja_loose(
        self,
        key: &str,
    ) -> Result<impl Iterator<Item = Result<JaWord<'a>, Error>> + use<'a>, Error> {
        self.require(Kind::Japanese)?;
        Ok(self.secondary.by_text(key, false)?.map(move |hit| {
            let (_, alias) = hit?;
            let reading = self.main.pool.text(read_u32(alias, 0)?)?;
            let row = self.main.rows.row(read_u32(alias, 4)? as usize)?;
            self.ja_word(reading, row)
        }))
    }

    /// Keys contain kana UTF-8 runs and Mandarin syllables prefixed by a zero byte.
    pub fn ja_mixed_exact(
        self,
        key: &[u8],
    ) -> Result<impl Iterator<Item = Result<MixedWord<'a>, Error>> + use<'a>, Error> {
        self.require(Kind::JapaneseMixed)?;
        Ok(self.main.by_bytes(key, false)?.map(move |hit| {
            let (_, row) = hit?;
            let flags = read_u16(row, 10)?;
            Ok(MixedWord {
                surface: self.main.pool.text(read_u32(row, 0)?)?,
                reading: self.main.pool.text(read_u32(row, 4)?)?,
                cost: i16::from_le_bytes(read_array(row, 8)?),
                rank_cost: i32::from_le_bytes(read_array(row, 12)?),
                rare_reading: flags & 1 != 0,
                aligned_reading: flags & 2 != 0,
            })
        }))
    }

    pub(crate) fn mixed_has_prefix(self, key: &[u8]) -> bool {
        self.main.has_prefix(key).unwrap_or(false)
    }

    fn ja_search(
        self,
        reading: &str,
        prefix: bool,
    ) -> Result<impl Iterator<Item = Result<JaWord<'a>, Error>> + use<'a>, Error> {
        self.require(Kind::Japanese)?;
        let hits = self.main.by_text(reading, prefix)?;
        Ok(hits.map(move |hit| {
            let (key, row) = hit?;
            self.ja_word(text(key)?, row)
        }))
    }

    fn ja_word(self, reading: &'a str, row: &[u8]) -> Result<JaWord<'a>, Error> {
        let pool = self.main.pool;
        let tag = self.auxiliary.row(usize::from(read_u16(row, 8)?))?;
        let surface = pool.text(read_u32(row, 0)?)?;
        let lemma = match read_u32(row, 4)? {
            u32::MAX => surface,
            offset => pool.text(offset)?,
        };
        Ok(JaWord {
            surface,
            reading,
            pos: pool.text(read_u32(tag, 0)?)?,
            conjugation_type: pool.text(read_u32(tag, 4)?)?,
            conjugation_form: pool.text(read_u32(tag, 8)?)?,
            lemma,
            cost: i16::from_le_bytes(read_array(row, 10)?),
            rank_cost: i32::from_le_bytes(read_array(row, 12)?),
        })
    }

    /// A known character with no supported pronunciation returns an empty list.
    pub fn kanji_mandarin(self, kanji: char) -> Result<Option<SyllableIds<'a>>, Error> {
        self.require(Kind::KanjiMandarin)?;
        let mut buffer = [0; 4];
        let mut hits = self.main.by_text(kanji.encode_utf8(&mut buffer), false)?;
        hits.next()
            .map(|hit| SyllableIds::new(self.main.pool.bytes(read_u32(hit?.1, 0)?)?))
            .transpose()
    }

    pub fn loanword_by_kana(
        self,
        kana: &str,
    ) -> Result<impl Iterator<Item = Result<Loanword<'a>, Error>>, Error> {
        self.loanword_by_loose_key(&crate::romaji::loose_key(kana))
    }

    pub fn loanword_by_loose_key(
        self,
        loose_key: &str,
    ) -> Result<impl Iterator<Item = Result<Loanword<'a>, Error>> + use<'a>, Error> {
        self.require(Kind::Loanwords)?;
        Ok(self.loanword_hits(self.main.by_text(loose_key, false)?))
    }

    /// Query by the lowercased original spelling, retaining its accents.
    pub fn loanword_by_original(
        self,
        lowercase: &str,
    ) -> Result<impl Iterator<Item = Result<Loanword<'a>, Error>>, Error> {
        self.require(Kind::Loanwords)?;
        Ok(self.loanword_hits(self.secondary.by_text(lowercase, false)?))
    }

    fn loanword_hits(self, hits: Hits<'a>) -> impl Iterator<Item = Result<Loanword<'a>, Error>> {
        hits.map(move |hit| {
            let row = self.auxiliary.row(read_u32(hit?.1, 0)? as usize)?;
            let field = |offset| self.main.pool.text(read_u32(row, offset)?);
            Ok(Loanword {
                katakana: field(0)?,
                variants: field(4)?,
                original: field(8)?,
                original_note: field(12)?,
                pos: field(16)?,
                language: field(20)?,
                wasei_eigo: field(24)?,
            })
        })
    }

    pub fn en_exact(
        self,
        word: &str,
    ) -> Result<impl Iterator<Item = Result<EnWord<'a>, Error>>, Error> {
        self.en_search(word, false)
    }

    pub fn en_prefix(
        self,
        prefix: &str,
    ) -> Result<impl Iterator<Item = Result<EnWord<'a>, Error>>, Error> {
        self.en_search(prefix, true)
    }

    pub(crate) fn en_names(
        self,
        keys: &str,
    ) -> Result<impl Iterator<Item = Result<EnWord<'a>, Error>>, Error> {
        self.require(Kind::English)?;
        let separator = format::ENGLISH_PERSON_SEPARATOR;
        let hits = if self.packed_person_names {
            self.main
                .by_text(&format!("{separator}{keys}{separator}"), true)?
        } else {
            self.secondary.by_text(keys, false)?
        };
        Ok(hits.map(move |hit| {
            let (key, row) = hit?;
            if self.packed_person_names {
                let word = text(key)?
                    .splitn(3, separator)
                    .nth(2)
                    .ok_or(Error::Malformed("English person name"))?;
                return Ok(EnWord {
                    word,
                    frequency: read_u32(row, 0)?,
                });
            }
            Ok(EnWord {
                word: self.main.pool.text(read_u32(row, 0)?)?,
                frequency: read_u32(row, 4)?,
            })
        }))
    }

    fn en_search(
        self,
        word: &str,
        prefix: bool,
    ) -> Result<impl Iterator<Item = Result<EnWord<'a>, Error>>, Error> {
        self.require(Kind::English)?;
        Ok(self.main.by_text(word, prefix)?.filter_map(|hit| {
            let (key, row) = match hit {
                Ok(hit) => hit,
                Err(error) => return Some(Err(error)),
            };
            if key.first() == Some(&(format::ENGLISH_PERSON_SEPARATOR as u8)) {
                return None;
            }
            Some(text(key).and_then(|word| {
                Ok(EnWord {
                    word,
                    frequency: read_u32(row, 0)?,
                })
            }))
        }))
    }

    pub fn auxiliary_code(self, hanzi: char) -> Result<Option<&'a str>, Error> {
        self.require(Kind::Auxiliary)?;
        let mut buffer = [0; 4];
        let mut hits = self.main.by_text(hanzi.encode_utf8(&mut buffer), false)?;
        hits.next()
            .map(|hit| self.main.pool.text(read_u32(hit?.1, 0)?))
            .transpose()
    }

    fn require(self, expected: Kind) -> Result<(), Error> {
        if self.kind == expected {
            Ok(())
        } else {
            Err(Error::WrongKind {
                expected,
                actual: self.kind,
            })
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ZhWordModel<'a> {
    contexts: &'a [[u8; 12]],
    pairs: &'a [[u8; 8]],
    // First row is the total observed token count, then one count per word ID.
    unigrams: &'a [[u8; 4]],
}

impl<'a> ZhWordModel<'a> {
    pub(crate) fn vocabulary_size(self) -> usize {
        self.unigrams.len() - 1
    }

    pub(crate) fn has_sparse_pairs(self) -> bool {
        // Small fixtures use the same normalized probabilities as the desktop
        // model. A pruned pack has a large vocabulary with few pairs per word.
        self.vocabulary_size() >= 16_384 && self.pairs.len() / self.vocabulary_size() < 4
    }

    pub(crate) fn unigram_denominator(self, alpha: f32) -> f32 {
        u32::from_le_bytes(self.unigrams[0]) as f32 + alpha * self.vocabulary_size().max(1) as f32
    }

    pub(crate) fn unigram_count(self, word: WordId) -> u32 {
        self.unigrams[1..]
            .get(word as usize)
            .copied()
            .map_or(0, u32::from_le_bytes)
    }

    pub(crate) fn context(self, previous: WordId) -> Option<ZhWordContext<'a>> {
        let id = |row: &[u8; 12]| read_u32(row, 0).unwrap();
        let index = self.contexts.partition_point(|row| id(row) < previous);
        let row = self.contexts.get(index).filter(|row| id(row) == previous)?;
        let offset = |row: &[u8; 12]| read_u32(row, 4).unwrap() as usize;
        let end = self
            .contexts
            .get(index + 1)
            .map_or(self.pairs.len(), offset);
        let pairs = self.pairs.get(offset(row)..end)?;
        let total = read_u32(row, 8).unwrap();
        (!pairs.is_empty() && total != 0).then_some(ZhWordContext { pairs, total })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ZhWordContext<'a> {
    pairs: &'a [[u8; 8]],
    total: u32,
}

impl ZhWordContext<'_> {
    pub(crate) fn count(self, next: WordId) -> u32 {
        let id = |row: &[u8; 8]| read_u32(row, 0).unwrap();
        let index = self.pairs.partition_point(|row| id(row) < next);
        let count = self
            .pairs
            .get(index)
            .filter(|row| id(row) == next)
            .map_or(0, |row| read_u32(row, 4).unwrap());
        if count <= self.total { count } else { 0 }
    }

    pub(crate) fn totals(self) -> (u32, usize) {
        (self.total, self.pairs.len())
    }
}

pub(crate) struct JaCandidateWord<'a> {
    pub surface: &'a str,
    pub reading: &'a str,
    pub rank_cost: i32,
    pub proper_name: bool,
}

/// Borrowed list of little-endian syllable IDs inside a dictionary.
pub struct SyllableIds<'a>(std::slice::Iter<'a, [u8; 2]>);

impl<'a> SyllableIds<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        let (ids, trailing) = bytes.as_chunks::<2>();
        if !trailing.is_empty() {
            return Err(Error::Malformed("pinyin ID list length"));
        }
        Ok(Self(ids.iter()))
    }
}

impl Iterator for SyllableIds<'_> {
    type Item = Result<SyllableId, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|&raw| {
            SyllableId::from_raw(u16::from_le_bytes(raw)).ok_or(Error::Malformed("pinyin ID"))
        })
    }
}

#[doc(hidden)]
pub fn initial_sound(id: SyllableId) -> &'static str {
    let sound = id.initial();
    if sound.is_empty() {
        &id.spelling()[..1]
    } else {
        sound
    }
}

fn read_array<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], Error> {
    bytes
        .get(offset..)
        .and_then(|tail| tail.first_chunk::<N>())
        .copied()
        .ok_or(Error::Malformed("truncated field"))
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(read_array(bytes, offset)?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(read_array(bytes, offset)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_iso_hdlc_check_value() {
        assert_eq!(format::crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn syllable_ids_follow_json_order_even_for_rare_syllables() {
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../../../../data/pinyin_syllables.json")).unwrap();
        for (index, item) in json.as_array().unwrap().iter().enumerate() {
            let spelling = item["syllable"].as_str().unwrap();
            let id = SyllableId::from_spelling(spelling).unwrap();
            assert_eq!(usize::from(id.raw()), index);
            assert_eq!(SyllableId::from_raw(id.raw()).unwrap().spelling(), spelling);
        }
        assert!(SyllableId::from_raw(u16::MAX).is_none());
    }
}
