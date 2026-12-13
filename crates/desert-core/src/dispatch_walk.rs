//! The two record walks `desert-dispatch` patches at load time: a
//! `factionnode` record (its dispatch missions) and a `dropsetinfo` row, each
//! walked from its prefix to its **last byte**, on the raw bytes the record
//! loader is about to deserialize.
//!
//! **Ports, with twins.** `factionnode()` and `dropset()` in
//! `crates/tools/src/bin/gen-dropsets/walks.rs` are the offline originals
//! (read off the 26423880 deserializers and moved to 26949954), built on the
//! sub-readers [`crate::walk`] copies from `crates/tools/src/gimmick_walk.rs`.
//! The tools workspace and this crate do not depend on each other; the oracle
//! that keeps the copies in step is `crates/desert-core/tests/dispatch_walk_real.rs`,
//! which walks every record of both extracted tables through these.
//!
//! **The exact end is the layout proof.** A walk succeeds only when it ends
//! exactly on the record's last byte. One misread width anywhere in a record
//! fails it, so a record whose walk ends exactly is a record whose every field
//! was read where the game reads it - including the few the plugin writes.
//! That is what replaced the old census-based write gate for load-time edits:
//! a record that does not walk to its end is left vanilla and counted.
//!
//! # The record prefix (26949954)
//!
//! `u32 key, u32 index`, then the record's own fields (whose first byte,
//! `isBlocked`, is the `0x00` that follows on every record). `index` is the
//! record's position in the table and must equal the manager index the loader
//! was handed; `key` must equal the manager entry's key. Through 26636972 the
//! record opened with its name instead (`u32 name_len, name, key`), which this
//! module does not read: it walks this build's records only.
//!
//! # A mission (`FactionScheduleInfo`), on disk
//!
//! Field names from `analysis/field-offsets-26949954.md` (the deserializer's
//! own read-failure strings, in stream order); the parsed offsets beside them
//! are `desert_dispatch::node::parsed`'s.
//!
//! ```text
//! u8   scheduleType
//! list schedulePlayList (the "steps", parsed +0x08, 0x30 each):
//!        u8 scheduleCompleteType, u32 scheduleFileNameHash,
//!        u32 operationProgress          <- the middle step's is the DURATION,
//!                                          tenths of an hour (parsed step+0x08)
//!        12 spawnPosition, u32 spawnRadius, u8 skipSchedule,
//!        list of 8-byte additionalSpawnCharacterInfo
//! activeStateData (u8 list, optional condition, u32, u8)
//! list deliveringItemList (12 bytes each), u32 list deliveryCharacterInfoList
//! u32 periodTimeInSecond, u32 moveStartTimeHour, u32 moveStartTimeMinute,
//! u8 uiSpecialIcon, u8 isRewardToLevel
//! u32  operationKey                     (parsed +0x68)
//! localised operationName
//! u16  operationGroupInfo               (parsed +0x90)
//! list resourceDataList (30 bytes each)
//! u32  rewardDropSetInfo, u32 rewardDropMoney   dropset KEYS on disk; the
//!                                       parsed u16 row indices +0xA8/+0xAA
//! u32  equipItemInfo, u32 targetLevelInfo
//! u32  operationDay                     (parsed +0xB4, the constant-1 field)
//! u32  needOperatorMinCount             <- AnyOperatorCount (parsed +0xB8)
//! u32  needOperatorMaxCount, u32 maxCombatPower
//! string operationTypeString
//! u32  statusInfo                       a `statusinfo` KEY (parsed u16 +0xC8)
//! u32  needSkillInfo                    <- NoSkillRequirement: a `Skill` KEY
//!                                          on disk, 0 = none (parsed u16 +0xCA)
//! i64  addRewardPercentByStat, 12 scheduleSpawnPivot
//! list conditionOptionList: optional condition, u8, u32, u32
//! list operationAdditionalDataList (12 bytes each)
//! u8 isRepeatable, u8 isUnlockOperation, u8 needRequestForComplete
//! 4 strings (targetSubInnerType, gimmickAliasName,
//!            rewardHousingSavePresetName, operationStringKey)
//! ```
//!
//! **The skill requirement is a key on disk and an index once parsed**, which
//! is the trap `desert_dispatch::node::parsed::OP_SKILL_REQ` warns about from
//! the other side. The reader (`+0x18111A0` on 26949954) reads a `u32` key,
//! looks it up in the `Skill` table's key map and stores the record's `u16`
//! index, or `0xFFFF` when the key is not in the table. So on disk "no
//! requirement" is `0` (no `Skill` record has key 0), and `0xFFFF` is the
//! parsed spelling of the same thing. A load-time patch writes the raw `0`.
//!
//! # A dropset row, on disk
//!
//! ```text
//! u8 isBlocked, u8 isEqualPercent, u8 dropRollType, u16 neeSlotCount,
//! u32 dropTagNameHash, u32 dropRollCount
//! u32 n x (u8 present + drop entry)      crate::walk::drop_entry
//! i64 needWeight, i64 totalDropRate, i64 rollDiceSkipRate,
//! u32 dropConditionString, string originalString
//! ```
//!
//! Pure and always compiled; tested natively, here and in
//! `crates/desert-core/tests/props.rs`.

