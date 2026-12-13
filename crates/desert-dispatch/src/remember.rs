//! What the disk said, per mission and per dropset row, before this plugin
//! wrote anything: recorded by the loader hooks ([`crate::hook`]) as each
//! record goes past, and read by this subsystem's own thread for the live
//! path ([`crate::apply`]) and the census.
//!
//! # Why the live path cannot work without this
//!
//! Since 26949954 every static-info record is parsed on demand and freed 30 s
//! after its last access, and the hooks patch the raw bytes before the game
//! parses them. So a parsed mission carries whatever the levers said when it
//! was loaded, and nothing in the process holds the vanilla number any more -
//! except this table. A lever moved mid-session is applied to the records
//! loaded right now by writing `vanilla x lever` into the parsed objects, and
//! `vanilla` comes from here; dividing the old lever back out of what is
//! there would be lossy the first time `Speed` did not divide a duration
//! exactly.
//!
//! **Every load rewrites its slot with the same numbers.** A record is loaded
//! many times in a session (every eviction), and every load hands the hook the
//! same bytes off the disk, so [`Missions::remember`] / [`Rows::remember`]
//! rewrite the slot in place: one slot per key whatever the number of loads,
//! and a reader racing a rewrite sees one of two identical values.
//!
//! # Identity
//!
//! Missions are keyed on the **operation key** (`operationKey`): 939 distinct
//! keys over the 939 missions of build 26949954, one mission each (the oracle
//! test pins that). Rows are keyed on their `dropsetinfo` key. Both are the
//! record's own data, so they survive the record being freed and re-parsed at
//! a new address.
//!
//! # Shape
//!
//! Written by game threads, read by the plugin thread. That rules out a
//! `Mutex` (a game thread must never wait on us) and a `HashMap` (no
//! allocation on a game thread), so each table is a fixed open-addressed
//! array of atomics probed linearly from `key % MAX`, the shape
//! `desert_harvest::gatherer::remember` has. **Deliberately not shared with
//! it**: the probe is ~20 lines and the field sets differ. A slot is claimed
//! with one `compare_exchange` on its key (0 = free; no operation or dropset
//! key is 0); the fields are stored afterwards and `ready` last, with
//! `Release`, so a reader that sees `ready` with `Acquire` sees a whole slot.
//! Nothing is ever freed.
//!
//! Overflow is a **refusal**, never a truncation: a mission or row that does
//! not fit is not remembered, and the live path never writes a field whose
//! vanilla it does not hold.
//!
//! Pure and always compiled, so it is unit tested natively on Linux.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use desert_core::dispatch_walk::{self, DropRow, Mission as WalkedMission};

/// Mission slots. 939 missions on build 26949954.
pub const MAX_MISSIONS: usize = 2_048;
/// Row slots. 221 dispatch reward rows and 103 lever rows on 26949954.
pub const MAX_ROWS: usize = 1_024;
/// Present entries kept per row: `node::DROP_ENTRIES_HI`, the identity band a
/// row the write path edits must fit. A row with more is not remembered.
pub const MAX_ROW_ENTRIES: usize = crate::node::DROP_ENTRIES_HI;
/// Condition leaf subtypes kept per mission, for the census.
pub const MAX_LEAVES: usize = dispatch_walk::MISSION_LEAVES;
/// The "not learned yet" value of [`RememberedMission::parsed_skill`].
pub const UNKNOWN: u32 = u32::MAX;

/// The three mission fields the levers write, in **parsed** terms: what
/// `node::plan_mission` decides over. The duration and the operator count are
/// the same numbers raw and parsed; the skill is the parsed `u16` index (or
/// `node::parsed::SKILL_NONE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mission {
    pub key: u32,
    /// The middle step's duration, tenths of an hour.
    pub duration_tenths: u32,
    /// The parsed required-skill index, or `SKILL_NONE`.
    pub skill_req: u16,
    pub min_operators: u32,
}

