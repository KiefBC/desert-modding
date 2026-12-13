//! Runs only on request:
//! `cargo test --release --target x86_64-unknown-linux-gnu -p desert-core --test dispatch_walk_real -- --ignored --nocapture`
//! (`just test-game` runs it with the rest).
//!
//! The oracle for `desert_core::dispatch_walk`: every `factionnode` record and
//! every `dropsetinfo` row of the game's own tables, as `just extract-tables`
//! writes them into `analysis/tables/` (or `CD_TABLES`), walked to its last
//! byte through the plugin's copy of the walk, with the census of build
//! 26949954 pinned; and the generated `dropset_table` checked against those
//! walks. When the tables are absent each test prints a skip notice and
//! passes without proving anything, as `gimmick_real.rs` does.

use std::collections::{BTreeMap, BTreeSet};

use desert_core::dispatch_walk::{self, DropRow, FactionNode};
use desert_core::dropset_table;
use desert_core::walk::DROP_KIND_ITEM;

fn tables_dir() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("CD_TABLES") {
        return std::path::PathBuf::from(p);
    }
    std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../analysis/tables"))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// One record of a table: its index, key, name and bytes.
struct Rec {
    index: usize,
    key: u32,
    name: String,
    bytes: Vec<u8>,
}

/// The records of `table`, split by its 26949954 header (`u16` count, then
/// `{u32 key, u32 name_len, name, u32 offset, u32 size}` each), or `None`
/// when the table is not extracted.
fn records(table: &str) -> Option<Vec<Rec>> {
    let dir = tables_dir();
    let header = std::fs::read(dir.join(format!("{table}.staticinfoheader"))).ok()?;
    let body = std::fs::read(dir.join(format!("{table}.staticinfobody"))).ok()?;
    let count = u16::from_le_bytes(header.get(..2)?.try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(count);
    let (mut at, mut next) = (2usize, 0usize);
    for index in 0..count {
        let key = u32_at(&header, at)?;
        let len = u32_at(&header, at + 4)? as usize;
        let name = String::from_utf8_lossy(header.get(at + 8..at + 8 + len)?).into_owned();
        let start = u32_at(&header, at + 8 + len)? as usize;
        let size = u32_at(&header, at + 12 + len)? as usize;
        at += 16 + len;
        assert_eq!(start, next, "{table} record {index} does not follow the last");
        next = start + size;
        out.push(Rec { index, key, name, bytes: body.get(start..next)?.to_vec() });
    }
    assert_eq!((at, next), (header.len(), body.len()), "{table}: header and body do not tile");
    Some(out)
}

fn skipped(what: &str) {
    assert!(std::env::var_os("CD_REQUIRE_TABLES").is_none(),
        "{what}: missing or invalid fixture in {}", tables_dir().display());
    let bar = "=".repeat(76);
    println!("\n{bar}\n!! SKIPPED: {what} DID NOT RUN. THIS TEST PROVED NOTHING. !!\n{bar}");
    println!("missing fixture: {}/<table>.staticinfo{{header,body}}", tables_dir().display());
    println!("Run `just extract-tables` (CD_TABLES overrides the directory).\n{bar}\n");
}

fn walk_nodes(recs: &[Rec]) -> Vec<FactionNode> {
    let mut fails = Vec::new();
    let mut out = Vec::new();
    for r in recs {
        match dispatch_walk::faction_node(&r.bytes, r.key, r.index) {
            Ok(n) => out.push(n),
            Err(s) => fails.push(format!("{} {} ({} bytes): {} at {}", r.key, r.name, r.bytes.len(), s.what, s.at)),
        }
    }
    assert!(fails.is_empty(), "{} factionnode records fail the walk:\n{}", fails.len(), fails.join("\n"));
    out
}

fn walk_rows(recs: &[Rec]) -> Vec<DropRow> {
    let mut fails = Vec::new();
    let mut out = Vec::new();
    for r in recs {
        match dispatch_walk::dropset(&r.bytes, r.key, r.index) {
            Ok(n) => out.push(n),
            Err(s) => fails.push(format!("{} {} ({} bytes): {} at {}", r.key, r.name, r.bytes.len(), s.what, s.at)),
        }
    }
    let shown: Vec<&String> = fails.iter().take(20).collect();
    assert!(fails.is_empty(), "{} dropsetinfo rows fail the walk:\n{shown:?}", fails.len());
    out
}

fn histogram<T: Ord + Copy>(v: impl Iterator<Item = T>) -> BTreeMap<T, usize> {
    let mut m = BTreeMap::new();
    for x in v {
        *m.entry(x).or_insert(0) += 1;
    }
    m
}

/// Every `factionnode` record walks exactly to its end, and the mission
/// census of build 26949954 is what the plugin's census lines and
/// `desert_dispatch::node`'s constants say it is.
#[test]
#[ignore]
fn every_faction_node_walks_to_its_end() {
    let Some(recs) = records("factionnode") else { return skipped("every_faction_node_walks_to_its_end") };
    assert_eq!(recs.len(), 1120);
    let nodes = walk_nodes(&recs);
    let missions: Vec<_> = nodes.iter().flat_map(|n| n.missions.iter()).collect();
    assert_eq!(missions.len(), 939);
    assert_eq!(nodes.iter().filter(|n| !n.missions.is_empty()).count(), 705);
    // One mission per operation key: the remember table's identity.
    let keys: BTreeSet<u32> = missions.iter().map(|m| m.key).collect();
    assert_eq!(keys.len(), 939, "operation keys are unique");
    assert!(!keys.contains(&0), "no operation key is the remember table's free marker");
    // Three steps everywhere, the duration only on the middle one.
    assert!(missions.iter().all(|m| m.steps == 3));
    assert!(missions.iter().all(|m| m.other_steps == 0), "only the working step has a length");
    let durations: Vec<u32> = missions.iter().filter_map(|m| m.duration.map(|d| d.value)).collect();
    assert_eq!(durations.len(), 939);
    assert_eq!((durations.iter().min(), durations.iter().max()), (Some(&20), Some(&960)));
    assert!(durations.iter().all(|d| d % 10 == 0), "whole hours");
    // 49 over 24 h (DMM's list had 47 on the 936 missions of 25116796).
    assert_eq!(durations.iter().filter(|&&d| d > 240).count(), 49);
    // operationDay reads 1 on every mission: it is not the duration.
    assert!(missions.iter().all(|m| m.day == 1));
    let min_ops = histogram(missions.iter().map(|m| m.min_operators.value));
    assert_eq!(min_ops.get(&1), Some(&693));
    assert_eq!(min_ops.values().sum::<usize>() - 693, 246, "AnyOperatorCount changes 246 missions");
    assert!(missions.iter().all(|m| m.max_operators >= m.min_operators.value));
    // The skill requirement is a raw key, 0 = none: 149 gated over 13 keys.
    let skills = histogram(missions.iter().map(|m| m.skill_req.value).filter(|&k| k != 0));
    assert_eq!((skills.values().sum::<usize>(), skills.len()), (149, 13));
    assert_eq!(missions.iter().filter(|m| m.skill_stat != 0).count(), 234);
    // Reward sets: 246 missions name a rewardDropSetInfo row over 210 rows,
    // 18 a rewardDropMoney row over 13; 221 rows in all.
    let r1: BTreeSet<u32> = missions.iter().map(|m| m.reward).filter(|&k| k != 0).collect();
    let r2: BTreeSet<u32> = missions.iter().map(|m| m.reward_money).filter(|&k| k != 0).collect();
    assert_eq!(missions.iter().filter(|m| m.reward != 0).count(), 246);
    assert_eq!(missions.iter().filter(|m| m.reward_money != 0).count(), 18);
    assert_eq!((r1.len(), r2.len(), r1.union(&r2).count()), (210, 13, 221));
    let leaves: usize = missions.iter().map(|m| m.leaves_total).sum();
    let conds: usize = missions.iter().map(|m| m.conditions).sum();
    println!(
        "factionnode: 1120 records walked, 705 with missions, 939 missions; min operators {min_ops:?}; \
         skills {skills:?}; {conds} condition options over {leaves} leaves"
    );
    assert_eq!((conds, leaves), (1987, 4054));
}

/// Every `dropsetinfo` row walks exactly to its end.
#[test]
#[ignore]
fn every_dropset_row_walks_to_its_end() {
    let Some(recs) = records("dropsetinfo") else { return skipped("every_dropset_row_walks_to_its_end") };
    assert_eq!(recs.len(), 15421);
    let rows = walk_rows(&recs);
    let entries: usize = rows.iter().map(|r| r.entries.len()).sum();
    let conditioned = rows.iter().flat_map(|r| r.entries.iter()).filter(|(_, e)| e.conditions > 0).count();
    assert_eq!((entries, conditioned), (19468, 958));
    assert_eq!(rows.iter().filter(|r| r.entries.len() != r.declared).count(), 0, "no row has an absent entry");
    assert!(rows.iter().all(|r| r.weight_sum() == Some(r.total)), "every row's weights add up to totalDropRate");
    println!("dropsetinfo: 15421 rows walked, {entries} entries, {conditioned} conditioned");
}

/// `dropset_table`, generated from the same archive, against the walks: every
/// lever row is the row the table says (index, entry count, kind-0 amounts,
/// weights), and the dispatch reward key list is exactly what the walk of
/// `factionnode` names, with every reward row in the plugin's entry band.
#[test]
#[ignore]
fn the_generated_dropset_table_matches_the_walks() {
    let (Some(nrecs), Some(drecs)) = (records("factionnode"), records("dropsetinfo")) else {
        return skipped("the_generated_dropset_table_matches_the_walks");
    };
    let rows = walk_rows(&drecs);
    let by_key: BTreeMap<u32, (&Rec, &DropRow)> = drecs.iter().zip(rows.iter()).map(|(r, w)| (r.key, (r, w))).collect();
    let mut validated = 0;
    for t in dropset_table::ROWS {
        let (rec, row) = by_key.get(&t.key).copied().unwrap_or_else(|| panic!("lever row {} not in the table", t.key));
        assert_eq!(rec.index, usize::from(t.index), "{}", t.key);
        assert_eq!(row.declared, usize::from(t.entries), "{}", t.key);
        assert_eq!(row.amounts_of(DROP_KIND_ITEM), Some(t.item_amounts), "{}", t.key);
        assert_eq!(row.weight_sum(), Some(row.total), "{}", t.key);
        validated += 1;
    }
    assert_eq!(validated, 103);

    let nodes = walk_nodes(&nrecs);
    let named: BTreeSet<u32> = nodes
        .iter()
        .flat_map(|n| n.missions.iter())
        .flat_map(|m| [m.reward, m.reward_money])
        .filter(|k| by_key.contains_key(k))
        .collect();
    let listed: BTreeSet<u32> = dropset_table::DISPATCH_REWARD_KEYS.iter().copied().collect();
    assert_eq!(named, listed, "DISPATCH_REWARD_KEYS is what the dispatch missions name");
    assert_eq!(listed.len(), 221);
    let kinds = histogram(listed.iter().flat_map(|k| by_key[k].1.entries.iter().map(|(_, e)| e.kind)));
    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), vec![(0, 633), (1, 7), (4, 16), (6, 37), (13, 36)]);
    for k in &listed {
        let row = by_key[k].1;
        assert!(row.declared <= 64, "reward row {k} holds {} entries, past the remember band", row.declared);
        assert_eq!(row.weight_sum(), Some(row.total), "reward row {k}");
        assert!(dropset_table::lookup(*k).is_none(), "reward row {k} is a lever row too");
    }
}

/// The raw "no skill requirement" the load-time patch writes is key 0, which
/// no `Skill` record has, so the game's reader resolves it to the parsed
/// `0xFFFF`; and every key a mission requires is a `Skill` record.
#[test]
#[ignore]
fn the_raw_skill_none_is_no_skill_key() {
    let (Some(nrecs), Some(skills)) = (records("factionnode"), records("skill")) else {
        return skipped("the_raw_skill_none_is_no_skill_key");
    };
    assert_eq!(skills.len(), 2164);
    let keys: BTreeSet<u32> = skills.iter().map(|r| r.key).collect();
    assert!(!keys.contains(&0), "a Skill record has key 0");
    for m in walk_nodes(&nrecs).iter().flat_map(|n| n.missions.iter()) {
        if m.skill_req.value != 0 {
            assert!(keys.contains(&m.skill_req.value), "mission {} requires unknown skill {}", m.key, m.skill_req.value);
        }
    }
}
