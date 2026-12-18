//! The live path: when a lever moves mid-session, rewrite the missions and
//! dropset rows that are **parsed right now** to `vanilla x lever`, from the
//! vanilla [`crate::remember`] holds.
//!
//! Since 26949954 every record is loaded on demand and patched at load by the
//! hooks ([`crate::hook`]), so a record that is not loaded needs nothing: its
//! next load goes through the hook with the new levers. What this pass is for
//! is the records already parsed, which carry the levers they were loaded with
//! until the game frees them (30 s after their last access, which for a
//! faction node the player has open may be never). It is
//! `desert_harvest::gatherer::hook::reapply` for this subsystem, and runs on
//! this subsystem's thread, never on a game thread.
//!
//! # What this writes
//!
//! [`Ctx::put`] writes mission fields. [`entry`] updates paired reward amounts
//! through `safe::write_range`. Both paths write into parsed objects of
//! records that are loaded and pinned (below), at the offsets of
//! [`crate::node::parsed`], and nothing else:
//!
//! | Field | Type | Lever |
//! | --- | --- | --- |
//! | middle step `+0x08` (`STEP_DURATION`) | `u32` | `Speed` |
//! | material vector `+0x70`, row `+8` | `i64` | `MaterialReduction` for camp materials |
//! | operation `+0xA2` (`OP_SKILL_REQ`) | `u16` | `NoSkillRequirement`: the parsed `0xFFFF`, **never** `0` |
//! | operation `+0x90` (`OP_MIN_OPERATORS`) | `u32` | `AnyOperatorCount`: `1`, **never** `0` |
//! | dropset entry `+0x38` / `+0x40` (`ENTRY_AMOUNT_MIN` / `_MAX`) | `i64` each | `Rewards`, `Pouches`, `Breakables`: verified together by `desert_core::range` |
//!
//! Besides those, the pass stamps the expiry of each candidate entry through
//! `desert_core::manager::pin` (a write into the manager's permanent entry
//! array, not into a parsed object).
//!
//! Preview domains skip the live pass entirely, including expiry stamps.
//! Disabling a domain outside preview restores its remembered vanilla values.
//!
//! # The parsed offsets are unconfirmed in game, so every write is validated
//!
//! They were re-derived offline for 26949954 (`node::parsed`), and this path
//! has not run in game on that build: no dispatch lever was moved on either
//! launch of 2026-11-29. Before a field
//! is written: the record's own key (`+0x00`) is the remembered one, its
//! operation (or entry) count is the remembered one, the operation's key, its
//! step count, the entry's kind and weight are the remembered ones, and the
//! value there now is the remembered vanilla or something this plugin could
//! itself have written from it (`node::plan_mission` / `node::plan_entry`).
//! Anything else is counted and left alone.
//!
//! # Pin before writing
//!
//! The game's sweep frees a parsed object whose expiry has passed, on its own
//! thread. So a pass collects its candidates (entry key matches, object
//! loaded), pins them (`manager::pin`: stamp the expiry to never, wait 50 ms,
//! re-read the object pointer) and writes only into the objects still in
//! place.
//!
//! # The skill index
//!
//! The parsed requirement is a `Skill` **index**, the disk's a `Skill` key
//! (`desert_core::dispatch_walk`), so the remembered vanilla cannot be
//! written back as it is. The index a key resolves to is learned two ways: a
//! parsed object that still holds an index (not `0xFFFF`) holds the vanilla
//! one, since this plugin only ever writes `0xFFFF` there, and it is kept in
//! [`crate::remember`]; failing that, the `Skill` manager's entries are
//! scanned for the key (the reader's own key map resolves to the same index:
//! the 26361232 log's indices are the 26949954 header indices less the four
//! records that table grew by). When both are known and disagree it is
//! counted, and the learned one wins.

use std::collections::{BTreeMap, HashMap};

use crate::config::Levers;
use crate::materials::{self, Change};
use crate::node::{self, parsed, parsed::dropset, RewardPlan, VanillaEntry};
use crate::patch::Kinds;
use crate::remember::{self, RememberedMission, RememberedRow, RowKind, UNKNOWN};
use crate::{manager, safe};