/// One mission as the disk had it, with where it lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberedMission {
    pub key: u32,
    /// The `factionnode` record it is in: its key, its manager index, and how
    /// many missions it holds.
    pub node_key: u32,
    pub node_idx: u32,
    pub node_missions: u32,
    /// Its position in the record's mission list.
    pub index: u32,
    pub group: u32,
    /// (item key, original count) in the operation's original order.
    pub costs: Vec<(u32, i64)>,
    pub steps: u32,
    /// The middle step's duration (tenths of an hour); `None` with fewer than
    /// two steps.
    pub duration: Option<u32>,
    pub day: u32,
    pub min_operators: u32,
    pub max_operators: u32,
    pub combat_power: u32,
    /// `dropsetinfo` keys, 0 = none.
    pub reward: u32,
    pub reward_money: u32,
    /// `statusinfo` key of the bonus stat, 0 = none.
    pub skill_stat: u32,
    /// `Skill` key of the requirement, **raw**: 0 = none.
    pub skill_req: u32,
    /// The parsed index the game resolved [`Self::skill_req`] to, once the
    /// live path has seen it in a parsed object ([`UNKNOWN`] until then).
    pub parsed_skill: u32,
    pub conditions: u32,
    pub leaves: Vec<u16>,
    pub leaves_total: u32,
    pub repeatable: bool,
    /// Whether the census has printed this mission's line.
    pub logged: bool,
}

struct MissionSlot {
    key: AtomicU32,
    node_key: AtomicU32,
    node_idx: AtomicU32,
    node_missions: AtomicU32,
    index: AtomicU32,
    group: AtomicU32,
    /// High word item key, low word original amount. Zero ends the list.
    costs: [AtomicU64; dispatch_walk::MAX_COSTS],
    steps: AtomicU32,
    has_duration: AtomicBool,
    duration: AtomicU32,
    day: AtomicU32,
    min_operators: AtomicU32,
    max_operators: AtomicU32,
    combat_power: AtomicU32,
    reward: AtomicU32,
    reward_money: AtomicU32,
    skill_stat: AtomicU32,
    skill_req: AtomicU32,
    parsed_skill: AtomicU32,
    conditions: AtomicU32,
    nleaves: AtomicU32,
    /// Two `u16` subtypes per word.
    leaves: [AtomicU32; MAX_LEAVES / 2],
    leaves_total: AtomicU32,
    repeatable: AtomicBool,
    logged: AtomicBool,
    ready: AtomicBool,
}

impl MissionSlot {
    const fn new() -> Self {
        MissionSlot {
            key: AtomicU32::new(0),
            node_key: AtomicU32::new(0),
            node_idx: AtomicU32::new(0),
            node_missions: AtomicU32::new(0),
            index: AtomicU32::new(0),
            group: AtomicU32::new(0),
            costs: [const { AtomicU64::new(0) }; dispatch_walk::MAX_COSTS],
            steps: AtomicU32::new(0),
            has_duration: AtomicBool::new(false),
            duration: AtomicU32::new(0),
            day: AtomicU32::new(0),
            min_operators: AtomicU32::new(0),
            max_operators: AtomicU32::new(0),
            combat_power: AtomicU32::new(0),
            reward: AtomicU32::new(0),
            reward_money: AtomicU32::new(0),
            skill_stat: AtomicU32::new(0),
            skill_req: AtomicU32::new(0),
            parsed_skill: AtomicU32::new(UNKNOWN),
            conditions: AtomicU32::new(0),
            nleaves: AtomicU32::new(0),
            leaves: [const { AtomicU32::new(0) }; MAX_LEAVES / 2],
            leaves_total: AtomicU32::new(0),
            repeatable: AtomicBool::new(false),
            logged: AtomicBool::new(false),
            ready: AtomicBool::new(false),
        }
    }

