//! Static-info tables as the archive stores them: one `<table>.staticinfobody`
//! (the raw record stream the record-loader hook patches) and one
//! `<table>.staticinfoheader` (the per-record index the hook's manager holds).
//!
//! ```text
//! named    count, then count x { key, u32 name_len, name, u32 offset, u32 size }   26949954
//! offsets  count, then count x { key, u32 body offset }                             through 26636972
//! ```
//!
//! **26949954 moved every record's name into the header** ([`Format::Named`]):
//! each entry carries the record's name (no terminator, empty on 85993
//! records, not always ASCII) and its size beside its offset, and the record
//! itself lost the `u32 name_len, name` it used to open with (the deserializer
//! field `stringKey` is gone from every class; `staticInfoIndex`, the record's
//! index in the table, took its place after the key; `crate::records`). All
//! 135 tables of that build use it; the offsets are ascending from 0 and each
//! `offset + size` is the next offset, the last one the body's length.
//! `frameeventattrgroupinfo`, the one table 26636972 had beyond those 135,
//! left the archive with that build. Through 26636972 every header was
//! [`Format::Offsets`] and the name was the record's first field.
//!
//! The count is a `u16`, `u32` or `u8` and the key 4, 2, 1, 8 or 12 bytes, per
//! table. On 26949954: `u16` count on 112 tables, `u32` on 22, `u8` on one
//! (`gamestartinfo`); `u32` key on 87, `u16` on 39, `u8` on 7, a `u64` on one
//! (`characterappearanceindexinfo`) and 12 bytes on one (`aieventtableinfo`).
//! (26361232's 137 tables: `u16` count on 114, `u32` on 22, `u8` on one; key
//! `u32` on 88, `u16` on 40, `u8` on 7, `u64` and 12 bytes on one each.)
//! [`split`] tries the named format first, then the offsets one, and within
//! each every count width and key width, keeping the first whose count makes
//! the header length exact with the offsets consistent with the body. For a
//! given count width only one key width fits on every real header; across
//! count widths a `u16` count is preferred, then `u32`, then `u8`, which
//! settles the one table that fits two ways in either format
//! (`autospawnfilterinfo`: a `u16` count and a `u8` key, or a `u8` count and a
//! `u16` key).

use std::path::Path;

use anyhow::{bail, Context, Result};

use crate::paz::Archive;

/// Where group `0008` keeps the tables.
pub const TABLE_DIR: &str = "gamedata/binarystaticinfo__/bin";
pub const BODY_EXT: &str = ".staticinfobody";
pub const HEADER_EXT: &str = ".staticinfoheader";

/// One record of a table: its index, key, name and byte range in the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub index: usize,
    /// The key's first (up to) 8 bytes, little-endian, zero-extended.
    pub key: u64,
    /// Bytes 8..12 of a 12-byte key, else 0.
    pub key_hi: u32,
    /// The record's name as the header carries it ([`Format::Named`], UTF-8
    /// read lossily; empty on many records). Always empty on a
    /// [`Format::Offsets`] header, where the name is inside the record.
    pub name: String,
    pub offset: usize,
    pub end: usize,
}

/// Which of the two header layouts a table uses; see the module comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `key, u32 name_len, name, u32 offset, u32 size`: 26949954.
    Named,
    /// `key, u32 offset`: through 26636972.
    Offsets,
}

/// How a header is laid out: its format and the width of its count and of
/// each key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub format: Format,
    pub count_width: usize,
    pub key_width: usize,
}

/// Count widths in order of preference; see the module comment.
const COUNT_WIDTHS: [usize; 3] = [2, 4, 1];
const KEY_WIDTHS: [usize; 5] = [4, 2, 1, 8, 12];

/// A table's two files.
#[derive(Debug, Clone)]
pub struct Table {
    pub body: Vec<u8>,
    pub header: Vec<u8>,
}

/// One record with its bytes and where its own fields start, which is what
/// the generators decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub index: usize,
    /// As [`Record::key`].
    pub key: u64,
    /// The header's name ([`Format::Named`]), else the record's own.
    pub name: String,
    /// The record's bytes.
    pub bytes: Vec<u8>,
    /// Where its fields start in `bytes`, past the key and the index (or past
    /// the name and the key): `crate::records::prefix`.
    pub fields: usize,
}