use crate::walk::{self, At, Cursor, DropEntry, Stop, Walked};

/// Bytes of the record prefix: `u32 key, u32 index`.
pub const PREFIX: usize = 8;

/// A cursor at `rec`'s own fields, after checking the prefix repeats `key`
/// and `index`.
pub fn fields(rec: &[u8], key: u32, index: usize) -> Walked<Cursor<'_>> {
    let mut r = Cursor::new(rec, 0);
    if r.u32()? != key {
        return Err(Stop { what: "the record's key is not its manager entry's", at: 0 });
    }
    if r.u32()? as usize != index {
        return Err(Stop { what: "the record's index is not its manager index", at: 4 });
    }
    Ok(r)
}

fn end(r: &Cursor) -> Walked<()> {
    if r.at_end() {
        Ok(())
    } else {
        Err(Stop { what: "the walk does not end on the record's last byte", at: r.at() })
    }
}

/// `FixedMaterialData`: `u32` item, gimmick, character, `i64` count, `i64`
/// coupon count, `u16` enchant level.
const FIXED_MATERIAL: usize = 4 * 3 + 8 * 2 + 2;

/// The mission's step the duration lives in: the middle one, the "working"
/// state (`desert_dispatch::node::parsed::DURATION_STEP`).
pub const DURATION_STEP: usize = 1;

/// Most leaf subtypes one mission keeps for the census. The rest are counted
/// in [`Mission::leaves_total`].
pub const MISSION_LEAVES: usize = 16;

/// Each mission on build 27311695 has at most five distinct camp resources.
pub const MAX_COSTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub item: u32,
    pub count: At<i64>,
}

/// Keep only ordinary item requirements. An unsupported list still occupies
/// its full space in the stream and never disables the other mission levers.
fn resources(r: &mut Cursor) -> Walked<Vec<Cost>> {
    let n = r.n()?;
    if n > MAX_COSTS {
        r.skip(n.checked_mul(FIXED_MATERIAL).ok_or(Stop { what: "material list too long", at: r.at() })?)?;
        return Ok(Vec::new());
    }
    let mut costs = Vec::with_capacity(n);
    let mut plain = true;
    for _ in 0..n {
        let item = r.u32()?;
        let gimmick = r.u32()?;
        let character = r.u32()?;
        let count = At { at: r.at(), value: r.i64()? };
        let coupon = r.i64()?;
        let enchant = r.u16()?;
        plain &= (gimmick, character, coupon, enchant) == (0, 0, 0, 0);
        costs.push(Cost { item, count });
    }
    if !plain { costs.clear(); }
    Ok(costs)
}

