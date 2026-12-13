//! `desert_tools::paz` and `desert_tools::staticinfo` against the installed
//! game's archives.
//!
//! Ignored by default: the game is not on a CI runner. `just tools-check-game`
//! runs every ignored test in this workspace, this file's with them.
//!
//! The oracle is `analysis/tables/`, the 272 static-info files `just
//! extract-tables` wrote on build 27311695 (270 on 26949954, 272 on 26636972, before
//! `frameeventattrgroupinfo` left the archive; 274 on 26480954, before
//! `detectdetailinfo` did): every one must come out of the archive byte for
//! byte. A table that has left the archive leaves its old copies in
//! `analysis/tables/` until they are deleted by hand; nothing here counts
//! them.

use std::path::PathBuf;

use desert_tools::paths;
use desert_tools::paz::{Archive, DEFAULT_GROUP};
use desert_tools::records;
use desert_tools::staticinfo::{self, BODY_EXT, HEADER_EXT, TABLE_DIR};

fn archive() -> Archive {
    let dir = paths::game_dir();
    Archive::open(&dir).unwrap_or_else(|e| panic!("no game archives at {}: {e:#}", dir.display()))
}

fn tables_dir() -> PathBuf {
    paths::repo_root().unwrap().join("analysis/tables")
}

#[test]
#[ignore = "needs the installed game's archives and analysis/tables/"]
fn every_static_info_file_matches_the_extracted_copy() {
    let a = archive();
    let g = a.group(DEFAULT_GROUP).unwrap();
    let oracle = tables_dir();
    let mut n = 0;
    for e in g.entries() {
        if e.dir != TABLE_DIR || !(e.name.ends_with(BODY_EXT) || e.name.ends_with(HEADER_EXT)) {
            continue;
        }
        let got = g.read(e).unwrap_or_else(|err| panic!("{}: {err:#}", e.path()));
        let want = std::fs::read(oracle.join(&e.name)).unwrap_or_else(|err| panic!("{}: {err}", e.name));
        assert!(got == want, "{} differs from analysis/tables/{}", e.path(), e.name);
        n += 1;
    }
    assert_eq!(n, 272); // 272 on 26636972, 274 on 26480954
}

#[test]
#[ignore = "needs the installed game's archives"]
fn gimmickinfo_entries_are_what_the_listing_says() {
    let a = archive();
    let (group, body) = a.find(&staticinfo::archive_path("gimmickinfo", BODY_EXT)).unwrap();
    assert_eq!(group, "0008");
    // 26949954: 17_018_417 bytes (the same 14222 records without their
    // names, with an index each and the drop conditions inline), compressed
    // to 1_307_332. 26636972: 17_664_283 bytes (8 records more, one byte
    // more per drop entry), compressed to 1_362_511. 26480954: the body grew 1082 bytes
    // (one record, 32 changed) to 17_622_309 and compressed to 1_361_087. On 26423880 it was the same size as on
    // 26361232, 17_621_227 bytes (336 bytes differ inside it), and compressed
    // to 1_360_869 (1_360_890 on 26361232).
    assert_eq!((body.flags, body.size, body.comp_size, body.paz()), (0x0802_0001, 17_005_921, 1_308_712, 1));
    assert_eq!((body.compression(), body.encryption()), (2, 0));
    let (_, header) = a.find(&staticinfo::archive_path("gimmickinfo", HEADER_EXT)).unwrap();
    // 26949954: the named header (`u16` count, then per record `u32 key,
    // u32 name_len, name, u32 offset, u32 size`), 740_581 bytes, and now
    // LZ4-compressed to 254_855. Through 26636972 it was stored: 14222 x 8 +
    // 2 = 113_746 (113_682 = 14210 x 8 + 2 through 26480954).
    assert_eq!((header.flags, header.size, header.comp_size), (0x0902_0001, 740_819, 254_968));
    assert_eq!(header.compression(), 2);
}

#[test]
#[ignore = "needs the installed game's archives"]
fn gimmickinfo_splits_into_its_records() {
    let a = archive();
    let t = staticinfo::read_from_archive(&a, "gimmickinfo").unwrap();
    let (shape, recs) = t.split_shape().unwrap();
    assert_eq!(shape.format, staticinfo::Format::Named);
    assert_eq!(recs.len(), 14222); // 14210 on 26361232..26480954
    // Record 0's own header names the key the offsets table gives it; on
    // 26949954 the record is `KeyOnly` and its name is the header file's.
    let rshape = records::probe(&t.body).expect("record header shape");
    assert_eq!(rshape, records::HeaderShape::KeyOnly);
    let h = records::header_at(&t.body, recs[0].offset, rshape).expect("record 0 header");
    assert_eq!(u64::from(h.key), recs[0].key);
    assert_eq!((recs[0].key, recs[0].name.as_str()), (0x055D_52BF, "pivotactor"));
    assert_eq!(recs.last().unwrap().end, t.body.len());
    // Every record opens with its key and its own index (`Table::rows`).
    assert_eq!(t.rows().unwrap().len(), 14222);

    // The extracted copy reads the same.
    let d = staticinfo::read_from_dir(&tables_dir(), "gimmickinfo").unwrap();
    assert!(d.body == t.body && d.header == t.header);
}

#[test]
#[ignore = "needs the installed game's archives"]
fn an_encrypted_entry_is_refused() {
    let a = archive();
    let err = a.read("gamedata/gamestring.binarystring").unwrap_err();
    assert!(err.to_string().contains("encrypted"), "{err:#}");
}

/// Every table the archive has, read from its extracted copy, splits by its
/// header and every record opens with the prefix the header gives it
/// (`staticinfo::Table::rows`). Only the archive's tables are counted, so a
/// copy left behind by a table that has gone (`frameeventattrgroupinfo` on
/// 26949954) does not change the answer.
#[test]
#[ignore = "needs the installed game's archives and analysis/tables/"]
fn every_extracted_table_splits() {
    let a = archive();
    let g = a.group(DEFAULT_GROUP).unwrap();
    let dir = tables_dir();
    let mut n = 0;
    let mut named = 0;
    let mut failed = Vec::new();
    for e in g.entries() {
        if e.dir != TABLE_DIR {
            continue;
        }
        let Some(table) = e.name.strip_suffix(BODY_EXT) else { continue };
        let t = staticinfo::read_from_dir(&dir, table).unwrap();
        match t.split_shape().and_then(|(shape, _)| t.rows().map(|_| shape)) {
            Ok(shape) => {
                n += 1;
                named += usize::from(shape.format == staticinfo::Format::Named);
            }
            Err(e) => failed.push(format!("{table}: {e:#}")),
        }
    }
    assert!(failed.is_empty(), "{} of {} tables do not split:\n{}", failed.len(), n + failed.len(), failed.join("\n"));
    // 135 on 26949954, every one with the named header; 136 on 26636972 and
    // 137 through 26480954, every one with the offsets header.
    assert_eq!((n, named), (136, 136));
}