    fn read(&self) -> Option<RememberedMission> {
        if !self.ready.load(Ordering::Acquire) {
            return None;
        }
        let r = |a: &AtomicU32| a.load(Ordering::Relaxed);
        let n = (r(&self.nleaves) as usize).min(MAX_LEAVES);
        let leaves = (0..n)
            .filter_map(|i| self.leaves.get(i / 2).map(|w| (r(w) >> (16 * (i % 2))) as u16))
            .collect();
        Some(RememberedMission {
            key: r(&self.key),
            node_key: r(&self.node_key),
            node_idx: r(&self.node_idx),
            node_missions: r(&self.node_missions),
            index: r(&self.index),
            group: r(&self.group),
            costs: self.costs.iter().map(|v| v.load(Ordering::Relaxed)).take_while(|v| *v != 0)
                .map(|v| ((v >> 32) as u32, i64::from(v as u32))).collect(),
            steps: r(&self.steps),
            duration: self.has_duration.load(Ordering::Relaxed).then(|| r(&self.duration)),
            day: r(&self.day),
            min_operators: r(&self.min_operators),
            max_operators: r(&self.max_operators),
            combat_power: r(&self.combat_power),
            reward: r(&self.reward),
            reward_money: r(&self.reward_money),
            skill_stat: r(&self.skill_stat),
            skill_req: r(&self.skill_req),
            parsed_skill: r(&self.parsed_skill),
            conditions: r(&self.conditions),
            leaves,
            leaves_total: r(&self.leaves_total),
            repeatable: self.repeatable.load(Ordering::Relaxed),
            logged: self.logged.load(Ordering::Relaxed),
        })
    }
}

/// Claim `key`'s slot in `slots` (or find it), probing from `key % len`.
fn claim<S>(slots: &[S], key: u32, key_of: fn(&S) -> &AtomicU32) -> Option<&S> {
    if key == 0 || slots.is_empty() {
        return None;
    }
    let start = key as usize % slots.len();
    for i in 0..slots.len() {
        let Some(slot) = slots.get((start + i) % slots.len()) else { continue };
        match key_of(slot).compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(slot),
            Err(v) if v == key => return Some(slot),
            Err(_) => continue,
        }
    }
    None
}

/// Find `key`'s slot without claiming one.
fn find<S>(slots: &[S], key: u32, key_of: fn(&S) -> &AtomicU32) -> Option<&S> {
    if key == 0 || slots.is_empty() {
        return None;
    }
    let start = key as usize % slots.len();
    for i in 0..slots.len() {
        let slot = slots.get((start + i) % slots.len())?;
        match key_of(slot).load(Ordering::Acquire) {
            0 => return None,
            v if v == key => return Some(slot),
            _ => continue,
        }
    }
    None
}

/// The mission table, `N` slots. One `static` instance of [`MAX_MISSIONS`]
/// is behind [`missions`]; the type is public (and the size a parameter) so
/// tests can drive a fresh, small one.
pub struct Missions<const N: usize = MAX_MISSIONS> {
    slots: [MissionSlot; N],
    published: AtomicUsize,
    refused: AtomicU64,
}

impl<const N: usize> Default for Missions<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Missions<N> {
    pub const fn new() -> Self {
        Missions { slots: [const { MissionSlot::new() }; N], published: AtomicUsize::new(0), refused: AtomicU64::new(0) }
    }