/// One dispatch mission (`FactionScheduleInfo`) as walked off the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mission {
    /// Its position in the record's `factionScheduleInfoList`.
    pub index: usize,
    pub key: u32,
    pub group: u16,
    /// Plain resourceDataList rows in stream order. Empty for unsupported shapes.
    pub costs: Vec<Cost>,
    /// `schedulePlayList`'s length: three on every vanilla mission.
    pub steps: usize,
    /// The middle step's `operationProgress`: the duration in tenths of an
    /// hour, and where it is. `None` with fewer than two steps.
    pub duration: Option<At<u32>>,
    /// `operationProgress` of the steps other than the middle one, summed:
    /// `0` on every vanilla mission (only the working state has a length).
    pub other_steps: u64,
    /// `rewardDropSetInfo` and `rewardDropMoney`: `dropsetinfo` keys, 0 =
    /// none.
    pub reward: u32,
    pub reward_money: u32,
    /// `operationDay`.
    pub day: u32,
    pub min_operators: At<u32>,
    pub max_operators: u32,
    pub combat_power: u32,
    /// `statusInfo`: the bonus stat, a `statusinfo` key, 0 = none.
    pub skill_stat: u32,
    /// `needSkillInfo`: the required skill, a `Skill` key, 0 = none.
    pub skill_req: At<u32>,
    /// `conditionOptionList`'s length.
    pub conditions: usize,
    /// The leaf subtypes of those conditions, in stream order, at most
    /// [`MISSION_LEAVES`].
    pub leaves: Vec<u16>,
    /// Every leaf, kept or not.
    pub leaves_total: usize,
    pub repeatable: bool,
}

/// What a `factionnode` record carries that dispatch reads: its missions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FactionNode {
    pub missions: Vec<Mission>,
}

/// `FactionStateData`: a `u8` list, an optional condition, `u32`, `u8`.
fn active_state(r: &mut Cursor) -> Walked<()> {
    r.skip_list(1)?;
    walk::opt_cond(r, 0, &mut |_| {})?;
    r.skip(4 + 1)
}

/// `FactionDependencyConditionData`: an optional condition, `u8`, `u32`,
/// `u32`.
fn cond_option(r: &mut Cursor, leaf_seen: &mut dyn FnMut(u16)) -> Walked<()> {
    walk::opt_cond(r, 0, leaf_seen)?;
    r.skip(1 + 4 + 4)
}

/// One `FactionScheduleInfo`, read off `r`.
fn mission(r: &mut Cursor, index: usize) -> Walked<Mission> {
    r.u8()?; // scheduleType
    let steps = r.n()?;
    let mut duration = None;
    let mut other_steps = 0u64;
    for s in 0..steps {
        r.skip(1 + 4)?;
        let at = r.at();
        let progress = r.u32()?;
        if s == DURATION_STEP {
            duration = Some(At { at, value: progress });
        } else {
            other_steps = other_steps.saturating_add(u64::from(progress));
        }
        r.skip(12 + 4 + 1)?;
        r.skip_list(8)?;
    }
    active_state(r)?;
    r.skip_list(12)?; // deliveringItemList
    r.skip_keys()?; // deliveryCharacterInfoList
    r.skip(12 + 2)?;
    let key = r.u32()?;
    r.ls()?; // operationName
    let group = r.u16()?;
    let costs = resources(r)?; // resourceDataList
    let reward = r.u32()?;
    let reward_money = r.u32()?;
    r.skip(4 + 4)?; // equipItemInfo, targetLevelInfo
    let day = r.u32()?;
    let min_operators = At { at: r.at(), value: r.u32()? };
    let max_operators = r.u32()?;
    let combat_power = r.u32()?;
    r.s()?; // operationTypeString
    let skill_stat = r.u32()?;
    let skill_req = At { at: r.at(), value: r.u32()? };
    r.skip(8 + 12)?;
    let mut leaves = Vec::new();
    let mut leaves_total = 0usize;
    let conditions = r.n()?;
    for _ in 0..conditions {
        cond_option(r, &mut |st| {
            leaves_total += 1;
            if leaves.len() < MISSION_LEAVES {
                leaves.push(st);
            }
        })?;
    }
    r.skip_list(12)?; // operationAdditionalDataList
    let repeatable = r.u8()? != 0;
    r.skip(2)?;
    for _ in 0..4 {
        r.s()?;
    }
    Ok(Mission {
        index,
        key,
        group,
        costs,
        steps,
        duration,
        other_steps,
        reward,
        reward_money,
        day,
        min_operators,
        max_operators,
        combat_power,
        skill_stat,
        skill_req,
        conditions,
        leaves,
        leaves_total,
        repeatable,
    })
}

