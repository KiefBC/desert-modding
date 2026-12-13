//! The load-time patch, decided over a walked record: which raw bytes of a
//! `factionnode` record or a `dropsetinfo` row the loader hook rewrites, and
//! to what. Pure - plain values in, a list of `(offset, value)` edits out -
//! so every decision is a native unit test, and the apply oracle
//! (`crates/desert-dispatch/tests/patch_real.rs`) runs exactly this over every
//! record of the game's own tables.
//!
//! Every edit is computed from the bytes the disk holds, which are vanilla on
//! every load (the hook patches the buffer of one load, never the file), so a
//! record loaded a hundred times is patched to the same numbers a hundred
//! times. Nothing here reads what the last load wrote.
//!
//! # What may change
//!
//! | Lever | Raw field | Written | Never |
//! | --- | --- | --- | --- |
//! | `MaterialReduction` | resourceDataList count, i64 | rounded-up percentage remaining | Camp Funds |
//! | `Speed` | the middle step's `operationProgress`, `u32` tenths of an hour | `vanilla / Speed`, floored at one tenth | `0` |
//! | `NoSkillRequirement` | `needSkillInfo`, a `u32` `Skill` **key** | [`RAW_SKILL_NONE`] (`0`): the reader resolves it to the parsed `0xFFFF` | anything else |
//! | `AnyOperatorCount` | `needOperatorMinCount`, `u32` | `1` | `0` |
//! | `Rewards` | min and max of every entry but kind 13, `i64` each, in [`desert_core::dropset_table::DISPATCH_REWARD_KEYS`] rows | `vanilla x Rewards`, both halves | one half alone |
//! | `Pouches` / `Breakables` | min and max of every kind-0 entry, in `desert_core::dropset_table::ROWS` rows | `vanilla x factor`, both halves | one half alone |
//!
//! A mission whose duration or operator count is outside the band a real one
//! lives in, or an entry whose amounts are, is not edited at all and is
//! counted: the walk ended exactly, so the bytes are where they should be, but
//! a value out of band says they are not what the lever thinks they are.

use desert_core::dispatch_walk::{DropRow, FactionNode, Mission};
use desert_core::dropset_table::DropsetRow;
use desert_core::walk::DROP_KIND_ITEM;

use crate::config::Levers;
use crate::materials::{self, Change};
use crate::node::{self, parsed::dropset::ENTRY_KIND_NOT_AN_ITEM, DropRowRefusal};

/// The raw "no skill requirement": key `0`, which no `Skill` record has (2163
/// records on 26949954, the oracle test checks), so the reader stores its
/// `0xFFFF`. **The parsed `0xFFFF` is not the raw value**: writing `0xFFFF`
/// into the raw field would be a key the table does not have, which happens
/// to resolve the same way, and writing it is still wrong in principle; and
/// writing the parsed sentinel's opposite trap, a parsed `0`, is what makes a
/// mission unstartable (`node::parsed::OP_SKILL_REQ`).
pub const RAW_SKILL_NONE: u32 = 0;

/// Bytes the loader hooks ([`crate::hook`], Windows-only) steal from both
/// loaders' prologues: `mov [rsp+0x10],rbx` (5), `mov [rsp+0x20],r9` (5),
/// `mov [rsp+0x18],r8w` (6). Three whole instructions, no RIP-relative
/// operand, no branch, at least `desert_core::trampoline::MIN_STOLEN`
/// (`retarget prologue 530050 --stolen 16` and `5addc0` on 26949954). Here,
/// always compiled, so `tests/banking_real.rs` checks them against the exe.
pub const LOADER_STOLEN: usize = 16;
/// The bytes those must be, checked before patching: a wrong patch is a crash
/// to desktop, a refusal only a degraded plugin.
pub const LOADER_PROLOGUE: [u8; LOADER_STOLEN] =
    [0x48, 0x89, 0x5C, 0x24, 0x10, 0x4C, 0x89, 0x4C, 0x24, 0x20, 0x66, 0x44, 0x89, 0x44, 0x24, 0x18];

/// One raw scalar to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    U32(u32),
    I64(i64),
}

/// One edit: write `new` over `old` at byte `at` of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub old: Value,
    pub new: Value,
}