/// A pinned node can still replace its operation or step array. Keep the
/// exact path used to plan the edits and verify it before each scalar write.
struct MissionPath<'a> {
    mission: &'a RememberedMission,
    ops: usize,
    op: usize,
    steps: usize,
}

impl MissionPath<'_> {
    fn current(&self, entries: usize, idx: usize, obj: usize, key: u32) -> bool {
        let m = self.mission;
        idx == m.node_idx as usize && key == m.node_key
            && manager::key(entries, idx) == Some(key)
            && manager::still_pinned(entries, idx, obj)
            && safe::read::<u32>(obj + parsed::REC_KEY) == Some(key)
            && safe::read::<u32>(obj + parsed::REC_OP_COUNT) == Some(m.node_missions)
            && safe::read_ptr(obj + parsed::REC_OPS) == Some(self.ops)
            && safe::read::<u32>(self.op + parsed::OP_KEY) == Some(m.key)
            && safe::read::<u32>(self.op + parsed::OP_STEP_COUNT) == Some(m.steps)
            && safe::read_ptr(self.op + parsed::OP_STEPS) == Some(self.steps)
    }
}

/// Pinned record and counters for the live pass.
struct Ctx {
    pin: Option<(usize, usize, usize, u32)>,
    /// Item manager slot and requested percentage, only on material edits.
    costs: Option<(usize, u32)>,
    written: usize,
    failed: usize,
}

impl Ctx {
    fn new() -> Self {
        Ctx { pin: None, costs: None, written: 0, failed: 0 }
    }

    fn put<T: safe::Scalar + PartialEq>(&mut self, path: &MissionPath<'_>, at: usize, expected: T, v: T) -> bool {
        if !self.pin.is_some_and(|(entries, idx, obj, key)| path.current(entries, idx, obj, key))
            || safe::read::<T>(at) != Some(expected)
        {
            self.failed += 1;
            return false;
        }
        // SAFETY: callers supply validated fields of pinned records.
        let ok = unsafe { safe::write(at, v) };
        if ok {
            self.written += 1;
        } else {
            self.failed += 1;
        }
        ok
    }
}

/// A guarded read of `len` bytes.
fn read_bytes(at: usize, len: usize) -> Option<Vec<u8>> {
    if !manager::plausible(at) {
        return None;
    }
    let mut b = vec![0u8; len];
    safe::read_into(at, &mut b).then_some(b)
}

/// `(count, entries)` of the manager in `slot`.
fn manager_at(slot: usize) -> Option<(usize, usize)> {
    manager::view(slot).map(|(c, e)| (c as usize, e))
}

/// What one live pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    /// False when the table's manager would not read: nothing was tried.
    pub manager: bool,
    /// Remembered records (nodes or rows) looked at.
    pub records: usize,
    /// Of those, not loaded right now: nothing to do, the hook applies the
    /// levers at their next load.
    pub not_loaded: usize,
    /// Loaded and still in place after the pin.
    pub pinned: usize,
    /// Missions (or entries) written to, and left unchanged.
    pub rewritten: usize,
    pub unchanged: usize,
    /// Scalars written.
    pub written: usize,
    /// Skips, by reason.
    pub moved: usize,
    pub key: usize,
    pub count: usize,
    pub read: usize,
    pub shape: usize,
    pub refused: usize,
    pub write_failed: usize,
    pub restored: usize,
    pub partial: usize,
    /// Missions whose cleared skill could not be put back: the parsed index is
    /// unknown (see the module docs). Reverted at their next load.
    pub skill_unknown: usize,
    /// The learned and the looked-up skill index disagreed.
    pub skill_disagree: usize,
}

impl Outcome {
    /// `"12 loaded (3 not loaded), 30 rewritten, 4 unchanged; 90 scalars
    /// written"`.
    pub fn summary(&self) -> String {
        format!(
            "{} remembered, {} loaded and pinned ({} not loaded), {} rewritten, {} unchanged; {} \
             scalars written",
            self.records, self.pinned, self.not_loaded, self.rewritten, self.unchanged, self.written
        )
    }