/// A `factionnode` record (`FactionNodeInfo`), walked to its end: the twin's
/// `factionnode()`, keeping the missions.
pub fn faction_node(rec: &[u8], key: u32, index: usize) -> Walked<FactionNode> {
    let mut r = fields(rec, key, index)?;
    let mut out = FactionNode::default();
    // 5 u8, knockDownCondition, bitMapColorKey (2), four u32, two u16, u32,
    // three u32, worldPosition (12), observeData (28).
    r.skip(5)?;
    walk::opt_cond(&mut r, 0, &mut |_| {})?;
    r.skip(2 + 16 + 4 + 4 + 12 + 12 + 28)?;
    r.s()?; // memo
    r.skip_keys()?;
    r.skip_keys()?;
    r.each(|r| {
        r.skip(4 + 8)?;
        active_state(r)
    })?; // applySkillDataList
    r.each(|r| {
        r.skip(4 + 4 + 8 + 8)?;
        active_state(r)
    })?; // resourceItemList
    r.skip_keys()?; // revivalStageInfoList
    r.each(|r| {
        r.skip(8)?;
        r.skip_list(12)
    })?; // wayPointDataList
    // factionScheduleInfoList: the dispatch missions.
    let n = r.n()?;
    for i in 0..n {
        let m = mission(&mut r, i)?;
        out.missions.push(m);
    }
    // researchDataList.
    r.each(|r| {
        r.skip(4 + 4)?;
        r.ls()?;
        r.ls()?;
        r.skip(4 + 4 + 4)?;
        r.each(|r| cond_option(r, &mut |_| {}))?;
        r.each(|r| {
            walk::opt_cond(r, 0, &mut |_| {})?;
            r.skip(4)
        })?;
        r.skip_list(4 + 24)?;
        r.skip(4)
    })?;
    // 13 event lists: u8 eventType, an optional condition, six u32, two u8,
    // a member.
    for _ in 0..13 {
        r.each(|r| {
            r.u8()?;
            walk::opt_cond(r, 0, &mut |_| {})?;
            r.skip(4 * 6 + 2)?;
            walk::member(r)
        })?;
    }
    r.skip_keys()?; // religionBlockCostList
    r.skip_list(2)?; // religionEffectRegionInfoList
    r.each(|r| {
        walk::opt_cond(r, 0, &mut |_| {})?;
        r.skip(4 * 2 + 3 + 4 * 2)?;
        r.skip_keys()?;
        r.skip(8)
    })?; // factionBlockadingDataList
    r.each(|r| {
        walk::opt_cond(r, 0, &mut |_| {})?;
        r.skip(4 + 1)
    })?; // factionConquerDataList
    end(&r)?;
    Ok(out)
}

/// One `dropsetinfo` row, walked to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropRow {
    /// The declared entry count, absent entries included: what the parsed
    /// row's entry count holds.
    pub declared: usize,
    /// The present entries, with their position in the declared list.
    pub entries: Vec<(usize, DropEntry)>,
    /// `totalDropRate`, which the entry weights add up to on every row the
    /// plugin edits.
    pub total: i64,
    /// `dropRollCount`.
    pub draws: u32,
    /// `rollDiceSkipRate`, parts per million.
    pub skip_ppm: i64,
}

impl DropRow {
    /// The sum of every present entry's weight, or `None` on overflow.
    pub fn weight_sum(&self) -> Option<i64> {
        self.entries.iter().try_fold(0i64, |acc, (_, e)| acc.checked_add(e.weight))
    }