impl Table {
    pub fn split(&self) -> Result<Vec<Record>> {
        split(&self.header, &self.body)
    }

    pub fn split_shape(&self) -> Result<(Shape, Vec<Record>)> {
        split_shape(&self.header, &self.body)
    }

    /// Every record as a [`Row`]. Fails on the first record whose prefix
    /// does not hold: the key the header gives it and its index (or a name
    /// and that key).
    pub fn rows(&self) -> Result<Vec<Row>> {
        let (shape, recs) = self.split_shape()?;
        recs.into_iter()
            .map(|r| {
                let bytes = self.body.get(r.offset..r.end).with_context(|| format!("record {} out of range", r.index))?;
                let p = crate::records::prefix(bytes, shape.key_width, r.key, r.index).with_context(|| {
                    format!(
                        "record {} (key {}) opens with neither its key and index nor a name and its key",
                        r.index, r.key
                    )
                })?;
                Ok(Row { index: r.index, key: r.key, name: p.name.unwrap_or(r.name), bytes: bytes.to_vec(), fields: p.fields })
            })
            .collect()
    }
}

fn le(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |v, &c| (v << 8) | u64::from(c))
}

/// `(key, key_hi)` out of a `kw`-byte key.
fn key_of(k: &[u8]) -> (u64, u32) {
    let lo = &k[..k.len().min(8)];
    let hi = &k[k.len().min(8)..];
    (le(lo), le(hi) as u32)
}

/// The records of a [`Format::Offsets`] header for `count_width`/`kw`, if it
/// fits.
fn records_offsets(header: &[u8], body_len: usize, start: usize, kw: usize) -> Option<Vec<Record>> {
    let w = kw + 4;
    let rest = header.len().checked_sub(start)?;
    if rest % w != 0 {
        return None;
    }
    let n = rest / w;
    if n == 0 || le(header.get(..start)?) != n as u64 {
        return None;
    }
    let mut recs = Vec::with_capacity(n);
    for i in 0..n {
        let e = header.get(start + w * i..start + w * (i + 1))?;
        let (key, key_hi) = key_of(e.get(..kw)?);
        let offset = le(e.get(kw..)?) as usize;
        recs.push(Record { index: i, key, key_hi, name: String::new(), offset, end: 0 });
    }
    let ascending = recs.windows(2).all(|p| p[0].offset < p[1].offset);
    if !ascending || recs[0].offset != 0 || recs[n - 1].offset >= body_len {
        return None;
    }
    for i in 0..n {
        recs[i].end = recs.get(i + 1).map_or(body_len, |r| r.offset);
    }
    Some(recs)
}

/// The records of a [`Format::Named`] header, if it fits: the count, then
/// exactly `count` entries and nothing after them, each record starting where
/// the previous one ended, the first at 0 and the last ending at the body's
/// end, none empty.
fn records_named(header: &[u8], body_len: usize, start: usize, kw: usize) -> Option<Vec<Record>> {
    let n = le(header.get(..start)?) as usize;
    if n == 0 || n > header.len() {
        return None;
    }
    let mut recs = Vec::with_capacity(n);
    let mut o = start;
    let mut next = 0usize;
    for i in 0..n {
        let (key, key_hi) = key_of(header.get(o..o.checked_add(kw)?)?);
        o += kw;
        let len = le(header.get(o..o + 4)?) as usize;
        o += 4;
        let name = header.get(o..o.checked_add(len)?)?;
        o += len;
        let offset = le(header.get(o..o + 4)?) as usize;
        let size = le(header.get(o + 4..o + 8)?) as usize;
        o += 8;
        if offset != next || size == 0 {
            return None;
        }
        next = offset.checked_add(size)?;
        recs.push(Record { index: i, key, key_hi, name: String::from_utf8_lossy(name).into_owned(), offset, end: next });
    }
    (o == header.len() && next == body_len).then_some(recs)
}

/// The records for `shape`, if the header fits it.
fn records(header: &[u8], body_len: usize, shape: Shape) -> Option<Vec<Record>> {
    match shape.format {
        Format::Named => records_named(header, body_len, shape.count_width, shape.key_width),
        Format::Offsets => records_offsets(header, body_len, shape.count_width, shape.key_width),
    }
}

