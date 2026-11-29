//! Where a static-info record's own fields start, in every shape the game has
//! used, and the `gimmickinfo` record header in particular.
//!
//! ```text
//! KeyFirst   u32 key, u32 name_len, name, 0x00                          through 25477059
//! NameFirst  u32 name_len, name, u32 key, 0x00, u32 path_len, path,     26361232 through 26636972
//!            u8 flag (0 or 1)
//! KeyOnly    u32 key, u32 index, 0x00, u32 path_len, path, u8 flag      26949954
//! ```
//!
//! That is `gimmickinfo`'s. Every other table has the same prefix with its own
//! key width and its own fields after it: through 26636972 `u32 name_len,
//! name, key` (the deserializer's `stringKey`, then `key`), on 26949954 `key,
//! u32 staticInfoIndex` (the record's index in the table; the name moved into
//! the header file, `crate::staticinfo`). [`prefix`] finds where those fields
//! start in either; the fields themselves did not move with the prefix. On
//! 26949954 the index equals the record's position in the header on every
//! record of all 135 tables.
//!
//! **The gimmickinfo shapes mirror `desert_core::gimmick::{HeaderShape,
//! parse_header_as}`**; `crates/tools/` does not depend on `desert-core`,
//! deliberately, and `crates/desert-core/tests/gimmick_real.rs` asserts the
//! same records off the same table body (14218 on 26636972 and 26949954, 14210
//! on 26361232..26480954).
//!
//! The shapes are told apart by probing the table's first record, never by
//! scanning for either: a strict `KeyFirst` scan of the 26361232 body finds
//! 36248 false headers, because every `NameFirst` path and nested string has a
//! `u32 len` in front of it. A `NameFirst` scan is exact (every record's header
//! validates and nothing else's does: 14210 hits, 14210 distinct keys). A
//! `KeyOnly` body has no name to scan for; its records come from the header
//! file, which says where every one starts.

/// Which header layout a `gimmickinfo` table body uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderShape {
    KeyFirst,
    NameFirst,
    KeyOnly,
}

/// One record header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// Where the record starts (its first header byte).
    pub off: usize,
    pub key: u32,
    /// Where the `u32` key sits: `off` for `KeyFirst` and `KeyOnly`,
    /// `off + 4 + name_len` for `NameFirst`.
    pub key_at: usize,
    /// Empty on `KeyOnly`: the name is in the table's header file.
    pub name: String,
    /// One past the header's last byte (the NUL, or the flag byte): where the
    /// record's fields start.
    pub body: usize,
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o.checked_add(4)?)?.try_into().ok()?))
}

fn printable(b: &[u8], at: usize, len: usize) -> Option<String> {
    let s = b.get(at..at.checked_add(len)?)?;
    s.iter().all(|c| (0x20..=0x7E).contains(c)).then(|| String::from_utf8_lossy(s).into_owned())
}

/// The `u8 0, u32 path_len, path, u8 flag` that follows the key (and on
/// `KeyOnly` the index) in both later shapes, starting at `at`: one past the
/// flag byte.
fn path_tail(b: &[u8], at: usize) -> Option<usize> {
    if *b.get(at)? != 0 {
        return None;
    }
    let plen = u32_at(b, at + 1)? as usize;
    if !(1..=255).contains(&plen) {
        return None;
    }
    let path = printable(b, at + 5, plen)?;
    if !path.starts_with('/') || *b.get(at + 5 + plen)? > 1 {
        return None;
    }
    Some(at + 6 + plen)
}

/// The header at `o` in exactly `shape`, validated strictly (the same rules
/// as `gimmick::parse_header_as`). `KeyOnly` does not check the index: a
/// record is parsed here without knowing where it sits in the table.
pub fn header_at(b: &[u8], o: usize, shape: HeaderShape) -> Option<Header> {
    match shape {
        HeaderShape::KeyFirst => {
            let key = u32_at(b, o)?;
            let len = u32_at(b, o + 4)? as usize;
            if !(1..=255).contains(&len) {
                return None;
            }
            let name = printable(b, o + 8, len)?;
            (*b.get(o + 8 + len)? == 0).then_some(Header { off: o, key, key_at: o, name, body: o + 9 + len })
        }
        HeaderShape::NameFirst => {
            let len = u32_at(b, o)? as usize;
            if !(1..=255).contains(&len) {
                return None;
            }
            let name = printable(b, o + 4, len)?;
            let k = o + 4 + len;
            let key = u32_at(b, k)?;
            let body = path_tail(b, k + 4)?;
            Some(Header { off: o, key, key_at: k, name, body })
        }
        HeaderShape::KeyOnly => {
            let key = u32_at(b, o)?;
            u32_at(b, o + 4)?;
            let body = path_tail(b, o + 8)?;
            Some(Header { off: o, key, key_at: o, name: String::new(), body })
        }
    }
}

/// The shape of the table body's first record: the one shape offset 0
/// validates as, `None` when none or more than one does.
pub fn probe(b: &[u8]) -> Option<HeaderShape> {
    let mut found = None;
    for shape in [HeaderShape::KeyFirst, HeaderShape::NameFirst, HeaderShape::KeyOnly] {
        if header_at(b, 0, shape).is_some() {
            if found.is_some() {
                return None;
            }
            found = Some(shape);
        }
    }
    found
}

/// Every `NameFirst` header in the body, ascending: every offset tried, so
/// nothing depends on having walked the previous record correctly.
pub fn name_first_headers(b: &[u8]) -> Vec<Header> {
    (0..b.len()).filter_map(|o| header_at(b, o, HeaderShape::NameFirst)).collect()
}

