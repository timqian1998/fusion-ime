use std::{cmp::Ordering, ops::Range};

use super::{Error, read_u16, read_u32};

#[derive(Clone, Copy)]
pub(super) struct Pool<'a>(pub &'a [u8]);

impl<'a> Pool<'a> {
    pub fn bytes(self, offset: u32) -> Result<&'a [u8], Error> {
        let record = self
            .0
            .get(offset as usize..)
            .ok_or(Error::Malformed("pool offset"))?;
        let length = usize::from(read_u16(record, 0)?);
        record
            .get(2..2 + length)
            .ok_or(Error::Malformed("pool length"))
    }

    pub fn text(self, offset: u32) -> Result<&'a str, Error> {
        text(self.bytes(offset)?)
    }
}

pub(super) fn text(bytes: &[u8]) -> Result<&str, Error> {
    str::from_utf8(bytes).map_err(|_| Error::Malformed("UTF-8"))
}

#[derive(Clone, Copy)]
pub(super) struct Table<'a> {
    bytes: &'a [u8],
    width: usize,
}

impl<'a> Table<'a> {
    pub fn new(bytes: &'a [u8], width: usize) -> Result<Self, Error> {
        if (width == 0 && !bytes.is_empty()) || (width != 0 && !bytes.len().is_multiple_of(width)) {
            return Err(Error::Malformed("table width"));
        }
        Ok(Self {
            bytes,
            width: width.max(1),
        })
    }

    pub fn len(self) -> usize {
        self.bytes.len() / self.width
    }

    pub fn row(self, index: usize) -> Result<&'a [u8], Error> {
        self.bytes
            .chunks_exact(self.width)
            .nth(index)
            .ok_or(Error::Malformed("row index"))
    }

    pub fn fixed_rows<const WIDTH: usize>(self) -> &'a [[u8; WIDTH]] {
        debug_assert_eq!(self.width, WIDTH);
        self.bytes.as_chunks().0
    }

    fn rows(self, range: Range<usize>) -> Result<&'a [u8], Error> {
        if range.start >= range.end || range.end > self.len() {
            return Err(Error::Malformed("group row range"));
        }
        Ok(&self.bytes[range.start * self.width..range.end * self.width])
    }
}

#[derive(Clone, Copy)]
pub(super) struct Index<'a> {
    pub keys: Table<'a>,
    pub rows: Table<'a>,
    pub pool: Pool<'a>,
    pub inline_values: bool,
}

impl<'a> Index<'a> {
    fn key(self, index: usize) -> Result<&'a [u8], Error> {
        self.pool.bytes(read_u32(self.keys.row(index)?, 0)?)
    }

    pub fn by_text(self, query: &str, prefix: bool) -> Result<Hits<'a>, Error> {
        self.by_bytes(query.as_bytes(), prefix)
    }

    pub fn by_bytes(self, query: &[u8], prefix: bool) -> Result<Hits<'a>, Error> {
        let mut hits = self.search(prefix, |key| {
            if prefix && key.starts_with(query) {
                Ok(Ordering::Equal)
            } else {
                Ok(key.cmp(query))
            }
        })?;
        if prefix && !hits.groups.is_empty() {
            // Borrow the matched prefix from the dictionary so the iterator
            // can outlive the query. Recheck each group in the binary-search span.
            hits.prefix = self.key(hits.groups.start)?.get(..query.len());
        }
        Ok(hits)
    }

    pub fn has_prefix(self, prefix: &[u8]) -> Result<bool, Error> {
        let len = self.keys.len();
        let start = lower_bound(0..len, |i| Ok(self.key(i)? < prefix))?;
        Ok(start < len && self.key(start)?.starts_with(prefix))
    }

    pub fn has_longer_key(self, prefix: &[u8]) -> Result<bool, Error> {
        let len = self.keys.len();
        let start = lower_bound(0..len, |i| Ok(self.key(i)? <= prefix))?;
        Ok(start < len && self.key(start)?.starts_with(prefix))
    }

    pub fn exact_with_longer(self, key: &[u8]) -> Result<(Hits<'a>, bool), Error> {
        let len = self.keys.len();
        let start = lower_bound(0..len, |i| Ok(self.key(i)? < key))?;
        let end = if start < len && self.key(start)? == key {
            start + 1
        } else {
            start
        };
        let longer = end < len && self.key(end)?.starts_with(key);
        Ok((
            Hits {
                index: self,
                groups: start..end,
                rows: [].chunks_exact(self.row_width()),
                key: &[],
                prefix: None,
            },
            longer,
        ))
    }

    pub fn search(
        self,
        multi: bool,
        compare: impl Fn(&[u8]) -> Result<Ordering, Error>,
    ) -> Result<Hits<'a>, Error> {
        let len = self.keys.len();
        let compare_at = |i| compare(self.key(i)?);
        let start = lower_bound(0..len, |i| Ok(compare_at(i)?.is_lt()))?;
        let end = if start == len || !compare_at(start)?.is_eq() {
            start
        } else if multi {
            lower_bound(start + 1..len, |i| Ok(!compare_at(i)?.is_gt()))?
        } else {
            start + 1
        };
        Ok(Hits {
            index: self,
            groups: start..end,
            rows: [].chunks_exact(self.row_width()),
            key: &[],
            prefix: None,
        })
    }

    fn row_width(self) -> usize {
        if self.inline_values {
            4
        } else {
            self.rows.width
        }
    }

    fn group(self, i: usize) -> Result<(&'a [u8], &'a [u8]), Error> {
        let record = self.keys.row(i)?;
        let key = self.pool.bytes(read_u32(record, 0)?)?;
        if self.inline_values {
            return Ok((key, &record[4..]));
        }
        let start = read_u32(record, 4)? as usize;
        let end = self.group_start(i + 1)?;
        // Checking the adjacent boundaries prevents a corrupted start from
        // assigning unrelated rows to this group.
        if (i == 0 && start != 0)
            || (i > 0 && self.group_start(i - 1)? >= start)
            || (i + 1 < self.keys.len() && end >= self.group_start(i + 2)?)
        {
            return Err(Error::Malformed("group row order"));
        }
        Ok((key, self.rows.rows(start..end)?))
    }

    fn group_start(self, i: usize) -> Result<usize, Error> {
        if i == self.keys.len() {
            return Ok(self.rows.len());
        }
        Ok(read_u32(self.keys.row(i)?, 4)? as usize)
    }
}