    /// The skip reasons, or `None` when nothing was skipped.
    pub fn warning(&self) -> Option<String> {
        if !self.manager {
            return Some("the manager would not read; nothing was re-applied".to_string());
        }
        let mut why = Vec::new();
        for (n, what) in [
            (self.moved, "evicted or replaced during the pin"),
            (self.key, "key mismatch"),
            (self.count, "count mismatch"),
            (self.read, "unreadable"),
            (self.shape, "step list or entry not the remembered shape"),
            (self.refused, "value not one this plugin could have written"),
            (self.write_failed, "write refused"),
            (self.restored, "range restored"),
            (self.partial, "range partial or unverified"),
            (self.skill_unknown, "cleared skill whose parsed index is unknown (reverts at its next load)"),
            (self.skill_disagree, "learned skill index disagrees with the Skill table"),
        ] {
            if n > 0 {
                why.push(format!("{what} {n}"));
            }
        }
        (!why.is_empty()).then(|| {
            format!("skipped: {}; the parsed layout (node::parsed) may not hold on this build", why.join(", "))
        })
    }
}

/// `Skill` key -> manager index, read off the `Skill` manager's entries.
fn skill_indices(skill_slot: Option<usize>) -> HashMap<u32, u16> {
    let mut out = HashMap::new();
    let Some((count, entries)) = skill_slot.and_then(manager_at) else { return out };
    for idx in 0..count.min(usize::from(u16::MAX)) {
        if let Some(k) = manager::key(entries, idx).filter(|&k| k != 0) {
            out.insert(k, idx as u16);
        }
    }
    out
}

/// Candidates `(index, object)` of records `(index, key)` that are loaded,
/// and how many were not.
fn candidates(entries: usize, count: usize, recs: &[(usize, u32)], out: &mut Outcome) -> Vec<(usize, usize)> {
    let mut c = Vec::new();
    for &(idx, key) in recs {
        if idx >= count || manager::key(entries, idx) != Some(key) {
            out.key += 1;
            continue;
        }
        match manager::slot(entries, idx) {
            manager::Slot::Loaded(obj) => c.push((idx, obj)),
            manager::Slot::Empty => out.not_loaded += 1,
            manager::Slot::Unreadable => out.read += 1,
        }
    }
    c
}

/// Re-apply `lev` to every remembered mission whose `factionnode` record is
/// loaded right now. `slot` is the `FactionNode` manager slot, `skill_slot`
/// the `Skill` one.
pub fn missions(slot: usize, skill_slot: Option<usize>, lev: Option<&Levers>, costs: Option<(usize, u32)>) -> Outcome {
    let mut out = Outcome::default();
    let Some((count, entries)) = manager_at(slot) else { return out };
    out.manager = true;
    let snap = remember::missions().snapshot();
    let mut by_node: BTreeMap<u32, Vec<&RememberedMission>> = BTreeMap::new();
    for m in &snap {
        if lev.is_none() && !m.costs.iter().any(|&(key, _)| key != materials::FUNDS) { continue; }
        by_node.entry(m.node_idx).or_default().push(m);
    }
    out.records = by_node.len();
    let recs: Vec<(usize, u32)> =
        by_node.iter().filter_map(|(idx, ms)| Some((*idx as usize, ms.first()?.node_key))).collect();
    let cands = candidates(entries, count, &recs, &mut out);
    // SAFETY: candidates checked the key and index against this permanent table.
    let pinned = unsafe { manager::pin(entries, &cands) };
    out.moved += cands.len().saturating_sub(pinned.len());
    out.pinned = pinned.len();
    let mut skills: Option<HashMap<u32, u16>> = None;
    let mut ctx = Ctx::new();
    ctx.costs = costs;
    for (idx, obj) in pinned {
        let Some(ms) = by_node.get(&(idx as u32)) else { continue };
        let Some(first) = ms.first() else { continue };
        if safe::read::<u32>(obj + parsed::REC_KEY) != Some(first.node_key) {
            out.key += 1;
            continue;
        }
        let ops = safe::read_ptr(obj + parsed::REC_OPS).filter(|&p| manager::plausible(p));
        let n = safe::read::<u32>(obj + parsed::REC_OP_COUNT);
        let (Some(ops), Some(n)) = (ops, n) else {
            out.read += 1;
            continue;
        };
        if n != first.node_missions {
            out.count += 1;
            continue;
        }
        ctx.pin = Some((entries, idx, obj, first.node_key));
        for m in ms {
            mission(&mut ctx, &mut out, &mut skills, skill_slot, ops, m, lev);
        }
    }
    out.written = ctx.written;
    out.write_failed += ctx.failed;
    out
}