    /// `sum(min + max)` over the present entries of `kind`, or `None` on
    /// overflow: the identity `desert_core::dropset_table` carries for kind
    /// 0.
    pub fn amounts_of(&self, kind: u8) -> Option<i64> {
        self.entries
            .iter()
            .filter(|(_, e)| e.kind == kind)
            .try_fold(0i64, |acc, (_, e)| acc.checked_add(e.min.value)?.checked_add(e.max.value))
    }
}

/// A `dropsetinfo` row walked to its end: the twin's `dropset()`.
pub fn dropset(rec: &[u8], key: u32, index: usize) -> Walked<DropRow> {
    let mut r = fields(rec, key, index)?;
    r.skip(3 + 2 + 4)?;
    let draws = r.u32()?;
    let declared = r.n()?;
    let mut entries = Vec::new();
    for slot in 0..declared {
        if let Some(e) = walk::opt_drop(&mut r)? {
            entries.push((slot, e));
        }
    }
    r.i64()?; // needWeight
    let total = r.i64()?;
    let skip_ppm = r.i64()?;
    r.u32()?;
    r.s()?;
    end(&r)?;
    Ok(DropRow { declared, entries, total, draws, skip_ppm })
}

/// Synthetic records for the tests here, in `props.rs` and in
/// `desert-dispatch`: every field at a value the walk can be checked against.
/// Public, so the other crates' tests build the same bytes, and harmless in
/// the plugin (nothing calls it there).
pub mod fixture {
    /// A localised string: `u8` kind, `u64` key, string.
    fn ls(out: &mut Vec<u8>, key: u64, text: &[u8]) {
        out.push(0);
        out.extend_from_slice(&key.to_le_bytes());
        s(out, text);
    }

    fn s(out: &mut Vec<u8>, text: &[u8]) {
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(text);
    }

    fn u32s(out: &mut Vec<u8>, v: &[u32]) {
        for x in v {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }

    /// The values one synthetic mission carries.
    #[derive(Debug, Clone, Copy)]
    pub struct MissionSpec {
        pub key: u32,
        pub duration: u32,
        pub min_operators: u32,
        pub skill_req: u32,
        pub reward: u32,
        /// Whether its one condition option carries a `CompleteQuest` tree.
        pub condition: bool,
    }

    fn mission(out: &mut Vec<u8>, m: &MissionSpec) {
        out.push(1); // scheduleType
        u32s(out, &[3]);
        for step in 0..3u32 {
            out.push(0);
            u32s(out, &[0xAA00 + step]);
            u32s(out, &[if step == 1 { m.duration } else { 0 }]);
            out.extend_from_slice(&[0u8; 12 + 4 + 1]);
            u32s(out, &[1]);
            out.extend_from_slice(&[0x55u8; 8]);
        }
        // activeStateData: u8 list of 2, an absent condition, u32, u8.
        u32s(out, &[2]);
        out.extend_from_slice(&[1, 2, 0]);
        out.extend_from_slice(&[0u8; 5]);
        u32s(out, &[0]); // deliveringItemList
        u32s(out, &[1, 9]); // deliveryCharacterInfoList
        out.extend_from_slice(&[0u8; 14]);
        u32s(out, &[m.key]);
        ls(out, (u64::from(m.key) << 32) | 1, b"name");
        out.extend_from_slice(&3u16.to_le_bytes()); // group
        u32s(out, &[3]);
        for (item, count) in [(11, 4_000i64), (12, 225), (14, 120)] {
            u32s(out, &[item, 0, 0]);
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&[0; 10]);
        }
        u32s(out, &[m.reward, 0, 0, 0, 1, m.min_operators, 4, 10000]);
        s(out, b"type");
        u32s(out, &[0, m.skill_req]);
        out.extend_from_slice(&[0u8; 8 + 12]);
        u32s(out, &[1]);
        if m.condition {
            // present, present, a CompleteQuest leaf, three u8.
            out.extend_from_slice(&[1, 1, 3]);
            out.extend_from_slice(&0x46u16.to_le_bytes());
            out.extend_from_slice(&[7, 0, 0, 0, 0]);
            out.extend_from_slice(&[0, 0, 0]);
        } else {
            out.push(0);
        }
        out.extend_from_slice(&[0u8; 9]);
        u32s(out, &[0]); // operationAdditionalDataList
        out.extend_from_slice(&[1, 0, 0]);
        for t in [&b"a"[..], b"", b"", b"op"] {
            s(out, t);
        }
    }

