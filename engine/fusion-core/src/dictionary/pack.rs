use super::{Dictionary, Error, Kind};
use crate::candidates::PrefixMemo;

/// A structurally checked dictionary backed by bytes or an immutable mapping.
pub struct DictionaryData<B = Vec<u8>> {
    bytes: B,
    prefix_memo: PrefixMemo,
}

impl DictionaryData<Vec<u8>> {
    pub fn new(bytes: Vec<u8>) -> Result<Self, Error> {
        Dictionary::from_bytes(&bytes)?;
        Ok(Self {
            bytes,
            prefix_memo: PrefixMemo::default(),
        })
    }
}

impl<B: AsRef<[u8]>> DictionaryData<B> {
    /// # Safety
    /// The backing store must return the same immutable bytes on every access.
    pub unsafe fn from_immutable_bytes(bytes: B) -> Result<Self, Error> {
        Dictionary::from_bytes(bytes.as_ref())?;
        Ok(Self {
            bytes,
            prefix_memo: PrefixMemo::default(),
        })
    }

    pub fn view(&self) -> Dictionary<'_> {
        Dictionary::from_bytes(self.bytes.as_ref()).expect("immutable validated dictionary")
    }
}

/// Borrowed views for the exact dictionaries the caller wants to attach.
#[derive(Clone, Copy, Default)]
pub struct DictionarySet<'a> {
    views: [Option<Dictionary<'a>>; Kind::ALL.len()],
    pub(crate) prefix_memo: Option<&'a PrefixMemo>,
}

impl<'a> DictionarySet<'a> {
    /// Reuse dictionary-owned lookup caches across borrowed sets.
    pub fn from_data<B: AsRef<[u8]>>(data: &'a [DictionaryData<B>]) -> Result<Self, Error> {
        let mut prefix_memo = None;
        let mut set = Self::new(data.iter().map(|entry| {
            let view = entry.view();
            if view.kind() == Kind::Japanese {
                prefix_memo = Some(&entry.prefix_memo);
            }
            view
        }))?;
        set.prefix_memo = prefix_memo;
        Ok(set)
    }

    pub fn new(views: impl IntoIterator<Item = Dictionary<'a>>) -> Result<Self, Error> {
        let mut result = Self::default();
        for view in views {
            if result.views[view.kind() as usize - 1]
                .replace(view)
                .is_some()
            {
                return Err(Error::Malformed("duplicate dictionary kind"));
            }
        }
        if let (Some(zh), Some(bigram)) =
            (result.get(Kind::Chinese), result.get(Kind::ChineseBigram))
            && (zh.vocabulary_crc() != bigram.vocabulary_crc()
                || bigram
                    .zh_word_model()
                    .is_some_and(|model| model.vocabulary_size() != zh.auxiliary.len()))
        {
            return Err(Error::Malformed(
                "Chinese lexicon and bigram vocabulary mismatch",
            ));
        }
        Ok(result)
    }

    pub fn get(self, kind: Kind) -> Option<Dictionary<'a>> {
        self.views[kind as usize - 1]
    }
}