/// Split a table body into records by its header, and say which header shape
/// it used.
pub fn split_shape(header: &[u8], body: &[u8]) -> Result<(Shape, Vec<Record>)> {
    for format in [Format::Named, Format::Offsets] {
        for count_width in COUNT_WIDTHS {
            for key_width in KEY_WIDTHS {
                let shape = Shape { format, count_width, key_width };
                if let Some(recs) = records(header, body.len(), shape) {
                    return Ok((shape, recs));
                }
            }
        }
    }
    bail!(
        "header shape not recognised ({} header bytes, {} body bytes): neither the named nor the offsets format fits any count width (u16, u32, u8) and key width (1, 2, 4, 8, 12)",
        header.len(),
        body.len()
    )
}

/// Split a table body into records by its header.
pub fn split(header: &[u8], body: &[u8]) -> Result<Vec<Record>> {
    split_shape(header, body).map(|(_, r)| r)
}

/// The archive path of one of `table`'s files, `ext` being [`BODY_EXT`] or
/// [`HEADER_EXT`].
pub fn archive_path(table: &str, ext: &str) -> String {
    format!("{TABLE_DIR}/{table}{ext}")
}

/// Read `table` out of the archive.
pub fn read_from_archive(archive: &Archive, table: &str) -> Result<Table> {
    Ok(Table {
        body: archive.read(&archive_path(table, BODY_EXT))?,
        header: archive.read(&archive_path(table, HEADER_EXT))?,
    })
}