    /// A whole `factionnode` record with these missions.
    pub fn faction_node(key: u32, index: u32, missions: &[MissionSpec]) -> Vec<u8> {
        let mut out = Vec::new();
        u32s(&mut out, &[key, index]);
        out.extend_from_slice(&[0u8; 5]);
        out.push(0); // knockDownCondition absent
        out.extend_from_slice(&[0u8; 2 + 16 + 4 + 4 + 12 + 12 + 28]);
        s(&mut out, b"memo");
        u32s(&mut out, &[0, 0, 0, 0, 0, 0]); // two key lists, two lists, keys, waypoints
        u32s(&mut out, &[missions.len() as u32]);
        for m in missions {
            mission(&mut out, m);
        }
        u32s(&mut out, &[0]); // researchDataList
        for _ in 0..13 {
            u32s(&mut out, &[0]);
        }
        u32s(&mut out, &[0, 0, 0, 0]);
        out
    }

    /// One drop entry of `kind` with these amounts: a 4-byte target for the
    /// kinds that carry one (0..=6, 9, 12), 5 bytes for kind 13, none else.
    pub fn drop_entry(out: &mut Vec<u8>, kind: u8, weight: i64, min: i64, max: i64, target: u32) {
        out.extend_from_slice(&7i64.to_le_bytes());
        out.push(kind);
        out.extend_from_slice(&[0, 0, 0]);
        u32s(out, &[0]);
        for v in [weight, 0, min, max] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
        match kind {
            0..=6 | 9 | 12 => u32s(out, &[target]),
            13 => {
                u32s(out, &[target]);
                out.push(0);
            }
            _ => {}
        }
    }