/// The start of any static-info record, whatever its table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefix {
    /// The name the record carries itself (`NameFirst`, through 26636972);
    /// `None` when it carries an index instead and the name is in the header.
    pub name: Option<String>,
    /// Where the key sits.
    pub key_at: usize,
    /// One past the key (`NameFirst`) or past the index after it (`KeyOnly`):
    /// where the record's own fields start, the same fields in both.
    pub fields: usize,
}

/// Where the fields of `rec` start, given what the table's header says about
/// it: its `key` (the low `key_width` bytes of it) and its `index`.
///
/// `KeyOnly` (26949954): the record opens with the key, then a `u32` equal to
/// `index`. `NameFirst`: a `u32` length, that many printable bytes, then the
/// key. The two cannot both hold unless a name's length bytes spell the key,
/// and `KeyOnly` is tried first.
pub fn prefix(rec: &[u8], key_width: usize, key: u64, index: usize) -> Option<Prefix> {
    let kw = key_width;
    let want = key.to_le_bytes();
    let want = want.get(..kw.min(8))?;
    let key_is = |at: usize| at.checked_add(kw.min(8)).and_then(|end| rec.get(at..end)) == Some(want);
    if key_is(0) && u32_at(rec, kw)? as usize == index {
        return Some(Prefix { name: None, key_at: 0, fields: kw + 4 });
    }
    let len = u32_at(rec, 0)? as usize;
    let name = rec.get(4..4usize.checked_add(len)?)?;
    if key_is(4 + len) {
        return Some(Prefix {
            name: Some(String::from_utf8_lossy(name).into_owned()),
            key_at: 4 + len,
            fields: 4 + len + kw,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nf(name: &str, key: u32, path: &str, flag: u8) -> Vec<u8> {
        let mut r = (name.len() as u32).to_le_bytes().to_vec();
        r.extend_from_slice(name.as_bytes());
        r.extend_from_slice(&key.to_le_bytes());
        r.push(0);
        r.extend_from_slice(&(path.len() as u32).to_le_bytes());
        r.extend_from_slice(path.as_bytes());
        r.push(flag);
        r
    }

    fn ko(key: u32, index: u32, path: &str, flag: u8) -> Vec<u8> {
        let mut r = key.to_le_bytes().to_vec();
        r.extend_from_slice(&index.to_le_bytes());
        r.push(0);
        r.extend_from_slice(&(path.len() as u32).to_le_bytes());
        r.extend_from_slice(path.as_bytes());
        r.push(flag);
        r
    }

    fn kf(key: u32, name: &str) -> Vec<u8> {
        let mut r = key.to_le_bytes().to_vec();
        r.extend_from_slice(&(name.len() as u32).to_le_bytes());
        r.extend_from_slice(name.as_bytes());
        r.push(0);
        r
    }

    #[test]
    fn all_shapes_parse_and_probe() {
        let mut t = nf("gimmick_well_0001_parts01", 1001081, "/object/cd_gimmick/00_common/well/x.prefab", 1);
        let len = t.len();
        t.extend_from_slice(&[0x02, 0, 0, 0]);
        let h = header_at(&t, 0, HeaderShape::NameFirst).unwrap();
        assert_eq!((h.key, h.key_at, h.body), (1001081, 4 + 25, len));
        assert_eq!(probe(&t), Some(HeaderShape::NameFirst));
        let old = kf(1001081, "gimmick_well_0001_parts01");
        assert_eq!(probe(&old), Some(HeaderShape::KeyFirst));
        assert_eq!(header_at(&old, 0, HeaderShape::KeyFirst).unwrap().body, old.len());
        let new = ko(0x055D_52BF, 0, "/object/pivotactor.prefab", 0);
        assert_eq!(probe(&new), Some(HeaderShape::KeyOnly));
        let h = header_at(&new, 0, HeaderShape::KeyOnly).unwrap();
        assert_eq!((h.key, h.key_at, h.body, h.name.as_str()), (0x055D_52BF, 0, new.len(), ""));
        assert_eq!(probe(&[0xFF; 16]), None);
    }

    #[test]
    fn the_name_first_walk_finds_each_record_once() {
        let mut t = nf("a_one", 10, "/object/a", 0);
        t.extend_from_slice(&[0x90; 7]);
        let second = t.len();
        t.extend(nf("b_two", 20, "/character/b", 1));
        let hs = name_first_headers(&t);
        assert_eq!(hs.iter().map(|h| (h.off, h.key)).collect::<Vec<_>>(), vec![(0, 10), (second, 20)]);
        // A path without its leading slash, or a flag of 2, is not a header.
        assert!(header_at(&nf("x", 1, "object", 0), 0, HeaderShape::NameFirst).is_none());
        assert!(header_at(&nf("x", 1, "/o", 2), 0, HeaderShape::NameFirst).is_none());
        assert!(header_at(&ko(1, 0, "/o", 2), 0, HeaderShape::KeyOnly).is_none());
    }

    #[test]
    fn prefix_finds_the_fields_in_both_shapes() {
        // 26949954: u16 key 0x0102, index 7, then the fields.
        let new = [0x02, 0x01, 7, 0, 0, 0, 0xAA];
        assert_eq!(prefix(&new, 2, 0x0102, 7), Some(Prefix { name: None, key_at: 0, fields: 6 }));
        // The wrong index is not a match.
        assert_eq!(prefix(&new, 2, 0x0102, 8), None);
        // Through 26636972: u32 name_len, name, u32 key, fields.
        let mut old = 3u32.to_le_bytes().to_vec();
        old.extend_from_slice(b"abc");
        old.extend_from_slice(&1000u32.to_le_bytes());
        old.push(0xAA);
        assert_eq!(prefix(&old, 4, 1000, 99), Some(Prefix { name: Some("abc".into()), key_at: 7, fields: 11 }));
        assert_eq!(prefix(&old, 4, 1001, 99), None);
    }
}
