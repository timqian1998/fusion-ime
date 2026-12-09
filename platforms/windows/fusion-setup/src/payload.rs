use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use windows::Win32::Security::Cryptography::*;
use windows::Win32::Storage::Compression::*;

use crate::Result;

pub const FILES: &[&str] = &[
    "fusion_tsf.dll",
    "x86/fusion_tsf.dll",
    "fusion-settings.exe",
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "third-party-attribution.zip",
    "dict/zh_lexicon.dict",
    "dict/zh_bigram.dict",
    "dict/ja_lexicon.dict",
    "dict/ja_kanji_mandarin.dict",
    "dict/loanwords.dict",
    "dict/en_words.dict",
    "dict/radical_aux.dict",
    "dict/ja_mixed.dict",
    "dict/en_bigram.dict",
    "dict/ja_bigram.dict",
    "fusion-setup.exe",
];
const CHUNK: usize = 1024 * 1024;
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"FIMEPK01";

fn bytes<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut value = [0; N];
    input.read_exact(&mut value)?;
    Ok(value)
}

fn payload_end(input: &mut (impl Read + Seek), end: u64) -> Result<u64> {
    input.seek(SeekFrom::Start(0x3c))?;
    let pe = u64::from(u32::from_le_bytes(bytes(input)?));
    input.seek(SeekFrom::Start(pe))?;
    if &bytes::<4>(input)? != b"PE\0\0" {
        return Err(crate::ui::BAD_PAYLOAD.into());
    }
    input.seek(SeekFrom::Start(pe + 24))?;
    if u16::from_le_bytes(bytes(input)?) != 0x20b {
        return Err(crate::ui::BAD_PAYLOAD.into());
    }
    // PE32+ Optional Header, data directory 4. Its address is a file offset.
    input.seek(SeekFrom::Start(pe + 24 + 112 + 4 * 8))?;
    let offset = u64::from(u32::from_le_bytes(bytes(input)?));
    let size = u64::from(u32::from_le_bytes(bytes(input)?));
    match (offset, size) {
        (0, 0) => Ok(end),
        (offset, size) if size != 0 && offset + size == end => Ok(offset),
        _ => Err(crate::ui::BAD_PAYLOAD.into()),
    }
}

struct Decompressor(DECOMPRESSOR_HANDLE);

impl Decompressor {
    fn new() -> Result<Self> {
        let mut handle = DECOMPRESSOR_HANDLE::default();
        unsafe { CreateDecompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, None, &mut handle)? };
        Ok(Self(handle))
    }

    fn read(&self, input: &mut impl Read, stored: &mut [u8], block: &mut [u8]) -> Result<()> {
        let length = u32::from_le_bytes(bytes(input)?) as usize;
        if length == 0 || length > block.len() {
            return Err(crate::ui::BAD_PAYLOAD.into());
        }
        if length == block.len() {
            input.read_exact(block)?;
        } else {
            let stored = &mut stored[..length];
            input.read_exact(stored)?;
            let mut written = 0;
            unsafe {
                Decompress(
                    self.0,
                    Some(stored.as_ptr().cast()),
                    stored.len(),
                    Some(block.as_mut_ptr().cast()),
                    block.len(),
                    Some(&mut written),
                )?;
            }
            if written != block.len() {
                return Err(crate::ui::BAD_PAYLOAD.into());
            }
        }
        Ok(())
    }
}

impl Drop for Decompressor {
    fn drop(&mut self) {
        let _ = unsafe { CloseDecompressor(self.0) };
    }
}

struct Hash(BCRYPT_HASH_HANDLE);

impl Hash {
    fn new() -> Result<Self> {
        let mut handle = BCRYPT_HASH_HANDLE::default();
        unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, None, None, 0).ok()? };
        Ok(Self(handle))
    }

    fn update(&self, block: &[u8]) -> Result<()> {
        unsafe { BCryptHashData(self.0, block, 0).ok()? };
        Ok(())
    }

    fn finish(self) -> Result<[u8; 32]> {
        let mut output = [0; 32];
        unsafe { BCryptFinishHash(self.0, &mut output, 0).ok()? };
        Ok(output)
    }
}

impl Drop for Hash {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

pub fn extract(executable: &Path, stage: &Path, progress: &impl Fn(u32)) -> Result<u64> {
    let file = File::open(executable)?;
    let end = file.metadata()?.len();
    let mut input = BufReader::new(file);
    let end = payload_end(&mut input, end)?;
    let trailer = end.checked_sub(24).ok_or(crate::ui::BAD_PAYLOAD)?;
    input.seek(SeekFrom::Start(trailer))?;
    let start = u64::from_le_bytes(bytes(&mut input)?);
    let length = u64::from_le_bytes(bytes(&mut input)?);
    if &bytes::<8>(&mut input)? != MAGIC
        || !start
            .checked_add(length)
            .is_some_and(|end| end <= trailer && trailer - end < 8)
    {
        return Err(crate::ui::BAD_PAYLOAD.into());
    }
    input.seek(SeekFrom::Start(start))?;
    let mut input = input.take(length);
    let decoder = Decompressor::new()?;
    let mut stored = vec![0; CHUNK];
    let mut block = vec![0; CHUNK];
    let mut total = 0;
    for name in FILES {
        let size = u64::from_le_bytes(bytes(&mut input)?);
        if size == 0 || size > MAX_FILE {
            return Err(crate::ui::BAD_PAYLOAD.into());
        }
        let expected = bytes::<32>(&mut input)?;
        let mut output = File::create_new(stage.join(name))?;
        let hash = Hash::new()?;
        let mut left = size;
        while left != 0 {
            let block = &mut block[..left.min(CHUNK as u64) as usize];
            decoder.read(&mut input, &mut stored, block)?;
            hash.update(block)?;
            output.write_all(block)?;
            left -= block.len() as u64;
            let decoded = length - input.limit();
            progress((decoded * 85 / length) as u32);
        }
        if hash.finish()? != expected {
            return Err(format!("{} {name}", crate::ui::BAD_PAYLOAD).into());
        }
        total += size;
    }
    if input.limit() != 0 {
        return Err(crate::ui::BAD_PAYLOAD.into());
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn finds_the_footer_before_a_certificate_table() {
        let mut image = vec![0; 544];
        image[0x3c..0x40].copy_from_slice(&64u32.to_le_bytes());
        image[64..68].copy_from_slice(b"PE\0\0");
        image[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        assert_eq!(payload_end(&mut Cursor::new(&image), 544).unwrap(), 544);
        image[232..236].copy_from_slice(&512u32.to_le_bytes());
        image[236..240].copy_from_slice(&32u32.to_le_bytes());
        assert_eq!(payload_end(&mut Cursor::new(&image), 544).unwrap(), 512);
        assert!(payload_end(&mut Cursor::new(&image), 543).is_err());
    }
}