/// Read `table` from a directory of extracted copies (`<dir>/<table>.staticinfobody`).
pub fn read_from_dir(dir: &Path, table: &str) -> Result<Table> {
    let read = |ext: &str| {
        let p = dir.join(format!("{table}{ext}"));
        std::fs::read(&p).with_context(|| format!("cannot read {}", p.display()))
    };
    Ok(Table { body: read(BODY_EXT)?, header: read(HEADER_EXT)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(count_width: usize, key_width: usize, ents: &[(u128, u32)]) -> Vec<u8> {
        let mut h = (ents.len() as u64).to_le_bytes()[..count_width].to_vec();
        for (k, o) in ents {
            h.extend_from_slice(&k.to_le_bytes()[..key_width]);
            h.extend_from_slice(&o.to_le_bytes());
        }
        h
    }

    /// A named header over `(key, name, size)` entries laid end to end.
    fn named(count_width: usize, key_width: usize, ents: &[(u128, &str, u32)]) -> Vec<u8> {
        let mut h = (ents.len() as u64).to_le_bytes()[..count_width].to_vec();
        let mut off = 0u32;
        for (k, name, size) in ents {
            h.extend_from_slice(&k.to_le_bytes()[..key_width]);
            h.extend_from_slice(&(name.len() as u32).to_le_bytes());
            h.extend_from_slice(name.as_bytes());
            h.extend_from_slice(&off.to_le_bytes());
            h.extend_from_slice(&size.to_le_bytes());
            off += size;
        }
        h
    }

    fn rec(index: usize, key: u64, name: &str, offset: usize, end: usize) -> Record {
        Record { index, key, key_hi: 0, name: name.into(), offset, end }
    }

    #[test]
    fn both_count_widths_split() {
        let body = vec![0u8; 30];
        let ents = [(7, 0), (9, 10), (11, 25)];
        for w in [2, 4] {
            let (shape, recs) = split_shape(&header(w, 4, &ents), &body).unwrap();
            assert_eq!(shape, Shape { format: Format::Offsets, count_width: w, key_width: 4 });
            assert_eq!(recs.len(), 3);
            assert_eq!(recs[0], rec(0, 7, "", 0, 10));
            assert_eq!(recs[2], rec(2, 11, "", 25, 30));
        }
    }

    #[test]
    fn named_headers_split_and_carry_the_names() {
        let body = vec![0u8; 30];
        let ents = [(7, "pivotactor", 10), (9, "", 15), (11, "Clear", 5)];
        for w in [2, 4] {
            let (shape, recs) = split_shape(&named(w, 4, &ents), &body).unwrap();
            assert_eq!(shape, Shape { format: Format::Named, count_width: w, key_width: 4 });
            assert_eq!(recs, vec![rec(0, 7, "pivotactor", 0, 10), rec(1, 9, "", 10, 25), rec(2, 11, "Clear", 25, 30)]);
        }
        // gamestartinfo's: a u8 count and a u8 key.
        let (shape, _) = split_shape(&named(1, 1, &[(0x40, "x", 30)]), &body).unwrap();
        assert_eq!(shape, Shape { format: Format::Named, count_width: 1, key_width: 1 });
        // autospawnfilterinfo's fits u16/u8 and u8/u16; the u16 count wins.
        let (shape, recs) = split_shape(&named(2, 1, &[(0x40, "Filter", 30)]), &body).unwrap();
        assert_eq!((shape.count_width, shape.key_width, recs[0].key), (2, 1, 0x40));
        let big = 0x0102_0304_0506_0708_090A_0B0C_u128;
        let recs = split(&named(2, 12, &[(big, "ai", 30)]), &body).unwrap();
        assert_eq!((recs[0].key, recs[0].key_hi), (0x0506_0708_090A_0B0C, 0x0102_0304));
    }

    #[test]
    fn bad_named_headers_are_errors() {
        let body = vec![0u8; 30];
        // Sizes that stop short of the body, run past it, or leave a gap.
        assert!(split(&named(2, 4, &[(1, "a", 10), (2, "b", 10)]), &body).is_err());
        assert!(split(&named(2, 4, &[(1, "a", 10), (2, "b", 25)]), &body).is_err());
        let mut h = named(2, 4, &[(1, "a", 10), (2, "b", 20)]);
        let at = h.len() - 8;
        h[at] = 11; // the second record now starts at 11, after a gap
        assert!(split(&h, &body).is_err());
        // Trailing bytes after the last entry.
        let mut h = named(2, 4, &[(1, "a", 30)]);
        h.push(0);
        assert!(split(&h, &body).is_err());
    }

    #[test]
    fn other_key_widths_split() {
        let body = vec![0u8; 30];
        for kw in [1, 2, 8] {
            let (shape, recs) = split_shape(&header(2, kw, &[(0x40, 0), (0x41, 12)]), &body).unwrap();
            assert_eq!(shape.key_width, kw);
            assert_eq!((recs[1].key, recs[1].offset, recs[1].end), (0x41, 12, 30));
        }
        let big = 0x0102_0304_0506_0708_090A_0B0C_u128;
        let recs = split(&header(2, 12, &[(big, 0)]), &body).unwrap();
        assert_eq!((recs[0].key, recs[0].key_hi), (0x0506_0708_090A_0B0C, 0x0102_0304));
        // gamestartinfo's header exactly: a u8 count and a u8 key.
        let (shape, _) = split_shape(&[1, 0x40, 0, 0, 0, 0], &body).unwrap();
        assert_eq!(shape, Shape { format: Format::Offsets, count_width: 1, key_width: 1 });
        // autospawnfilterinfo's: fits u8/u16 and u16/u8; the u16 count wins.
        let (shape, recs) = split_shape(&[1, 0, 0x40, 0, 0, 0, 0], &body).unwrap();
        assert_eq!(shape, Shape { format: Format::Offsets, count_width: 2, key_width: 1 });
        assert_eq!(recs[0].key, 0x40);
    }

    #[test]
    fn bad_headers_are_errors() {
        let body = vec![0u8; 30];
        // Not ascending, not starting at 0, last offset past the body.
        assert!(split(&header(4, 4, &[(1, 0), (2, 10), (3, 10)]), &body).is_err());
        assert!(split(&header(4, 4, &[(1, 4), (2, 10)]), &body).is_err());
        assert!(split(&header(2, 4, &[(1, 0), (2, 30)]), &body).is_err());
        // A count that disagrees with the length, and a truncated header.
        let mut h = header(4, 4, &[(1, 0), (2, 10)]);
        h[0] = 3;
        assert!(split(&h, &body).is_err());
        assert!(split(&[1], &body).is_err());
        assert!(split(&[], &body).is_err());
    }
}