/// One mission of a pinned node.
fn mission(
    ctx: &mut Ctx,
    out: &mut Outcome,
    skills: &mut Option<HashMap<u32, u16>>,
    skill_slot: Option<usize>,
    ops: usize,
    m: &RememberedMission,
    lev: Option<&Levers>,
) {
    if m.index >= m.node_missions || m.steps as usize <= parsed::DURATION_STEP {
        out.shape += 1;
        return;
    }
    let Some(op) = (m.index as usize).checked_mul(parsed::OP_STRIDE).and_then(|o| ops.checked_add(o)) else {
        out.read += 1;
        return;
    };
    let Some(f) = read_bytes(op, parsed::OP_STRIDE).and_then(|b| node::decode_operation(&b)) else {
        out.read += 1;
        return;
    };
    if f.key != m.key {
        out.key += 1;
        return;
    }
    let steps = safe::read_ptr(op + parsed::OP_STEPS).filter(|&p| manager::plausible(p));
    let nsteps = safe::read::<u32>(op + parsed::OP_STEP_COUNT);
    let (Some(steps), Some(nsteps), Some(van_dur)) = (steps, nsteps, m.duration) else {
        out.read += 1;
        return;
    };
    if nsteps != m.steps {
        out.shape += 1;
        return;
    }
    let path = MissionPath { mission: m, ops, op, steps };
    let changed = ctx.costs.is_some_and(|(slot, pct)| apply_costs(ctx, out, &path, slot, pct));
    let Some(lev) = lev else {
        if changed { out.rewritten += 1; } else { out.unchanged += 1; }
        return;
    };
    let dur_at = steps + parsed::DURATION_STEP * parsed::STEP_STRIDE + parsed::STEP_DURATION;
    let Some(cur_dur) = safe::read::<u32>(dur_at) else {
        out.read += 1;
        return;
    };
    // The vanilla parsed skill index.
    let van_skill = if m.skill_req == 0 {
        Some(parsed::SKILL_NONE)
    } else {
        let table = skills.get_or_insert_with(|| skill_indices(skill_slot)).get(&m.skill_req).copied();
        let learned = if m.parsed_skill != UNKNOWN {
            Some(m.parsed_skill as u16)
        } else if f.skill_req != parsed::SKILL_NONE {
            // Only `SKILL_NONE` is ever written here, so anything else is the
            // index the game resolved the key to.
            remember::missions().learn_skill(m.key, f.skill_req);
            Some(f.skill_req)
        } else {
            None
        };
        if let (Some(a), Some(b)) = (learned, table) {
            if a != b {
                out.skill_disagree += 1;
            }
        }
        learned.or(table)
    };
    if van_skill.is_none() && f.skill_req == parsed::SKILL_NONE && !lev.clear_skill {
        out.skill_unknown += 1;
    }
    let van = remember::Mission {
        key: m.key,
        duration_tenths: van_dur,
        // Unknown: plan against what is there, which leaves the field alone
        // unless the lever clears it.
        skill_req: van_skill.unwrap_or(f.skill_req),
        min_operators: m.min_operators,
    };
    let cur = remember::Mission { key: m.key, duration_tenths: cur_dur, skill_req: f.skill_req, min_operators: f.min_operators };
    let plan = node::plan_mission(van, cur, lev);
    if plan.refused > 0 {
        out.refused += 1;
    }
    if plan.writes() == 0 {
        if changed { out.rewritten += 1; } else { out.unchanged += 1; }
        return;
    }
    if let Some(v) = plan.duration {
        if !ctx.put(&path, dur_at, cur_dur, v) { return; }
    }
    if let Some(v) = plan.skill {
        if !ctx.put(&path, op + parsed::OP_SKILL_REQ, f.skill_req, v) { return; }
    }
    if let Some(v) = plan.min_operators {
        if !ctx.put(&path, op + parsed::OP_MIN_OPERATORS, f.min_operators, v) { return; }
    }
    out.rewritten += 1;
}

