//! Runs only on request:
//! `cargo test --release --target x86_64-unknown-linux-gnu -p desert-dispatch --test patch_real -- --ignored --nocapture`
//! (`just test-game` runs it with the rest).
//!
//! The apply oracle for the load-time patch (`desert_dispatch::patch`), over
//! every record of the game's own tables (`analysis/tables/`, or
//! `CD_TABLES`): plan the edits the loader hook would make, apply them to a
//! copy of the record, walk it again, and check that exactly the intended
//! fields moved to exactly the intended values and that **no other byte** of
//! the record changed. Skip-passes with a banner when the tables are absent.

use desert_core::dispatch_walk::{self, DropRow};
use desert_core::dropset_table::{self, RowGroup};
use desert_dispatch::config::Levers;
use desert_dispatch::patch::{self, Edit, Kinds, Value};

fn tables_dir() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("CD_TABLES") {
        return std::path::PathBuf::from(p);
    }
    std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../analysis/tables"))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// `(index, key, bytes)` of every record of `table` (the 26949954 header).
fn records(table: &str) -> Option<Vec<(usize, u32, Vec<u8>)>> {
    let dir = tables_dir();
    let header = std::fs::read(dir.join(format!("{table}.staticinfoheader"))).ok()?;
    let body = std::fs::read(dir.join(format!("{table}.staticinfobody"))).ok()?;
    let count = u16::from_le_bytes(header.get(..2)?.try_into().ok()?) as usize;
    let mut at = 2usize;
    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        let key = u32_at(&header, at)?;
        let len = u32_at(&header, at + 4)? as usize;
        let start = u32_at(&header, at + 8 + len)? as usize;
        let size = u32_at(&header, at + 12 + len)? as usize;
        at += 16 + len;
        out.push((index, key, body.get(start..start + size)?.to_vec()));
    }
    Some(out)
}

fn skipped(what: &str) {
    assert!(std::env::var_os("CD_REQUIRE_TABLES").is_none(),
        "{what}: missing or invalid fixture in {}", tables_dir().display());
    let bar = "=".repeat(76);
    println!("\n{bar}\n!! SKIPPED: {what} DID NOT RUN. THIS TEST PROVED NOTHING. !!\n{bar}");
    println!("missing fixture: {}; run `just extract-tables`.\n{bar}\n", tables_dir().display());
}

/// Every byte outside the edits is the same in `a` and `b`, and the bytes the
/// edits name are the edits' `new` values.
fn only_the_edits_moved(a: &[u8], b: &[u8], edits: &[Edit], what: &str) {
    assert_eq!(a.len(), b.len());
    let mut touched = vec![false; a.len()];
    for e in edits {
        let w = match e.new {
            Value::U32(_) => 4,
            Value::I64(_) => 8,
        };
        for t in touched.iter_mut().skip(e.at).take(w) {
            *t = true;
        }
    }
    for (i, ((x, y), t)) in a.iter().zip(b).zip(&touched).enumerate() {
        if !t {
            assert_eq!(x, y, "{what}: byte {i} moved and no edit names it");
        }
    }
}

/// Speed=2, NoSkillRequirement, AnyOperatorCount over every mission of every
/// `factionnode` record.
#[test]
#[ignore]
fn every_mission_patches_to_exactly_the_wanted_values() {
    let Some(recs) = records("factionnode") else { return skipped("every_mission_patches_to_exactly_the_wanted_values") };
    let lev = Levers { speed: 2, clear_skill: true, any_operators: true, ..Levers::VANILLA };
    let (mut missions, mut edits, mut out_of_band) = (0usize, 0usize, 0usize);
    for (index, key, bytes) in &recs {
        let node = dispatch_walk::faction_node(bytes, *key, *index).expect("walks (dispatch_walk_real pins this)");
        let plan = patch::plan_node(&node, &lev);
        out_of_band += plan.out_of_band;
        edits += plan.edits.len();
        let mut b = bytes.clone();
        assert!(patch::apply(&mut b, &plan.edits), "{key}: an edit does not fit or does not find its old value");
        only_the_edits_moved(bytes, &b, &plan.edits, &format!("factionnode {key}"));
        let after = dispatch_walk::faction_node(&b, *key, *index).expect("a patched record still walks to its end");
        assert_eq!(after.missions.len(), node.missions.len());
        for (v, a) in node.missions.iter().zip(&after.missions) {
            missions += 1;
            let d = v.duration.map(|d| d.value).unwrap_or(0);
            assert_eq!(a.duration.map(|d| d.value), Some((d / 2).max(1)), "mission {}", v.key);
            assert_eq!(a.skill_req.value, patch::RAW_SKILL_NONE, "mission {}", v.key);
            assert_eq!(a.min_operators.value, 1, "mission {}", v.key);
            // Everything else the walk reads is untouched.
            assert_eq!(
                (a.key, a.group, a.steps, a.reward, a.reward_money, a.day, a.max_operators, a.combat_power, a.skill_stat),
                (v.key, v.group, v.steps, v.reward, v.reward_money, v.day, v.max_operators, v.combat_power, v.skill_stat)
            );
            assert_eq!((&a.leaves, a.conditions), (&v.leaves, v.conditions));
        }
        // Reverting is the vanilla bytes: nothing to plan.
        assert!(patch::plan_node(&node, &Levers::VANILLA).edits.is_empty());
    }
    println!("factionnode: {missions} missions patched with {edits} edits, {out_of_band} out of band");
    assert_eq!((missions, out_of_band), (939, 0));
    // Every mission's duration moves (all are even, at least 20), 149 lose a
    // skill, 246 a minimum above one.
    assert_eq!(edits, 939 + 149 + 246);
}