    /// Record mission `m` of the `factionnode` record `node_key` (manager
    /// index `node_idx`, `node_missions` missions). `false` (and counted) for
    /// a key of 0 or a full table.
    pub fn remember(&self, node_key: u32, node_idx: u32, node_missions: u32, m: &WalkedMission) -> bool {
        let Some(s) = claim(&self.slots, m.key, |s| &s.key) else {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return false;
        };
        let w = |a: &AtomicU32, v: u32| a.store(v, Ordering::Relaxed);
        w(&s.node_key, node_key);
        w(&s.node_idx, node_idx);
        w(&s.node_missions, node_missions);
        w(&s.index, m.index as u32);
        w(&s.group, u32::from(m.group));
        let supported = crate::materials::supported(&m.costs);
        for (i, word) in s.costs.iter().enumerate() {
            let packed = m.costs.get(i).filter(|_| supported)
                .map_or(0, |c| (u64::from(c.item) << 32) | c.count.value as u64);
            word.store(packed, Ordering::Relaxed);
        }
        w(&s.steps, m.steps as u32);
        s.has_duration.store(m.duration.is_some(), Ordering::Relaxed);
        w(&s.duration, m.duration.map_or(0, |d| d.value));
        w(&s.day, m.day);
        w(&s.min_operators, m.min_operators.value);
        w(&s.max_operators, m.max_operators);
        w(&s.combat_power, m.combat_power);
        w(&s.reward, m.reward);
        w(&s.reward_money, m.reward_money);
        w(&s.skill_stat, m.skill_stat);
        w(&s.skill_req, m.skill_req.value);
        w(&s.conditions, m.conditions as u32);
        let n = m.leaves.len().min(MAX_LEAVES);
        for (i, word) in s.leaves.iter().enumerate() {
            let lo = m.leaves.get(2 * i).copied().unwrap_or(0);
            let hi = m.leaves.get(2 * i + 1).copied().unwrap_or(0);
            word.store(u32::from(lo) | (u32::from(hi) << 16), Ordering::Relaxed);
        }
        w(&s.nleaves, n as u32);
        w(&s.leaves_total, m.leaves_total as u32);
        s.repeatable.store(m.repeatable, Ordering::Relaxed);
        // Only the first publisher for this key advances the census, even
        // when two loader threads finish the same slot concurrently.
        if !s.ready.swap(true, Ordering::Release) {
            self.published.fetch_add(1, Ordering::Release);
        }
        true
    }

    /// Every mission remembered so far, in table order. Allocates: for the
    /// plugin thread only.
    pub fn snapshot(&self) -> Vec<RememberedMission> {
        self.slots.iter().filter_map(MissionSlot::read).collect()
    }

    /// Mark `key`'s line as printed.
    pub fn mark_logged(&self, key: u32) {
        if let Some(s) = find(&self.slots, key, |s| &s.key) {
            s.logged.store(true, Ordering::Relaxed);
        }
    }

    /// Store the parsed skill index the live path saw for `key`.
    pub fn learn_skill(&self, key: u32, parsed: u16) {
        if let Some(s) = find(&self.slots, key, |s| &s.key) {
            s.parsed_skill.store(u32::from(parsed), Ordering::Relaxed);
        }
    }

    pub fn len(&self) -> usize {
        self.published.load(Ordering::Acquire)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Missions that did not fit.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }
}

/// Which lever a remembered row answers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A row a dispatch operation pays from: `[Dispatch] Rewards`.
    Reward,
    /// `[Harvest] Pouches` / `Breakables`.
    Lever(desert_core::dropset_table::RowGroup),
}

impl RowKind {
    fn code(self) -> u32 {
        match self {
            RowKind::Reward => 0,
            RowKind::Lever(desert_core::dropset_table::RowGroup::Pouch) => 1,
            RowKind::Lever(desert_core::dropset_table::RowGroup::Breakable) => 2,
        }
    }

    fn from_code(c: u32) -> Self {
        match c {
            1 => RowKind::Lever(desert_core::dropset_table::RowGroup::Pouch),
            2 => RowKind::Lever(desert_core::dropset_table::RowGroup::Breakable),
            _ => RowKind::Reward,
        }
    }

    /// The word the log lines use.
    pub fn name(self) -> &'static str {
        match self {
            RowKind::Reward => "reward",
            RowKind::Lever(g) => g.name(),
        }
    }
}