pub(super) struct Hits<'a> {
    index: Index<'a>,
    groups: Range<usize>,
    rows: std::slice::ChunksExact<'a, u8>,
    key: &'a [u8],
    prefix: Option<&'a [u8]>,
}

impl<'a> Hits<'a> {
    /// Narrow a single group by a secondary sort key without changing row order.
    pub(super) fn narrow_group(
        mut self,
        compare: impl Fn(&[u8]) -> Result<Ordering, Error>,
    ) -> Result<Self, Error> {
        if let Some(group) = self.groups.next() {
            let (key, bytes) = self.index.group(group)?;
            let width = self.index.row_width();
            let rows = bytes.chunks_exact(width);
            let compare_at = |i: usize| compare(&bytes[i * width..][..width]);
            let start = lower_bound(0..rows.len(), |i| Ok(compare_at(i)?.is_lt()))?;
            let end = lower_bound(start..rows.len(), |i| Ok(!compare_at(i)?.is_gt()))?;
            self.key = key;
            self.rows = bytes[start * width..end * width].chunks_exact(width);
        }
        Ok(self)
    }
}

impl<'a> Iterator for Hits<'a> {
    type Item = Result<(&'a [u8], &'a [u8]), Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(row) = self.rows.next() {
            return Some(Ok((self.key, row)));
        }
        let group = self
            .index
            .group(self.groups.next()?)
            .and_then(|(key, bytes)| {
                if let Some(prefix) = self.prefix
                    && (!key.starts_with(prefix) || !self.key.is_empty() && key <= self.key)
                {
                    return Err(Error::Malformed("prefix key order"));
                }
                Ok((key, bytes))
            });
        match group {
            Ok((key, bytes)) => {
                self.key = key;
                self.rows = bytes.chunks_exact(self.index.row_width());
                self.rows.next().map(|row| Ok((key, row)))
            }
            Err(error) => {
                self.groups = 0..0;
                Some(Err(error))
            }
        }
    }
}

pub(super) fn lower_bound(
    mut range: Range<usize>,
    before: impl Fn(usize) -> Result<bool, Error>,
) -> Result<usize, Error> {
    while range.start < range.end {
        let mid = range.start + (range.end - range.start) / 2;
        if before(mid)? {
            range.start = mid + 1;
        } else {
            range.end = mid;
        }
    }
    Ok(range.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_boundaries_do_not_expand_a_group() {
        let keys: Vec<_> = [0u32, 0, 3, 4, 6, 2, 9, 3]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let index = Index {
            keys: Table::new(&keys, 8).unwrap(),
            rows: Table::new(&[0; 5], 1).unwrap(),
            pool: Pool(b"\x01\x00a\x01\x00b\x01\x00c\x01\x00d"),
            inline_values: false,
        };
        let mut hits = index.by_text("a", false).unwrap();
        assert_eq!(hits.next(), Some(Err(Error::Malformed("group row order"))));
        assert!(hits.next().is_none());
    }

    #[test]
    fn a_prefix_range_stops_at_an_unrelated_group() {
        let keys: Vec<_> = [0u32, 0, 4, 0, 8, 0, 12, 0, 16, 0, 20, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let index = Index {
            keys: Table::new(&keys, 8).unwrap(),
            rows: Table::new(&[], 0).unwrap(),
            pool: Pool(b"\x02\x00aa\x02\x00ab\x02\x00no\x02\x00ac\x02\x00ad\x02\x00zz"),
            inline_values: true,
        };
        let mut hits = index.by_text("a", true).unwrap();
        assert_eq!(hits.next().unwrap().unwrap().0, b"aa");
        assert_eq!(hits.next().unwrap().unwrap().0, b"ab");
        assert_eq!(hits.next(), Some(Err(Error::Malformed("prefix key order"))));
        assert!(hits.next().is_none());
    }
}