impl Edit {
    fn u32(at: usize, old: u32, new: u32) -> Self {
        Edit { at, old: Value::U32(old), new: Value::U32(new) }
    }

    fn i64(at: usize, old: i64, new: i64) -> Self {
        Edit { at, old: Value::I64(old), new: Value::I64(new) }
    }
}

/// What one record's plan holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub edits: Vec<Edit>,
    /// Independent 64-bit quantities, separate from paired reward ranges.
    pub materials: Vec<Change>,
    /// Missions (or entries) at least one edit is for.
    pub touched: usize,
    /// Missions (or entries) left alone because a vanilla value was out of
    /// band.
    pub out_of_band: usize,
}

/// Whether one walked mission's values look like a vanilla mission's: the
/// band `node::vanilla_mission_in_band` holds a parsed one to, raw.
fn mission_in_band(m: &Mission) -> bool {
    let d = m.duration.map_or(0, |d| d.value);
    node::vanilla_mission_in_band(crate::remember::Mission {
        key: m.key,
        duration_tenths: d,
        skill_req: node::parsed::SKILL_NONE,
        min_operators: m.min_operators.value,
    })
}

/// The edits `lev` asks of one `factionnode` record.
pub fn plan_node(node: &FactionNode, lev: &Levers) -> Plan {
    let mut plan = Plan::default();
    if lev.is_vanilla() {
        return plan;
    }
    for m in &node.missions {
        if !mission_in_band(m) {
            plan.out_of_band += 1;
            continue;
        }
        let before = plan.edits.len();
        if let Some(d) = m.duration {
            let want = lev.duration(d.value);
            if want != d.value {
                plan.edits.push(Edit::u32(d.at, d.value, want));
            }
        }
        if lev.clear_skill && m.skill_req.value != RAW_SKILL_NONE {
            plan.edits.push(Edit::u32(m.skill_req.at, m.skill_req.value, RAW_SKILL_NONE));
        }
        let want = lev.min_operators(m.min_operators.value);
        if want != m.min_operators.value && want != 0 {
            plan.edits.push(Edit::u32(m.min_operators.at, m.min_operators.value, want));
        }
        let initial = plan.materials.len();
        if lev.material_reduction != 0 {
            if materials::supported(&m.costs) {
                for c in &m.costs {
                    let old = c.count.value;
                    let new = materials::amount(c.item, old, lev.material_reduction);
                    if new != old {
                        plan.materials.push(Change { item: c.item, at: c.count.at, old, new });
                    }
                }
            } else {
                plan.out_of_band += 1;
            }
        }
        if plan.edits.len() > before || plan.materials.len() > initial {
            plan.touched += 1;
        }
    }
    plan
}

/// Which entries of a row a lever multiplies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    /// `Rewards`: every entry but kind 13 (`ENTRY_KIND_NOT_AN_ITEM`, which
    /// pays nothing), as the parsed-record write path did through 26636972.
    AllButNotAnItem,
    /// `Pouches` / `Breakables`: kind 0 (items) only; their rows also carry
    /// knowledge, characters and other kinds whose amount is not a quantity.
    ItemsOnly,
}

impl Kinds {
    /// Whether an entry of `kind` is multiplied.
    pub fn takes(self, kind: u8) -> bool {
        match self {
            Kinds::AllButNotAnItem => kind != ENTRY_KIND_NOT_AN_ITEM,
            Kinds::ItemsOnly => kind == DROP_KIND_ITEM,
        }
    }
}

/// The edits multiplying `row`'s amounts by `factor`: both halves of every
/// entry `kinds` takes, or neither.
pub fn plan_row(row: &DropRow, factor: u32, kinds: Kinds) -> Plan {
    let mut plan = Plan::default();
    if factor <= 1 {
        return plan;
    }
    let f = i64::from(factor);
    for (_, e) in &row.entries {
        if !kinds.takes(e.kind) {
            continue;
        }
        let (lo, hi) = (e.min.value, e.max.value);
        if !node::amounts_in_band(lo, hi) {
            plan.out_of_band += 1;
            continue;
        }
        // Scaling up only. Widen first so a refused second write still
        // leaves an ordered interval.
        plan.edits.push(Edit::i64(e.max.at, hi, hi.saturating_mul(f)));
        plan.edits.push(Edit::i64(e.min.at, lo, lo.saturating_mul(f)));
        plan.touched += 1;
    }
    plan
}