/// One present entry of a remembered row, vanilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowEntry {
    /// Its position in the declared entry list (the parsed pointer array).
    pub slot: u32,
    pub kind: u8,
    /// The `u32` target (for kind 0 the item key), 0 when the kind has none.
    pub target: u32,
    pub weight: i64,
    pub min: i64,
    pub max: i64,
}

/// One dropset row as the disk had it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberedRow {
    pub key: u32,
    pub idx: u32,
    pub kind: RowKind,
    pub declared: u32,
    pub total: i64,
    pub draws: u32,
    pub skip_ppm: i64,
    pub entries: Vec<RowEntry>,
    pub logged: bool,
}

struct EntrySlot {
    slot: AtomicU32,
    kind: AtomicU32,
    target: AtomicU32,
    weight: AtomicI64,
    min: AtomicI64,
    max: AtomicI64,
}

impl EntrySlot {
    const fn new() -> Self {
        EntrySlot {
            slot: AtomicU32::new(0),
            kind: AtomicU32::new(0),
            target: AtomicU32::new(0),
            weight: AtomicI64::new(0),
            min: AtomicI64::new(0),
            max: AtomicI64::new(0),
        }
    }
}

struct RowSlot {
    key: AtomicU32,
    idx: AtomicU32,
    kind: AtomicU32,
    declared: AtomicU32,
    total: AtomicI64,
    draws: AtomicU32,
    skip_ppm: AtomicI64,
    n: AtomicU32,
    entries: [EntrySlot; MAX_ROW_ENTRIES],
    logged: AtomicBool,
    ready: AtomicBool,
}

impl RowSlot {
    const fn new() -> Self {
        RowSlot {
            key: AtomicU32::new(0),
            idx: AtomicU32::new(0),
            kind: AtomicU32::new(0),
            declared: AtomicU32::new(0),
            total: AtomicI64::new(0),
            draws: AtomicU32::new(0),
            skip_ppm: AtomicI64::new(0),
            n: AtomicU32::new(0),
            entries: [const { EntrySlot::new() }; MAX_ROW_ENTRIES],
            logged: AtomicBool::new(false),
            ready: AtomicBool::new(false),
        }
    }

    fn read(&self, include: &impl Fn(RowKind) -> bool) -> Option<RememberedRow> {
        if !self.ready.load(Ordering::Acquire) {
            return None;
        }
        let kind = RowKind::from_code(self.kind.load(Ordering::Relaxed));
        if !include(kind) {
            return None;
        }
        let n = (self.n.load(Ordering::Relaxed) as usize).min(MAX_ROW_ENTRIES);
        let entries = self
            .entries
            .iter()
            .take(n)
            .map(|e| RowEntry {
                slot: e.slot.load(Ordering::Relaxed),
                kind: e.kind.load(Ordering::Relaxed) as u8,
                target: e.target.load(Ordering::Relaxed),
                weight: e.weight.load(Ordering::Relaxed),
                min: e.min.load(Ordering::Relaxed),
                max: e.max.load(Ordering::Relaxed),
            })
            .collect();
        Some(RememberedRow {
            key: self.key.load(Ordering::Relaxed),
            idx: self.idx.load(Ordering::Relaxed),
            kind,
            declared: self.declared.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
            draws: self.draws.load(Ordering::Relaxed),
            skip_ppm: self.skip_ppm.load(Ordering::Relaxed),
            entries,
            logged: self.logged.load(Ordering::Relaxed),
        })
    }
}

/// The row table, `N` slots. One `static` instance of [`MAX_ROWS`] is
/// behind [`rows`] (about 2.6 MB of atomics, in `.bss`: 64 entries a row).
pub struct Rows<const N: usize = MAX_ROWS> {
    slots: [RowSlot; N],
    published: AtomicUsize,
    refused: AtomicU64,
}

impl<const N: usize> Default for Rows<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Rows<N> {
    pub const fn new() -> Self {
        Rows { slots: [const { RowSlot::new() }; N], published: AtomicUsize::new(0), refused: AtomicU64::new(0) }
    }