/// Resolve parsed item indices through the game's item table. Comparing the
/// index directly to a disk key could turn a funds row into a discount.
fn cost_key(slot: usize, row: usize) -> Option<u32> {
    let idx = safe::read::<u16>(row)?;
    let (count, entries) = manager::view(slot)?;
    if idx == u16::MAX || u32::from(idx) >= count { return None; }
    manager::key(entries, usize::from(idx))
}

fn apply_costs(ctx: &mut Ctx, out: &mut Outcome, path: &MissionPath<'_>, slot: usize, pct: u32) -> bool {
    use desert_core::range::Outcome as Batch;
    let costs = &path.mission.costs;
    if costs.is_empty() || costs.iter().all(|&(key, _)| key == materials::FUNDS) { return false; }
    let Some(base) = safe::read_ptr(path.op + parsed::OP_COSTS) else {
        out.read += 1;
        return false;
    };
    let count = costs.len();
    if count > desert_core::dispatch_walk::MAX_COSTS
        || safe::read::<u32>(path.op + parsed::OP_COST_COUNT) != Some(count as u32)
    {
        out.shape += 1;
        return false;
    }
    // A complete list must agree with one previous slider value. Reject
    // mixed, partially edited or unidentified lists before changing anything.
    let mut current = Vec::with_capacity(count);
    let mut changes = Vec::with_capacity(count);
    for (i, &(item, original)) in costs.iter().enumerate() {
        // At most five rows, with a plausible base and 32-byte stride.
        let row = base + i * parsed::COST_STRIDE;
        if cost_key(slot, row) != Some(item) {
            out.key += 1;
            return false;
        }
        let Some(old) = safe::read::<i64>(row + parsed::COST_AMOUNT) else {
            out.read += 1;
            return false;
        };
        current.push(old);
        let new = materials::amount(item, original, pct);
        if old != new {
            if item == materials::FUNDS { out.refused += 1; return false; }
            changes.push(Change { item, at: i * parsed::COST_STRIDE + parsed::COST_AMOUNT, old, new });
        }
    }
    if changes.is_empty() { return false; }
    if !(0..=crate::config::MATERIAL_MAX).any(|prior| {
        costs.iter().zip(&current).all(|(&(k, n), &v)| materials::amount(k, n, prior) == v)
    }) {
        out.refused += 1;
        return false;
    }
    let owned = |c: &Change| {
        ctx.pin.is_some_and(|(entries, idx, obj, key)| path.current(entries, idx, obj, key))
            && safe::read_ptr(path.op + parsed::OP_COSTS) == Some(base)
            && safe::read::<u32>(path.op + parsed::OP_COST_COUNT) == Some(count as u32)
            && c.at.checked_sub(parsed::COST_AMOUNT).and_then(|off| base.checked_add(off))
                .and_then(|row| cost_key(slot, row)) == Some(c.item)
    };
    // SAFETY: offsets are count fields in the pinned mission's verified
    // resource list. The callback checks the full path and item before each store.
    match unsafe { materials::write_costs(base, &changes, owned) } {
        Batch::Complete => { ctx.written += changes.len(); return true; }
        Batch::Refused => out.refused += 1,
        Batch::Restored => out.restored += 1,
        Batch::Partial => out.partial += 1,
    }
    false
}

/// Only selected row groups may be pinned or rewritten in this pass.
/// Some(1) restores vanilla, whereas None leaves even the expiry untouched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowFactors {
    pub rewards: Option<u32>,
    pub pouches: Option<u32>,
    pub breakables: Option<u32>,
}

impl RowFactors {
    fn lever_of(self, kind: RowKind) -> Option<(u32, Kinds)> {
        use desert_core::dropset_table::RowGroup;
        match kind {
            RowKind::Reward => Some((self.rewards?.max(1), Kinds::AllButNotAnItem)),
            RowKind::Lever(RowGroup::Pouch) => Some((self.pouches?.max(1), Kinds::ItemsOnly)),
            RowKind::Lever(RowGroup::Breakable) => Some((self.breakables?.max(1), Kinds::ItemsOnly)),
        }
    }
}