fn patch_row(index: usize, key: u32, bytes: &[u8], row: &DropRow, factor: u32, kinds: Kinds) -> Result<usize, String> {
    let plan = patch::plan_row(row, factor, kinds);
    let mut b = bytes.to_vec();
    assert!(patch::apply(&mut b, &plan.edits), "{key}: an edit does not fit or does not find its old value");
    only_the_edits_moved(bytes, &b, &plan.edits, &format!("dropsetinfo {key}"));
    let after = dispatch_walk::dropset(&b, key, index).map_err(|s| format!("{key}: a patched row stops walking: {s:?}"))?;
    assert_eq!((after.declared, after.total), (row.declared, row.total));
    let f = i64::from(factor);
    for ((s, v), (sa, a)) in row.entries.iter().zip(&after.entries) {
        assert_eq!((s, v.kind, v.weight, v.target), (sa, a.kind, a.weight, a.target));
        let moved = kinds.takes(v.kind) && desert_dispatch::node::amounts_in_band(v.min.value, v.max.value);
        let want = if moved { (v.min.value * f, v.max.value * f) } else { (v.min.value, v.max.value) };
        assert_eq!((a.min.value, a.max.value), want, "{key} slot {s} kind {}", v.kind);
    }
    Ok(plan.touched)
}

/// Every lever row at x2 (kind 0 only), every dispatch reward row at x2
/// (every kind but 13), and - as a stress of the walk and the patch alone -
/// every one of the 15421 rows at x3 both ways.
#[test]
#[ignore]
fn every_dropset_row_patches_to_exactly_the_wanted_values() {
    let Some(recs) = records("dropsetinfo") else { return skipped("every_dropset_row_patches_to_exactly_the_wanted_values") };
    let (mut lever, mut reward, mut pouch_entries) = (0usize, 0usize, 0usize);
    for (index, key, bytes) in &recs {
        let row = dispatch_walk::dropset(bytes, *key, *index).expect("walks (dispatch_walk_real pins this)");
        if let Some(t) = dropset_table::lookup(*key) {
            assert!(patch::check_lever_row(t, *key, &row).is_ok(), "lever row {key} fails its table check");
            let n = patch_row(*index, *key, bytes, &row, 2, Kinds::ItemsOnly).unwrap();
            if t.group == RowGroup::Pouch {
                pouch_entries += n;
            }
            lever += 1;
        }
        if dropset_table::is_dispatch_reward(*key) {
            assert!(patch::check_weights(&row).is_ok(), "reward row {key}");
            patch_row(*index, *key, bytes, &row, 2, Kinds::AllButNotAnItem).unwrap();
            reward += 1;
        }
        patch_row(*index, *key, bytes, &row, 3, Kinds::ItemsOnly).unwrap();
        patch_row(*index, *key, bytes, &row, 3, Kinds::AllButNotAnItem).unwrap();
    }
    println!("dropsetinfo: {lever} lever rows and {reward} reward rows patched at x2; all 15421 at x3");
    assert_eq!((lever, reward), (103, 221));
    assert_eq!(pouch_entries, 557, "the pouch rows' kind-0 entries, as gen-dropsets reports");
}

/// The offline proof for the materials slider. Check every byte of each node
/// against an independently computed, rounded-up percentage, including all
/// funds-only operations and the other levers' fields.
#[test]
#[ignore]
fn dispatch_materials_preserve_all_funds_and_unrelated_fields() {
    let Some(records) = records("factionnode") else { return skipped("dispatch materials") };
    assert_eq!(records.len(), 1120);
    let (mut missions, mut discounted, mut funds, mut materials) = (0, 0, 0, 0);
    for (index, key, bytes) in records {
        let node = dispatch_walk::faction_node(&bytes, key, index).unwrap();
        missions += node.missions.len();
        for m in &node.missions {
            assert!((1..=5).contains(&m.costs.len()));
            discounted += usize::from(m.costs.iter().any(|c| c.item != 11));
            for c in &m.costs {
                assert!(c.count.value > 0);
                match c.item {
                    11 => funds += 1,
                    12..=15 => materials += 1,
                    _ => panic!("unexpected resource {}", c.item),
                }
            }
        }
        for pct in [0, 1, 25, 50, 75, 90, 99] {
            let lev = Levers { material_reduction: pct, ..Levers::VANILLA };
            let plan = patch::plan_node(&node, &lev);
            assert!(plan.edits.is_empty());
            assert_eq!(plan.out_of_band, 0);
            let mut expected = node.clone();
            let mut n = 0;
            for m in &mut expected.missions {
                let mut changed = false;
                for c in &mut m.costs {
                    if c.item != 11 {
                        let want = (c.count.value * i64::from(100 - pct) + 99) / 100;
                        changed |= c.count.value != want;
                        c.count.value = want;
                    }
                }
                n += usize::from(changed);
            }
            assert_eq!(plan.touched, n);
            let mut copy = bytes.clone();
            for c in &plan.materials {
                assert!((12..=15).contains(&c.item));
                assert_eq!(u32_at(&copy, c.at - 12), Some(c.item));
                assert_eq!(copy[c.at..c.at + 8], c.old.to_le_bytes());
                copy[c.at..c.at + 8].copy_from_slice(&c.new.to_le_bytes());
            }
            assert_eq!(dispatch_walk::faction_node(&copy, key, index).unwrap(), expected);
            for m in &node.missions {
                for c in &m.costs {
                    if c.item == 11 { continue; }
                    let at = c.count.at;
                    copy[at..at + 8].copy_from_slice(&c.count.value.to_le_bytes());
                }
            }
            assert_eq!(copy, bytes);
        }
    }
    assert_eq!((missions, discounted, funds, materials), (939, 858, 904, 1744));
}