/// Is the walked row the row `desert_core::dropset_table` names? Its key and
/// index were checked by the walk's prefix; this is the entry count, the
/// kind-0 `sum(min + max)` and the weight total, the identities
/// `gen-dropsets` wrote into the table from the same archive.
pub fn check_lever_row(table: &DropsetRow, key: u32, row: &DropRow) -> Result<(), DropRowRefusal> {
    node::check_drop_row(table, key, row.declared, row.amounts_of(DROP_KIND_ITEM).unwrap_or(-1))?;
    check_weights(row)
}

/// The entry weights add up to `totalDropRate`: true of all 15420 rows of
/// 26949954, so a row where it fails was not read where the game reads it.
pub fn check_weights(row: &DropRow) -> Result<(), DropRowRefusal> {
    if row.weight_sum() == Some(row.total) {
        Ok(())
    } else {
        Err(DropRowRefusal::Weights)
    }
}

/// Apply `edits` to a copy of a record, as the hook does to the stream
/// buffer: for the tests and the apply oracle. `false` if an edit does not
/// fit or the bytes there are not its `old` value.
pub fn apply(rec: &mut [u8], edits: &[Edit]) -> bool {
    for e in edits {
        let ok = match (e.old, e.new) {
            (Value::U32(old), Value::U32(new)) => swap(rec, e.at, &old.to_le_bytes(), &new.to_le_bytes()),
            (Value::I64(old), Value::I64(new)) => swap(rec, e.at, &old.to_le_bytes(), &new.to_le_bytes()),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn swap(rec: &mut [u8], at: usize, old: &[u8], new: &[u8]) -> bool {
    let Some(end) = at.checked_add(old.len()) else { return false };
    match rec.get_mut(at..end) {
        Some(dst) if dst == old => {
            dst.copy_from_slice(new);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desert_core::dispatch_walk::{self, fixture, fixture::MissionSpec};

    fn spec(key: u32, duration: u32, min: u32, skill: u32) -> MissionSpec {
        MissionSpec { key, duration, min_operators: min, skill_req: skill, reward: 0, condition: false }
    }

    const ALL: Levers = Levers { speed: 4, rewards: 3, clear_skill: true, any_operators: true, material_reduction: 0 };

    #[test]
    fn malformed_or_unrecognised_requirements_skip_the_whole_list() {
        let bytes = fixture::faction_node(77, 0, &[spec(51, 160, 3, 66036)]);
        let node = desert_core::dispatch_walk::faction_node(&bytes, 77, 0).unwrap();
        let lev = Levers { material_reduction: 50, ..Levers::VANILLA };
        let plan = plan_node(&node, &lev);
        assert_eq!((plan.touched, plan.materials.len()), (1, 2));
        assert!(plan.edits.is_empty());
        let at = node.missions[0].costs[2].count.at;
        for (offset, value) in [(at - 12, 16), (at - 12, 12), (at - 8, 1), (at - 4, 1),
                                 (at, 0), (at + 8, 1), (at + 16, 1)] {
            let mut bad = bytes.clone();
            bad[offset] = value;
            let record = desert_core::dispatch_walk::faction_node(&bad, 77, 0).unwrap();
            assert!(plan_node(&record, &lev).materials.is_empty());
            assert!(!plan_node(&record, &ALL).edits.is_empty());
        }
    }

    #[test]
    fn vanilla_levers_plan_nothing() {
        let rec = fixture::faction_node(1, 0, &[spec(5, 160, 3, 66036)]);
        let n = dispatch_walk::faction_node(&rec, 1, 0).unwrap();
        assert_eq!(plan_node(&n, &Levers::VANILLA), Plan::default());
    }

    /// Every lever on, applied to the bytes and walked again: exactly the
    /// three fields moved, to exactly the values asked for.
    #[test]
    fn a_planned_node_rewalks_to_the_wanted_values() {
        let mut rec = fixture::faction_node(1, 0, &[spec(5, 160, 3, 66036), spec(6, 25, 1, 0)]);
        let before = rec.clone();
        let n = dispatch_walk::faction_node(&rec, 1, 0).unwrap();
        let plan = plan_node(&n, &ALL);
        assert_eq!((plan.touched, plan.out_of_band), (2, 0));
        // Mission 5: duration, skill, operators; mission 6: duration only (its
        // skill is already none, its minimum already 1).
        assert_eq!(plan.edits.len(), 4);
        assert!(apply(&mut rec, &plan.edits));
        let after = dispatch_walk::faction_node(&rec, 1, 0).unwrap();
        let (a, b) = (&after.missions[0], &after.missions[1]);
        assert_eq!((a.duration.map(|d| d.value), a.skill_req.value, a.min_operators.value), (Some(40), 0, 1));
        assert_eq!((b.duration.map(|d| d.value), b.skill_req.value, b.min_operators.value), (Some(6), 0, 1));
        let changed = before.iter().zip(&rec).filter(|(x, y)| x != y).count();
        assert!(changed <= 4 * 4, "only the edited fields moved ({changed} bytes)");
        // Applying the same plan again finds the new values, not the old.
        assert!(!apply(&mut rec, &plan.edits));
    }

    #[test]
    fn the_duration_floor_and_the_never_zero_rules_hold() {
        let rec = fixture::faction_node(1, 0, &[spec(5, 20, 0, 0)]);
        let n = dispatch_walk::faction_node(&rec, 1, 0).unwrap();
        let lev = Levers { speed: 100, ..ALL };
        let plan = plan_node(&n, &lev);
        let news: Vec<Value> = plan.edits.iter().map(|e| e.new).collect();
        // 20 / 100 floors at 1; a minimum of 0 goes to 1; no skill to clear.
        assert_eq!(news, vec![Value::U32(1), Value::U32(1)]);
    }

    #[test]
    fn an_out_of_band_mission_is_left_alone() {
        let rec = fixture::faction_node(1, 0, &[spec(5, 9_999_999, 3, 66036)]);
        let n = dispatch_walk::faction_node(&rec, 1, 0).unwrap();
        let plan = plan_node(&n, &ALL);
        assert_eq!((plan.edits.len(), plan.out_of_band), (0, 1));
    }

    #[test]
    fn rows_multiply_both_halves_of_the_kinds_asked_for() {
        let mut rec = fixture::dropset(9, 4, &[(true, 0, 600, 2, 5), (true, 6, 300, 100, 500), (true, 13, 100, 0, 0)]);
        let row = dispatch_walk::dropset(&rec, 9, 4).unwrap();
        let items = plan_row(&row, 3, Kinds::ItemsOnly);
        assert_eq!((items.edits.len(), items.touched), (2, 1));
        let rewards = plan_row(&row, 3, Kinds::AllButNotAnItem);
        assert_eq!((rewards.edits.len(), rewards.touched, rewards.out_of_band), (4, 2, 0));
        assert!(apply(&mut rec, &rewards.edits));
        let after = dispatch_walk::dropset(&rec, 9, 4).unwrap();
        let amounts: Vec<(i64, i64)> = after.entries.iter().map(|(_, e)| (e.min.value, e.max.value)).collect();
        assert_eq!(amounts, vec![(6, 15), (300, 1500), (0, 0)]);
        assert_eq!(after.total, row.total, "no weight moved");
        assert_eq!(plan_row(&row, 1, Kinds::AllButNotAnItem), Plan::default());
    }

    #[test]
    fn a_lever_row_is_checked_against_its_table_row() {
        let rec = fixture::dropset(9, 4, &[(true, 0, 600, 2, 5), (true, 6, 400, 100, 500)]);
        let row = dispatch_walk::dropset(&rec, 9, 4).unwrap();
        let table = DropsetRow {
            key: 9,
            index: 4,
            group: desert_core::dropset_table::RowGroup::Pouch,
            entries: 2,
            item_amounts: 7,
        };
        assert_eq!(check_lever_row(&table, 9, &row), Ok(()));
        assert_eq!(check_lever_row(&DropsetRow { item_amounts: 8, ..table }, 9, &row), Err(DropRowRefusal::Amounts));
        assert_eq!(check_lever_row(&DropsetRow { entries: 3, ..table }, 9, &row), Err(DropRowRefusal::Entries));
        assert_eq!(check_lever_row(&table, 10, &row), Err(DropRowRefusal::Key));
        let mut bad = row.clone();
        bad.total += 1;
        assert_eq!(check_weights(&bad), Err(DropRowRefusal::Weights));
    }
}