    /// Record row `key` (manager index `idx`) as walked. `false` (and counted)
    /// for a key of 0, more present entries than [`MAX_ROW_ENTRIES`], or a
    /// full table.
    pub fn remember(&self, key: u32, idx: u32, kind: RowKind, row: &DropRow) -> bool {
        if row.entries.len() > MAX_ROW_ENTRIES {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let Some(s) = claim(&self.slots, key, |s| &s.key) else {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return false;
        };
        s.idx.store(idx, Ordering::Relaxed);
        s.kind.store(kind.code(), Ordering::Relaxed);
        s.declared.store(row.declared as u32, Ordering::Relaxed);
        s.total.store(row.total, Ordering::Relaxed);
        s.draws.store(row.draws, Ordering::Relaxed);
        s.skip_ppm.store(row.skip_ppm, Ordering::Relaxed);
        for (dst, (slot, e)) in s.entries.iter().zip(&row.entries) {
            dst.slot.store(*slot as u32, Ordering::Relaxed);
            dst.kind.store(u32::from(e.kind), Ordering::Relaxed);
            dst.target.store(e.target.unwrap_or(0), Ordering::Relaxed);
            dst.weight.store(e.weight, Ordering::Relaxed);
            dst.min.store(e.min.value, Ordering::Relaxed);
            dst.max.store(e.max.value, Ordering::Relaxed);
        }
        s.n.store(row.entries.len() as u32, Ordering::Relaxed);
        // Only the first publisher for this key advances the census, even
        // when two loader threads finish the same slot concurrently.
        if !s.ready.swap(true, Ordering::Release) {
            self.published.fetch_add(1, Ordering::Release);
        }
        true
    }

    pub fn snapshot(&self) -> Vec<RememberedRow> {
        self.snapshot_where(|_| true)
    }

    /// Filter before allocating and copying each row's entries.
    pub fn snapshot_where(&self, include: impl Fn(RowKind) -> bool) -> Vec<RememberedRow> {
        self.slots.iter().filter_map(|s| s.read(&include)).collect()
    }

    pub fn mark_logged(&self, key: u32) {
        if let Some(s) = find(&self.slots, key, |s| &s.key) {
            s.logged.store(true, Ordering::Relaxed);
        }
    }

    pub fn len(&self) -> usize {
        self.published.load(Ordering::Acquire)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }
}

static MISSIONS: Missions = Missions::new();
static ROWS: Rows = Rows::new();

/// The process-wide mission table: written by the `FactionNode` loader hook.
pub fn missions() -> &'static Missions {
    &MISSIONS
}

/// The process-wide row table: written by the `dropsetinfo` loader hook.
pub fn rows() -> &'static Rows {
    &ROWS
}

#[cfg(test)]
mod tests {
    use super::*;
    use desert_core::dispatch_walk::fixture::{self, MissionSpec};
    use desert_core::dropset_table::RowGroup;

    fn node(missions: &[MissionSpec]) -> desert_core::dispatch_walk::FactionNode {
        let rec = fixture::faction_node(77, 3, missions);
        dispatch_walk::faction_node(&rec, 77, 3).unwrap()
    }

    fn spec(key: u32) -> MissionSpec {
        MissionSpec { key, duration: 160, min_operators: 3, skill_req: 66036, reward: 1015055, condition: true }
    }