/// Re-apply the selected levers to currently loaded dropset rows.
pub(crate) fn rows(slot: usize, factors: RowFactors) -> Outcome {
    let mut out = Outcome::default();
    let Some((count, entries)) = manager_at(slot) else { return out };
    out.manager = true;
    let snap = remember::rows().snapshot_where(|kind| factors.lever_of(kind).is_some());
    out.records = snap.len();
    let by_idx: BTreeMap<u32, &RememberedRow> = snap.iter().map(|r| (r.idx, r)).collect();
    let recs: Vec<(usize, u32)> = snap.iter().map(|r| (r.idx as usize, r.key)).collect();
    let cands = candidates(entries, count, &recs, &mut out);
    // SAFETY: candidates checked the key and index against this permanent table.
    let pinned = unsafe { manager::pin(entries, &cands) };
    out.moved += cands.len().saturating_sub(pinned.len());
    out.pinned = pinned.len();
    let mut ctx = Ctx::new();
    for (idx, obj) in pinned {
        let Some(r) = by_idx.get(&(idx as u32)) else { continue };
        if safe::read::<u32>(obj + dropset::REC_KEY) != Some(r.key) {
            out.key += 1;
            continue;
        }
        let arr = safe::read_ptr(obj + dropset::ROW_ENTRIES).filter(|&p| manager::plausible(p));
        let n = safe::read::<u32>(obj + dropset::ROW_ENTRY_COUNT);
        let (Some(arr), Some(n)) = (arr, n) else {
            out.read += 1;
            continue;
        };
        if n != r.declared {
            out.count += 1;
            continue;
        }
        ctx.pin = Some((entries, idx, obj, r.key));
        let Some((factor, kinds)) = factors.lever_of(r.kind) else { continue };
        for e in r.entries.iter().filter(|e| kinds.takes(e.kind)) {
            entry(&mut ctx, &mut out, arr, e, factor);
        }
    }
    out.written = ctx.written;
    out.write_failed += ctx.failed;
    out
}

