use std::collections::HashMap;

use fusion_core::dictionary::{Kind, format};

use super::Input;

#[derive(Default)]
pub(super) struct Pool {
    bytes: Vec<u8>,
    offsets: HashMap<Vec<u8>, u32>,
}

impl Pool {
    pub fn intern(&mut self, key: impl AsRef<[u8]>) -> Result<u32, String> {
        let key = key.as_ref();
        if let Some(&offset) = self.offsets.get(key) {
            return Ok(offset);
        }
        let len = u16::try_from(key.len()).map_err(|_| "pool field exceeds 65,535 bytes")?;
        let offset = size(self.bytes.len())?;
        self.bytes.extend_from_slice(&len.to_le_bytes());
        self.bytes.extend_from_slice(key);
        self.offsets.insert(key.to_vec(), offset);
        Ok(offset)
    }

    pub fn get(&self, offset: u32) -> &[u8] {
        let offset = offset as usize;
        let len = u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]]) as usize;
        &self.bytes[offset + 2..offset + 2 + len]
    }

    pub fn crc(&self) -> u32 {
        format::crc32(&self.bytes)
    }
}

pub(super) struct Index<const N: usize>(pub Vec<(u32, [u32; N])>);

impl<const N: usize> Index<N> {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn push(&mut self, key: u32, row: [u32; N]) {
        self.0.push((key, row));
    }

    pub fn sort(&mut self, pool: &Pool) {
        self.0
            .sort_by(|(a, _), (b, _)| pool.get(*a).cmp(pool.get(*b)));
    }

    pub fn emit(self) -> Result<EncodedIndex, String> {
        let mut keys = Vec::new();
        let mut rows = Vec::new();
        let mut last_key = None;
        for (i, (key, row)) in self.0.into_iter().enumerate() {
            if Some(key) != last_key {
                append(&mut keys, [key, size(i)?]);
                last_key = Some(key);
            }
            append(&mut rows, row);
        }
        Ok(EncodedIndex { keys, rows })
    }
}

#[derive(Default)]
pub(super) struct EncodedIndex {
    pub keys: Vec<u8>,
    pub rows: Vec<u8>,
}

impl Index<1> {
    pub fn emit_inline(self) -> Result<EncodedIndex, String> {
        let mut keys = Vec::new();
        let mut previous = None;
        for (key, [value]) in self.0 {
            if previous == Some(key) {
                return Err("duplicate key in a single-value dictionary".into());
            }
            append(&mut keys, [key, value]);
            previous = Some(key);
        }
        Ok(EncodedIndex {
            keys,
            rows: Vec::new(),
        })
    }
}

#[derive(Default)]
pub(super) struct Tables {
    pub pool: Pool,
    pub main: EncodedIndex,
    pub secondary: EncodedIndex,
    pub auxiliary: Vec<u8>,
    pub vocabulary_crc: u32,
}

pub(super) struct Compiled {
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

impl Tables {
    pub fn finish(
        self,
        kind: Kind,
        inputs: &[&Input],
        statistics: serde_json::Value,
    ) -> Result<Compiled, String> {
        self.finish_with(kind, inputs, statistics, false)
    }

    pub fn finish_chinese_word_model(
        self,
        inputs: &[&Input],
        statistics: serde_json::Value,
    ) -> Result<Compiled, String> {
        self.finish_with(Kind::ChineseBigram, inputs, statistics, true)
    }

    fn finish_with(
        self,
        kind: Kind,
        inputs: &[&Input],
        statistics: serde_json::Value,
        chinese_word_model: bool,
    ) -> Result<Compiled, String> {
        let metadata = serde_json::json!({
            "bundle_ok": true,
            "inputs": inputs.iter().map(|input| &input.summary).collect::<Vec<_>>(),
            "statistics": statistics,
        })
        .to_string();
        self.encode(kind, metadata.as_bytes(), chinese_word_model)
    }

    pub(super) fn encode(
        self,
        kind: Kind,
        metadata: &[u8],
        chinese_word_model: bool,
    ) -> Result<Compiled, String> {
        let sections = [
            metadata,
            &self.pool.bytes,
            &self.main.keys,
            &self.main.rows,
            &self.secondary.keys,
            &self.secondary.rows,
            &self.auxiliary,
        ];
        let bytes = if chinese_word_model {
            format::encode_chinese_word_model(self.vocabulary_crc, sections)
        } else {
            format::encode(kind, self.vocabulary_crc, sections)
        }
        .map_err(|err| err.to_string())?;
        Ok(Compiled { kind, bytes })
    }
}

pub(super) fn append(out: &mut Vec<u8>, fields: impl IntoIterator<Item = u32>) {
    for field in fields {
        out.extend_from_slice(&field.to_le_bytes());
    }
}

pub(super) fn size(len: usize) -> Result<u32, String> {
    u32::try_from(len).map_err(|_| "dictionary exceeds the format size limit".into())
}