    /// A whole `dropsetinfo` row: `(present, kind, weight, min, max)` per
    /// declared entry; `totalDropRate` is the present weights' sum.
    pub fn dropset(key: u32, index: u32, entries: &[(bool, u8, i64, i64, i64)]) -> Vec<u8> {
        let mut out = Vec::new();
        u32s(&mut out, &[key, index]);
        out.extend_from_slice(&[0u8; 9]);
        u32s(&mut out, &[0, entries.len() as u32]);
        let mut total = 0i64;
        for (i, &(present, kind, w, lo, hi)) in entries.iter().enumerate() {
            out.push(u8::from(present));
            if present {
                drop_entry(&mut out, kind, w, lo, hi, 1000 + i as u32);
                total += w;
            }
        }
        for v in [0i64, total, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        u32s(&mut out, &[0]);
        s(&mut out, b"orig");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{self, MissionSpec};
    use super::*;

    fn spec(key: u32) -> MissionSpec {
        MissionSpec { key, duration: 160, min_operators: 3, skill_req: 12, reward: 600123, condition: true }
    }

    #[test]
    fn a_faction_node_walks_to_its_end_and_finds_the_fields() {
        let rec = fixture::faction_node(1_000_042, 7, &[spec(51), MissionSpec { condition: false, ..spec(52) }]);
        let node = faction_node(&rec, 1_000_042, 7);
        let node = node.as_ref().map_err(|s| *s);
        assert!(node.is_ok(), "{node:?}");
        let Ok(node) = node else { return };
        assert_eq!(node.missions.len(), 2);
        let m = &node.missions[0];
        assert_eq!((m.key, m.group, m.steps, m.reward, m.day), (51, 3, 3, 600123, 1));
        assert_eq!(m.duration.map(|d| d.value), Some(160));
        assert_eq!(m.other_steps, 0);
        assert_eq!((m.min_operators.value, m.max_operators, m.combat_power), (3, 4, 10000));
        assert_eq!(m.skill_req.value, 12);
        assert_eq!((m.conditions, m.leaves.as_slice(), m.repeatable), (1, &[0x46u16][..], true));
        assert!(node.missions[1].leaves.is_empty());
        // The offsets point at the values.
        for (at, v) in [
            (m.duration.map(|d| d.at), 160u32),
            (Some(m.min_operators.at), 3),
            (Some(m.skill_req.at), 12),
        ] {
            let at = at.unwrap_or(0);
            assert_eq!(rec.get(at..at + 4), Some(&v.to_le_bytes()[..]));
        }
    }

    #[test]
    fn the_prefix_must_be_the_manager_entrys() {
        let rec = fixture::faction_node(5, 1, &[spec(9)]);
        assert!(faction_node(&rec, 5, 1).is_ok());
        assert_eq!(faction_node(&rec, 6, 1).map_err(|s| s.at), Err(0));
        assert_eq!(faction_node(&rec, 5, 2).map_err(|s| s.at), Err(4));
    }

    /// Every truncation of a valid record fails, and so does one extra byte:
    /// the exact end is the whole point.
    #[test]
    fn a_walk_succeeds_only_on_the_exact_end() {
        let rec = fixture::faction_node(5, 1, &[spec(9), spec(10)]);
        for cut in 0..rec.len() {
            assert!(faction_node(&rec[..cut], 5, 1).is_err(), "truncated at {cut}");
        }
        let mut long = rec.clone();
        long.push(0);
        assert_eq!(faction_node(&long, 5, 1).map_err(|s| s.what), Err("the walk does not end on the record's last byte"));
        let row = fixture::dropset(9, 2, &[(true, 0, 500, 1, 2), (false, 0, 0, 0, 0), (true, 4, 500, 1, 1)]);
        assert!(dropset(&row, 9, 2).is_ok());
        for cut in 0..row.len() {
            assert!(dropset(&row[..cut], 9, 2).is_err(), "truncated at {cut}");
        }
    }

    /// A count that does not fit what is left fails the walk at the count.
    #[test]
    fn a_corrupt_count_fails_rather_than_runs_away() {
        let rec = fixture::faction_node(5, 1, &[spec(9)]);
        let Ok(good) = faction_node(&rec, 5, 1) else { panic!("fixture") };
        // The mission count sits right before the first mission's scheduleType.
        let at = PREFIX + 6 + 78 + 8 + 24;
        assert_eq!(rec.get(at..at + 4), Some(&1u32.to_le_bytes()[..]));
        for bad in [0u32, 2, 0xFFFF, u32::MAX] {
            let mut b = rec.clone();
            b[at..at + 4].copy_from_slice(&bad.to_le_bytes());
            assert!(faction_node(&b, 5, 1).is_err(), "count {bad}");
        }
        assert_eq!(good.missions.len(), 1);
    }

    #[test]
    fn a_dropset_row_reports_its_present_entries_and_totals() {
        let row = fixture::dropset(400005, 12, &[(true, 0, 600, 2, 5), (false, 0, 0, 0, 0), (true, 6, 400, 100, 500)]);
        let r = dropset(&row, 400005, 12);
        assert!(r.is_ok(), "{r:?}");
        let Ok(r) = r else { return };
        assert_eq!(r.declared, 3);
        assert_eq!(r.entries.iter().map(|(s, e)| (*s, e.kind)).collect::<Vec<_>>(), vec![(0, 0), (2, 6)]);
        assert_eq!(r.total, 1000);
        assert_eq!(r.weight_sum(), Some(1000));
        assert_eq!(r.amounts_of(0), Some(7));
        assert_eq!(r.amounts_of(6), Some(600));
        for (_, e) in &r.entries {
            assert_eq!(row.get(e.min.at..e.min.at + 8), Some(&e.min.value.to_le_bytes()[..]));
            assert_eq!(row.get(e.max.at..e.max.at + 8), Some(&e.max.value.to_le_bytes()[..]));
        }
    }
}