    #[test]
    fn a_mission_goes_in_and_comes_back_out() {
        let t = Missions::<64>::new();
        let n = node(&[spec(51), spec(52)]);
        for m in &n.missions {
            assert!(t.remember(77, 3, 2, m));
        }
        let mut got = t.snapshot();
        got.sort_by_key(|m| m.key);
        assert_eq!(got.len(), 2);
        let m = &got[0];
        assert_eq!((m.key, m.node_key, m.node_idx, m.node_missions, m.index), (51, 77, 3, 2, 0));
        assert_eq!((m.duration, m.min_operators, m.skill_req, m.reward), (Some(160), 3, 66036, 1015055));
        assert_eq!(m.leaves, vec![0x46]);
        assert_eq!(m.parsed_skill, UNKNOWN);
        assert!(!m.logged);
        t.mark_logged(51);
        t.learn_skill(51, 2067);
        let m = t.snapshot().into_iter().find(|m| m.key == 51).unwrap();
        assert!(m.logged);
        assert_eq!(m.parsed_skill, 2067);
    }

    /// Every eviction reloads the record through the hook: one slot per key
    /// however many loads, and a printed line stays printed.
    #[test]
    fn a_mission_reloaded_many_times_keeps_one_slot() {
        let t = Missions::<64>::new();
        let n = node(&[spec(9)]);
        for _ in 0..1000 {
            assert!(t.remember(77, 3, 1, &n.missions[0]));
        }
        t.mark_logged(9);
        assert!(t.remember(77, 3, 1, &n.missions[0]));
        assert_eq!(t.len(), 1);
        assert!(t.snapshot()[0].logged, "a reload does not make a line print again");
    }

    #[test]
    fn a_full_table_and_a_zero_key_are_refused() {
        let t = Missions::<64>::new();
        let n = node(&[spec(1)]);
        let mut m = n.missions[0].clone();
        for k in 1..=64u32 {
            m.key = k;
            assert!(t.remember(1, 0, 1, &m));
        }
        m.key = 0xDEAD_BEEF;
        assert!(!t.remember(1, 0, 1, &m));
        m.key = 0;
        assert!(!t.remember(1, 0, 1, &m));
        assert_eq!(t.refused(), 2);
        assert_eq!(t.len(), 64);
        // A key already in the full table still rewrites.
        m.key = 5;
        assert!(t.remember(1, 0, 1, &m));
    }

    #[test]
    fn a_row_goes_in_and_comes_back_out() {
        let t = Rows::<8>::new();
        let rec = fixture::dropset(400005, 12, &[(true, 0, 600, 2, 5), (false, 0, 0, 0, 0), (true, 6, 400, 100, 500)]);
        let row = dispatch_walk::dropset(&rec, 400005, 12).unwrap();
        assert!(t.remember(400005, 12, RowKind::Lever(RowGroup::Pouch), &row));
        assert!(t.remember(400005, 12, RowKind::Lever(RowGroup::Pouch), &row), "a reload rewrites");
        assert_eq!(t.len(), 1);
        assert!(t.snapshot_where(|kind| kind == RowKind::Reward).is_empty());
        let got = t.snapshot();
        assert_eq!(got.len(), 1);
        let r = &got[0];
        assert_eq!((r.key, r.idx, r.kind, r.declared, r.total), (400005, 12, RowKind::Lever(RowGroup::Pouch), 3, 1000));
        assert_eq!(
            r.entries,
            vec![
                RowEntry { slot: 0, kind: 0, target: 1000, weight: 600, min: 2, max: 5 },
                RowEntry { slot: 2, kind: 6, target: 1002, weight: 400, min: 100, max: 500 },
            ]
        );
        assert_eq!(RowKind::Reward.name(), "reward");
        assert_eq!(RowKind::Lever(RowGroup::Breakable).name(), "breakable");
    }

    #[test]
    fn a_row_with_too_many_entries_is_refused() {
        let t = Rows::<8>::new();
        let spec: Vec<_> = (0..=MAX_ROW_ENTRIES).map(|_| (true, 0u8, 1i64, 1i64, 1i64)).collect();
        let rec = fixture::dropset(5, 0, &spec);
        let row = dispatch_walk::dropset(&rec, 5, 0).unwrap();
        assert!(!t.remember(5, 0, RowKind::Reward, &row));
        assert!(t.is_empty());
        assert_eq!(t.refused(), 1);
    }
}