/// One entry of a pinned row.
fn entry(ctx: &mut Ctx, out: &mut Outcome, arr: usize, e: &remember::RowEntry, factor: u32) {
    if !node::amounts_in_band(e.min, e.max) {
        out.refused += 1;
        return;
    }
    let ptr_at = (e.slot as usize).checked_mul(dropset::ENTRY_PTR_STRIDE).and_then(|o| arr.checked_add(o));
    let Some(p) = ptr_at.and_then(safe::read_ptr).filter(|&p| manager::plausible(p)) else {
        out.read += 1;
        return;
    };
    let Some(cur) = read_bytes(p, dropset::ENTRY_RAW).and_then(|b| node::decode_entry(e.slot as usize, &b)) else {
        out.read += 1;
        return;
    };
    let van = VanillaEntry { kind: e.kind, weight: e.weight, min: e.min, max: e.max };
    match node::plan_entry(van, &cur, factor) {
        RewardPlan::Write { want_min, want_max } => {
            use desert_core::range::Outcome as Change;
            let owned = || ctx.pin.is_some_and(|(entries, idx, obj, key)| {
                manager::key(entries, idx) == Some(key) && manager::still_pinned(entries, idx, obj)
                    && safe::read_ptr(obj + dropset::ROW_ENTRIES) == Some(arr)
                    && ptr_at.and_then(safe::read_ptr) == Some(p)
                    && safe::read::<u8>(p + dropset::ENTRY_KIND) == Some(e.kind)
                    && safe::read::<i64>(p + dropset::ENTRY_WEIGHT) == Some(e.weight)
            });
            // SAFETY: the planner validated these fields. Each access rechecks the pinned
            // parent, entry pointer and remembered kind and weight.
            let result = unsafe {
                safe::write_range(
                    (p + dropset::ENTRY_AMOUNT_MIN, p + dropset::ENTRY_AMOUNT_MAX),
                    (cur.amount_min, cur.amount_max), (want_min, want_max), owned,
                )
            };
            match result {
                Change::Complete => {
                    ctx.written += usize::from(cur.amount_min != want_min) + usize::from(cur.amount_max != want_max);
                    out.rewritten += 1;
                }
                Change::Refused => ctx.failed += 1,
                Change::Restored => out.restored += 1,
                Change::Partial => out.partial += 1,
            }
        }
        RewardPlan::Unchanged | RewardPlan::NotAnItemDrop => out.unchanged += 1,
        RewardPlan::Mismatch => out.shape += 1,
        RewardPlan::Refused => out.refused += 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desert_core::dispatch_walk::{self, fixture};

    fn field(buf: &mut [u8], offset: usize, value: impl safe::Scalar) {
        let bytes = value.encode();
        let raw = bytes.as_ref();
        buf[offset..offset + raw.len()].copy_from_slice(raw);
    }

    #[test]
    fn live_mission_edits_recheck_each_link_and_the_planned_value() {
        let spec = fixture::MissionSpec {
            key: 51, duration: 160, min_operators: 3, skill_req: 66036, reward: 1015055, condition: true,
        };
        let record = fixture::faction_node(77, 0, &[fixture::MissionSpec { key: 50, ..spec }, spec]);
        let node = dispatch_walk::faction_node(&record, 77, 0).unwrap();
        let missions = remember::Missions::<8>::new();
        assert!(missions.remember(77, 0, 2, &node.missions[1]));
        let mut m = missions.snapshot().pop().unwrap();
        m.parsed_skill = 123;

        // The real guarded reads and writes run against this test's own buffers.
        let mut steps = vec![0u8; parsed::STEP_STRIDE * m.steps as usize];
        let duration = parsed::DURATION_STEP * parsed::STEP_STRIDE + parsed::STEP_DURATION;
        field(&mut steps, duration, 160u32);
        // Place the target second so an incorrect stride cannot pass at index zero.
        // Keep the fixture independent of the offsets used by the live writer.
        let mut rows = [[0x55u8; 0x100], [0u8; 0x100]];
        let ops = rows.as_mut_ptr() as usize;
        let [first, op] = &mut rows;
        field(op, 0x68, m.key);
        field(op, 0x08, steps.as_mut_ptr() as usize);
        field(op, 0x10, m.steps);
        field(op, 0xA0, 63u16); // bonus stat must survive skill changes
        field(op, 0xA2, 123u16);
        field(op, 0x90, 3u32);
        let mut rec = [0u8; parsed::REC_OP_COUNT + 4];
        field(&mut rec, parsed::REC_KEY, m.node_key);
        field(&mut rec, parsed::REC_OPS, ops);
        field(&mut rec, parsed::REC_OP_COUNT, m.node_missions);
        let mut entry = [0u8; manager::ENTRY_STRIDE];
        let obj = rec.as_mut_ptr() as usize;
        field(&mut entry, manager::ENTRY_KEY, m.node_key);
        field(&mut entry, manager::ENTRY_OBJECT, obj);
        field(&mut entry, manager::ENTRY_EXPIRY, manager::PINNED);
        let mut ctx = Ctx::new();
        ctx.pin = Some((entry.as_mut_ptr() as usize, 0, obj, m.node_key));
        let target = op.as_mut_ptr() as usize;
        let path = MissionPath { mission: &m, ops, op: target, steps: steps.as_mut_ptr() as usize };
        let at = path.steps + duration;
        let lev = Levers { speed: 2, clear_skill: true, any_operators: true, ..Levers::VANILLA };
        let mut out = Outcome::default();
        for (levers, dur, skill, min) in [(lev, 80, parsed::SKILL_NONE, 1), (Levers::VANILLA, 160, 123, 3)] {
            mission(&mut ctx, &mut out, &mut None, None, ops, &m, Some(&levers));
            assert_eq!(safe::read::<u32>(at), Some(dur));
            assert_eq!(safe::read::<u16>(target + 0xA0), Some(63));
            assert_eq!(safe::read::<u16>(target + 0xA2), Some(skill));
            assert_eq!(safe::read::<u32>(target + 0x90), Some(min));
        }
        assert_eq!((out.rewritten, ctx.written, ctx.failed), (2, 6, 0));

        // Material-only reloads use item keys, even with reordered indices.
        // A funds row and unrelated operation fields remain byte-identical.
        let mut items = [0u8; manager::ENTRY_STRIDE * 4];
        let mut mgr = [0u8; manager::MGR_COUNT + 4];
        field(&mut mgr, manager::MGR_COUNT, 4u32);
        field(&mut mgr, manager::MGR_ENTRIES, items.as_ptr() as usize);
        let slot = mgr.as_ptr() as usize;
        let item_slot = (&raw const slot) as usize;
        let mut costs = [0u8; 3 * parsed::COST_STRIDE];
        let base = costs.as_mut_ptr() as usize;
        field(op, 0x70, base);
        field(op, 0x78, 3u32);
        for (i, (idx, item, count)) in [(3u16, 11u32, 4000i64), (1, 12, 225), (2, 14, 120)].into_iter().enumerate() {
            field(&mut items, usize::from(idx) * manager::ENTRY_STRIDE, item);
            field(&mut costs, i * parsed::COST_STRIDE, idx);
            field(&mut costs, i * parsed::COST_STRIDE + 8, count);
        }
        let original = costs;
        let original_op = *op;
        let mut cost_ctx = Ctx::new();
        cost_ctx.pin = ctx.pin;
        let mut run = |percent| {
            cost_ctx.costs = Some((item_slot, percent));
            let mut result = Outcome::default();
            mission(&mut cost_ctx, &mut result, &mut None, None, ops, &m, None);
            result
        };
        for (pct, food, stone, changed) in [(50, 113i64, 60i64, 1), (50, 113, 60, 0), (75, 57, 30, 1), (0, 225, 120, 1)] {
            assert_eq!(run(pct).rewritten, changed);
            let mut expected = original;
            field(&mut expected, parsed::COST_STRIDE + 8, food);
            field(&mut expected, 2 * parsed::COST_STRIDE + 8, stone);
            assert_eq!(costs, expected);
            assert_eq!(*op, original_op);
            assert_eq!(*first, [0x55; 0x100]);
        }
        field(&mut items, 2 * manager::ENTRY_STRIDE, 11u32);
        assert_eq!(run(50).key, 1);
        assert_eq!(costs, original);
        field(&mut items, 2 * manager::ENTRY_STRIDE, 14u32);
        field(&mut costs, parsed::COST_STRIDE + 8, 113i64);
        assert_eq!(run(25).refused, 1, "mixed percentages");
        assert_eq!(safe::read::<i64>(base + 2 * parsed::COST_STRIDE + 8), Some(120));
        field(&mut costs, parsed::COST_STRIDE + 8, 225i64);
        field(op, 0x78, 4u32);
        assert_eq!(run(50).shape, 1);
        field(op, 0x78, 3u32);
        field(&mut entry, manager::ENTRY_EXPIRY, 0u64);
        assert_eq!(run(50).refused, 1);
        field(&mut entry, manager::ENTRY_EXPIRY, manager::PINNED);
        assert_eq!(costs, original);

        // Simulate replacement after planning, including identical copies
        // where checking just the keys, counts and field values would pass.
        let mut other_op = *op;
        let mut other_steps = steps.clone();
        let mut refused = || {
            assert!(!ctx.put(&path, at, 160u32, 80));
            assert_eq!(safe::read::<u32>(at), Some(160));
        };
        field(&mut rec, parsed::REC_OPS, other_op.as_mut_ptr() as usize);
        refused();
        field(&mut rec, parsed::REC_OPS, ops);
        field(op, parsed::OP_STEPS, other_steps.as_mut_ptr() as usize);
        refused();
        field(op, parsed::OP_STEPS, path.steps);
        let mut changed = |buf: &mut [u8], offset, original: u32| {
            field(buf, offset, original + 1);
            refused();
            field(buf, offset, original);
        };
        changed(&mut rec, parsed::REC_KEY, m.node_key);
        changed(&mut rec, parsed::REC_OP_COUNT, m.node_missions);
        changed(op, parsed::OP_KEY, m.key);
        changed(op, parsed::OP_STEP_COUNT, m.steps);
        field(&mut entry, manager::ENTRY_EXPIRY, 0u64);
        refused();
        field(&mut entry, manager::ENTRY_EXPIRY, manager::PINNED);
        field(&mut steps, duration, 155u32);
        assert!(!ctx.put(&path, at, 160u32, 80));
        assert_eq!(safe::read::<u32>(at), Some(155));
        assert_eq!((ctx.written, ctx.failed), (6, 8));
        assert!(ctx.put(&path, at, 155u32, 80));
    }
}
