//! The two record-loader hooks: patch a `FactionNode` record's missions and a
//! `dropsetinfo` row's amounts in the raw stream bytes, just before the game
//! parses them. The model is `desert_harvest::gatherer::hook`, which does the
//! same for `gimmickinfo`.
//!
//! ## Why a hook (26949954)
//!
//! By the game's code, a static-info record can be loaded on demand, one
//! record per load, and its parsed object freed 30 s after its last access,
//! then re-parsed from disk on the next one (`desert_core::manager`). (What
//! the two launches of 2026-11-29 actually showed is the other path: at boot
//! both tables are parsed whole through these same loaders; see "The game
//! side". No on-demand load of either was seen in those sessions.) A pass from this
//! subsystem's own thread over parsed objects - what dispatch did through
//! 26636972 - would leave every freshly re-parsed record vanilla until its
//! next poll, and a dropset row is typically parsed at the very moment the
//! game rolls it, so the roll would pay vanilla. Patching inside the loader
//! is the only shape that reaches every load.
//!
//! ## The game side
//!
//! The loaders (`+0x530050` `FactionNode`, `+0x5ADDC0` `dropsetinfo` on
//! 26949954), `(mgr = rcx, status* = rdx, idx = r8w, stream = r9)`, are
//! resolved by content through `desert_core::gimmick::AccessorSites`
//! (`record_loader`, with the image base: `FactionNode` is named through a
//! pointer cell), never by address. Both open `mov [rsp+0x10],rbx; mov
//! [rsp+0x20],r9; mov [rsp+0x18],r8w`, 16 bytes of three whole
//! position-independent instructions ([`LOADER_PROLOGUE`]), which are checked
//! before anything is patched. The callback runs on whichever game thread
//! loads the record, before the deserializer reads the stream:
//!
//! ```text
//! Stream (desert_core::gimmick::StreamLayout, parsed off each accessor)
//!   +0x20  ptr   buffer
//!   +0x28  u32   size
//!   +0x2c  u32   cursor
//!     whole table (boot, seen in game): the table body, cursor ==
//!       entry.file_offset, the record the entry.size bytes at buffer + cursor
//!     one record (the lazy accessor, read off its code, not yet seen in
//!       game): entry.size bytes, size == entry.size, cursor 0
//! ```
//!
//! **Both shapes are read since the same-day fix of 2026-11-29.** As first
//! written the hooks accepted only the one-record shape. On the first launch
//! the game parsed each table whole at boot through these loaders
//! (`FactionNode` 1120 calls over a `0xBE0E4`-byte stream, `dropsetinfo`
//! 15420 over `0x234162`; idx 112 arrived with cursor `0x8382` against an
//! entry of offset `0x8382`, size `0xCF`), every stream was refused
//! (`stream unread 1120`; `stream unread 324, not a lever row 15096`),
//! nothing was remembered and no lever did anything. The boot path is
//! presumably the whole-table accessor shape the scan does not walk; not
//! proven. `[hook] <table> first record stream read: ...` says which shape
//! came first. The fix was seen in game on the second launch that day:
//! both tables read `first record stream read: whole table, cursor at the
//! record's offset (...)`, `FactionNode` walked 1120 of 1120 records and
//! `dropsetinfo` all 324 owned rows (`stream unread 0, key mismatch 0, walk
//! failed 0, refused 0`), and 939 missions and 324 rows were remembered.
//! Every lever was at 1, so **no edit has been written in game on this
//! build**: `put` has not run there with anything to write.
//!
//! ## The guards, in order
//!
//! `[Dispatch] Enabled` (one atomic: `0` returns at once, the hook stays
//! installed because an inline hook cannot be installed safely later); the
//! index below the manager's count; the entry holds no object yet (the
//! loader's own early-out); for `dropsetinfo`, the entry's key is a row a
//! lever owns (anything else - 15000-odd rows - is left untouched and not
//! even copied); the stream is the whole table with the cursor at the
//! entry's file offset, or the one record the entry describes (cursor 0,
//! size == entry size); the record's prefix repeats the entry's key and
//! index; and the record **walks to exactly its last byte**
//! (`desert_core::dispatch_walk`). That last check is the layout proof: one
//! width misread anywhere and the walk ends somewhere else. A record that
//! fails any of them is left vanilla and counted, and the first failure of
//! each kind is said once.
//!
//! Then, for a lever row, its walked identity is checked against the
//! generated table ([`crate::patch::check_lever_row`]), and for a reward row
//! its weights against its `totalDropRate`; every value an edit starts from
//! must be in the band a vanilla one lives in ([`crate::patch`]).
//!
//! ## What it writes
//!
//! [`put`] is the **only** place in this file that writes to the game, and
//! the only place the load path does: a `u32` or `i64` at an offset of the
//! record the walk returned, inside the stream buffer this call was handed -
//! the mission's middle-step duration, `needSkillInfo`,
//! `needOperatorMinCount`, and the min/max pair of a row's entries. Under
//! `DryRun=1` (`[Dispatch]`'s for missions and `Rewards`, `[Harvest]`'s for
//! `Pouches`/`Breakables`) nothing reaches it: the record is walked, checked,
//! remembered and counted as "would write".
//!
//! ## Vanilla is remembered first
//!
//! Before any lever is consulted, every mission of a walked record and every
//! row a lever owns goes into [`crate::remember`], whatever the levers say:
//! the stream is the only place the vanilla numbers exist, and the live path
//! ([`crate::apply`]) cannot scale a number it never saw. Every reload
//! rewrites the same slot with the same numbers.
//!
//! ## Thread safety
//!
//! Concurrent callbacks take a single nonblocking settings snapshot. The
//! counters and remember tables use atomics. Only the logger may block, and
//! only the "say it once" lines log from a game thread. No game function is
//! called. The allocations are the gatherer's: one copy of the record, the
//! walk's lists, the edit list.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;

use desert_core::dispatch_walk;
use desert_core::dropset_table::{self, RowGroup};
use desert_core::gimmick::{self, StreamLayout, StreamReading};
use desert_core::manager;
use desert_core::safe;

use crate::config::LIVE;
use crate::patch::{self, Edit, Kinds, Value};
use crate::remember::{self, RowKind};

pub use desert_core::hook::{hex, install, Hook};

pub use crate::patch::{LOADER_PROLOGUE, LOADER_STOLEN};

/// No single record is this big; a larger size means the entry or the stream
/// is not what this build thinks, and the record is left alone.
pub const MAX_RECORD: usize = 1 << 20;

/// Which of the two loaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    FactionNode,
    Dropset,
}

impl Table {
    /// The name the log lines use.
    pub fn name(self) -> &'static str {
        match self {
            Table::FactionNode => "FactionNode",
            Table::Dropset => "dropsetinfo",
        }
    }

    fn stats(self) -> &'static Stats {
        match self {
            Table::FactionNode => &FN,
            Table::Dropset => &DS,
        }
    }

    fn stream(self) -> &'static OnceLock<StreamLayout> {
        match self {
            Table::FactionNode => &FN_STREAM,
            Table::Dropset => &DS_STREAM,
        }
    }
}

/// One loader's counters and its say-once latches.
struct Stats {
    seen: AtomicU64,
    not_ours: AtomicU64,
    unread: AtomicU64,
    key_mismatch: AtomicU64,
    walked: AtomicU64,
    walk_failed: AtomicU64,
    refused: AtomicU64,
    out_of_band: AtomicU64,
    edited: AtomicU64,
    would_edit: AtomicU64,
    touched: AtomicU64,
    written: AtomicU64,
    first_call: AtomicBool,
    said_stream: AtomicBool,
    said_shape: AtomicBool,
    said_size: AtomicBool,
    said_key: AtomicBool,
    said_walk: AtomicBool,
    said_refused: AtomicBool,
}

impl Stats {
    const fn new() -> Self {
        Stats {
            seen: AtomicU64::new(0),
            not_ours: AtomicU64::new(0),
            unread: AtomicU64::new(0),
            key_mismatch: AtomicU64::new(0),
            walked: AtomicU64::new(0),
            walk_failed: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            out_of_band: AtomicU64::new(0),
            edited: AtomicU64::new(0),
            would_edit: AtomicU64::new(0),
            touched: AtomicU64::new(0),
            written: AtomicU64::new(0),
            first_call: AtomicBool::new(false),
            said_stream: AtomicBool::new(false),
            said_shape: AtomicBool::new(false),
            said_size: AtomicBool::new(false),
            said_key: AtomicBool::new(false),
            said_walk: AtomicBool::new(false),
            said_refused: AtomicBool::new(false),
        }
    }
}

static FN: Stats = Stats::new();
static DS: Stats = Stats::new();
static FN_STREAM: OnceLock<StreamLayout> = OnceLock::new();
static DS_STREAM: OnceLock<StreamLayout> = OnceLock::new();
/// Rows edited (or, dry, that would have been) per lever.
static ROWS_REWARD: AtomicU64 = AtomicU64::new(0);
static ROWS_POUCH: AtomicU64 = AtomicU64::new(0);
static ROWS_BREAKABLE: AtomicU64 = AtomicU64::new(0);

fn bump(a: &AtomicU64) {
    a.fetch_add(1, Ordering::Relaxed);
}

/// Hand a loader the stream layout parsed from its accessor's fill sequence,
/// before its hook is installed. `false` if one was already set.
pub fn set_stream_layout(t: Table, l: StreamLayout) -> bool {
    t.stream().set(l).is_ok()
}

/// One loader's counters, for the `[hook] stat` line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    pub seen: u64,
    pub not_ours: u64,
    pub unread: u64,
    pub key_mismatch: u64,
    pub walked: u64,
    pub walk_failed: u64,
    pub refused: u64,
    pub out_of_band: u64,
    pub edited: u64,
    pub would_edit: u64,
    /// Missions (`FactionNode`) or entries (`dropsetinfo`) those records'
    /// edits were for, dry runs included.
    pub touched: u64,
    pub written: u64,
}

/// A loader's counters right now.
pub fn counters(t: Table) -> Counters {
    let s = t.stats();
    let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
    Counters {
        seen: r(&s.seen),
        not_ours: r(&s.not_ours),
        unread: r(&s.unread),
        key_mismatch: r(&s.key_mismatch),
        walked: r(&s.walked),
        walk_failed: r(&s.walk_failed),
        refused: r(&s.refused),
        out_of_band: r(&s.out_of_band),
        edited: r(&s.edited),
        would_edit: r(&s.would_edit),
        touched: r(&s.touched),
        written: r(&s.written),
    }
}

/// `(reward, pouch, breakable)` rows edited, dry runs included.
pub fn rows_edited() -> (u64, u64, u64) {
    let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
    (r(&ROWS_REWARD), r(&ROWS_POUCH), r(&ROWS_BREAKABLE))
}

impl Counters {
    /// The body of the `[hook] stat` line. `what` names what an edited record
    /// is ("missions" for `FactionNode`, "rows" for `dropsetinfo`).
    pub fn line(&self, t: Table) -> String {
        let (what, unit) = match t {
            Table::FactionNode => ("records edited", "missions"),
            Table::Dropset => ("rows edited", "entries"),
        };
        let mut s = format!(
            "{}: records seen {}, stream unread {}, key mismatch {}, walked ok {}, walk failed {}, \
             {what} {} ({unit} {}), would edit (dry) {}, scalars written {}",
            t.name(),
            self.seen,
            self.unread,
            self.key_mismatch,
            self.walked,
            self.walk_failed,
            self.edited,
            self.touched,
            self.would_edit,
            self.written
        );
        if t == Table::Dropset {
            s.push_str(&format!(", not a lever row {}, refused {}", self.not_ours, self.refused));
        }
        if self.out_of_band > 0 {
            s.push_str(&format!(", values out of band {}", self.out_of_band));
        }
        s
    }
}

/// The non-material mission fields are single u32s. A reward plan stores each maximum
/// immediately before its minimum. Never issue half a malformed pair.
fn put(buf: usize, edit: &Edit, edits: &mut std::slice::Iter<'_, Edit>) -> Option<u64> {
    let at = buf.checked_add(edit.at)?;
    match (edit.old, edit.new) {
        (Value::U32(old), Value::U32(new)) => {
            if safe::read(at) != Some(old) { return None; }
            // SAFETY: the owned stream and scalar were validated by the record walk.
            (unsafe { safe::write(at, new) } && safe::read(at) == Some(new)).then_some(1)
        }
        (Value::I64(hi), Value::I64(new_hi)) => {
            let low = edits.next()?;
            let (Value::I64(lo), Value::I64(new_lo)) = (low.old, low.new) else { return None };
            let min_at = buf.checked_add(low.at)?;
            if min_at.checked_add(8) != Some(at) { return None; }
            // SAFETY: the loader owns the stream and both adjacent fields
            // are in the same entry of the fully walked record.
            let result = unsafe { safe::write_range((min_at, at), (lo, hi), (new_lo, new_hi), || true) };
            if result != desert_core::range::Outcome::Complete {
                crate::log!("[hook] reward range at +{}: {result:?}", low.at);
                return None;
            }
            Some(u64::from(lo != new_lo) + u64::from(hi != new_hi))
        }
        _ => None,
    }
}

/// The first call's one-off work: settle the stream layout if install time
/// could not (the probe), and print the raw values a log from a new build is
/// read for.
fn first_call(t: Table, mgr: usize, idx: usize, stream: usize) {
    let entry = manager::view_of(mgr).and_then(|(_, entries)| manager::entry(entries, idx));
    let (key, size) = entry.map_or((0, 0), |e| (e.key, e.size));
    let layout = match t.stream().get() {
        Some(l) => Some(*l),
        None => {
            let readings = StreamLayout::KNOWN.map(|l| StreamReading {
                layout: l,
                buf: safe::read_ptr(stream + l.buf as usize),
                size: safe::read::<u32>(stream + l.size as usize),
                cursor: safe::read::<u32>(stream + l.cursor as usize),
            });
            match entry.map(|e| gimmick::choose_layout(&readings, e.size)) {
                Some(Ok((l, why))) => {
                    let _ = t.stream().set(l);
                    crate::log!("[hook] {} stream layout probed on the first call: {why}", t.name());
                    Some(l)
                }
                Some(Err(why)) => {
                    crate::log!("[hook] {} stream layout unknown: {why}; nothing is patched", t.name());
                    None
                }
                None => None,
            }
        }
    };
    let Some(l) = layout else {
        crate::log!(
            "[hook] {} first call: mgr=0x{mgr:X} idx={idx} stream=0x{stream:X} entry key={key} \
             size=0x{size:X}, no stream layout",
            t.name()
        );
        return;
    };
    crate::log!(
        "[hook] {} first call: mgr=0x{mgr:X} idx={idx} stream=0x{stream:X} buf=0x{:X} size=0x{:X} \
         cursor=0x{:X} entry key={key} size=0x{size:X}",
        t.name(),
        safe::read_ptr(stream + l.buf as usize).unwrap_or(0),
        safe::read::<u32>(stream + l.size as usize).unwrap_or(0),
        safe::read::<u32>(stream + l.cursor as usize).unwrap_or(0)
    );
}

/// The manager entry of record `idx`, or `None` for every reason the record
/// is not ours to touch (counted where it is a fault).
fn entry_of(t: Table, mgr: usize, idx: usize, stream: usize) -> Option<manager::Entry> {
    let s = t.stats();
    if !s.first_call.swap(true, Ordering::Relaxed) {
        first_call(t, mgr, idx, stream);
    }
    let unread = || {
        bump(&s.unread);
        None
    };
    let Some((count, entries)) = manager::view_of(mgr) else { return unread() };
    if idx >= count as usize {
        return unread();
    }
    let Some(e) = manager::entry(entries, idx) else { return unread() };
    // The loader returns at once for a record already parsed; nothing to do.
    (e.object == 0).then_some(e)
}

/// The record's bytes out of the stream, `(address, bytes)`: the stream must
/// be the one record `e` describes, or the whole table with its cursor at
/// `e`'s file offset; either way the record is `e.size` bytes at
/// `buffer + cursor`.
fn record_bytes(t: Table, idx: usize, e: &manager::Entry, stream: usize) -> Option<(usize, Vec<u8>)> {
    let s = t.stats();
    let unread = || {
        bump(&s.unread);
        None
    };
    let Some(&l) = t.stream().get() else { return unread() };
    let (Some(buf), Some(size), Some(cursor)) = (
        safe::read_ptr(stream + l.buf as usize),
        safe::read::<u32>(stream + l.size as usize),
        safe::read::<u32>(stream + l.cursor as usize),
    ) else {
        return unread();
    };
    // Two stream shapes reach the loader on 26949954. Seen in game: at boot
    // the game parses each table whole, out of one stream over the table
    // body with the cursor at the record's file offset. Read off the lazy
    // accessor's code and not yet seen in game: a load on demand gets a
    // stream holding that one record, cursor 0.
    let one_record = cursor == 0 && size == e.size;
    let whole_table = cursor == e.file_offset && u64::from(cursor) + u64::from(e.size) <= u64::from(size);
    if !one_record && !whole_table {
        if !s.said_stream.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[hook] {} idx {idx}: stream cursor 0x{cursor:X} size 0x{size:X} is neither a one-record \
                 stream (cursor 0, size 0x{:X}) nor a whole-table one (cursor at the entry's offset \
                 0x{:X}); not patching it (logged once)",
                t.name(),
                e.size,
                e.file_offset
            );
        }
        return unread();
    }
    if !s.said_shape.swap(true, Ordering::Relaxed) {
        crate::log!(
            "[hook] {} first record stream read: {} (idx {idx}, cursor 0x{cursor:X}, stream size 0x{size:X}, \
             record size 0x{:X})",
            t.name(),
            if one_record { "one record per load" } else { "whole table, cursor at the record's offset" },
            e.size
        );
    }
    let Some(buf) = buf.checked_add(cursor as usize) else { return unread() };
    let size = e.size as usize;
    if size == 0 || size > MAX_RECORD || !manager::plausible(buf) {
        if !s.said_size.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[hook] {} idx {idx}: record size 0x{size:X} at 0x{buf:X} is not plausible; not \
                 patching it (logged once)",
                t.name()
            );
        }
        return unread();
    }
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(size).is_err() {
        return unread();
    }
    bytes.resize(size, 0);
    if !safe::read_into(buf, &mut bytes) {
        return unread();
    }
    // The prefix's key is the cheap identity check; the walk checks it again
    // with the index, but a mismatch here is its own counter.
    let key = bytes.get(..4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    if key != Some(e.key) {
        bump(&s.key_mismatch);
        if !s.said_key.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[hook] {} idx {idx}: record key {key:?} != entry key {}; not patching it (logged once)",
                t.name(),
                e.key
            );
        }
        return None;
    }
    Some((buf, bytes))
}

fn walk_failed(t: Table, key: u32, idx: usize, stop: desert_core::walk::Stop, len: usize) {
    let s = t.stats();
    bump(&s.walk_failed);
    if !s.said_walk.swap(true, Ordering::Relaxed) {
        crate::log!(
            "[hook] {} key {key} idx {idx}: the walk stopped at byte {} of {len}: {}; left vanilla \
             (logged once; the [hook] stat line counts the rest)",
            t.name(),
            stop.at,
            stop.what
        );
    }
}

/// Write `plan`'s edits into `buf` (or count them, dry). `true` when there
/// was anything to do.
fn carry_out(s: &Stats, dry: bool, buf: usize, plan: &patch::Plan) -> bool {
    s.out_of_band.fetch_add(plan.out_of_band as u64, Ordering::Relaxed);
    if plan.edits.is_empty() && plan.materials.is_empty() {
        return false;
    }
    if dry {
        bump(&s.would_edit);
        return true;
    }
    let mut n = 0u64;
    let mut edits = plan.edits.iter();
    while let Some(e) = edits.next() {
        let Some(written) = put(buf, e, &mut edits) else {
            s.written.fetch_add(n, Ordering::Relaxed);
            bump(&s.refused);
            return false;
        };
        n += written;
    }
    if !plan.materials.is_empty() {
        // SAFETY: the loader owns this stream until it returns. The walk
        // validated each field and the plan contains no funds. Recheck item
        // identity at count - 12 as well as the old count before each write.
        let result = unsafe {
            crate::materials::write_costs(buf, &plan.materials, |c| {
                c.at.checked_sub(12).and_then(|off| buf.checked_add(off))
                    .and_then(safe::read::<u32>) == Some(c.item)
            })
        };
        if result != desert_core::range::Outcome::Complete {
            s.written.fetch_add(n, Ordering::Relaxed);
            bump(&s.refused);
            crate::log!("[hook] material costs: {result:?}");
            return false;
        }
        n += plan.materials.len() as u64;
    }
    s.touched.fetch_add(plan.touched as u64, Ordering::Relaxed);
    bump(&s.edited);
    s.written.fetch_add(n, Ordering::Relaxed);
    true
}

/// Installed on the `FactionNode` record loader. Runs before the
/// deserializer, on a game thread.
///
/// # Safety
/// Called from the trampoline stub with the hooked function's first four
/// integer arguments. It only reads through `safe` and only writes into the
/// stream buffer of the record it was handed.
pub unsafe extern "system" fn on_faction_node_load(mgr: usize, status: usize, idx: usize, stream: usize) {
    let _ = status;
    let Some(cfg) = LIVE.try_load().filter(|c| c.enabled) else { return };
    let t = Table::FactionNode;
    let s = t.stats();
    bump(&s.seen);
    let idx = idx & 0xFFFF;
    let Some(e) = entry_of(t, mgr, idx, stream) else { return };
    let Some((buf, bytes)) = record_bytes(t, idx, &e, stream) else { return };
    let node = match dispatch_walk::faction_node(&bytes, e.key, idx) {
        Ok(n) => n,
        Err(stop) => return walk_failed(t, e.key, idx, stop, bytes.len()),
    };
    bump(&s.walked);
    let n = node.missions.len() as u32;
    for m in &node.missions {
        if !remember::missions().remember(e.key, idx as u32, n, m) {
            bump(&s.refused);
            return;
        }
    }
    let lev = cfg.levers();
    carry_out(s, cfg.dry_run, buf, &patch::plan_node(&node, &lev));
}

/// Installed on the `dropsetinfo` record loader. Runs before the
/// deserializer, on a game thread; touches only the rows a lever owns.
///
/// # Safety
/// As [`on_faction_node_load`].
pub unsafe extern "system" fn on_dropset_load(mgr: usize, status: usize, idx: usize, stream: usize) {
    let _ = status;
    let Some(cfg) = LIVE.try_load().filter(|c| c.enabled) else { return };
    let t = Table::Dropset;
    let s = t.stats();
    bump(&s.seen);
    let idx = idx & 0xFFFF;
    let Some(e) = entry_of(t, mgr, idx, stream) else { return };
    // Which lever owns the row, by the entry's own key, before a byte is
    // copied: 15000-odd rows are nobody's.
    let lever = dropset_table::lookup(e.key);
    let reward = dropset_table::is_dispatch_reward(e.key);
    let kind = match (lever, reward) {
        (Some(r), false) => RowKind::Lever(r.group),
        (None, true) => RowKind::Reward,
        // In both lists: the generator refuses that, so it cannot happen;
        // and if it did, two levers would compound on one row.
        (Some(_), true) => {
            bump(&s.refused);
            return;
        }
        (None, false) => {
            bump(&s.not_ours);
            return;
        }
    };
    let Some((buf, bytes)) = record_bytes(t, idx, &e, stream) else { return };
    let row = match dispatch_walk::dropset(&bytes, e.key, idx) {
        Ok(r) => r,
        Err(stop) => return walk_failed(t, e.key, idx, stop, bytes.len()),
    };
    bump(&s.walked);
    let check = match lever {
        Some(table) => patch::check_lever_row(table, e.key, &row),
        None => patch::check_weights(&row),
    };
    if let Err(why) = check {
        bump(&s.refused);
        if !s.said_refused.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[hook] dropsetinfo key {} ({}): walked, but {why:?} does not match what the table \
                 says; left vanilla (logged once)",
                e.key,
                kind.name()
            );
        }
        return;
    }
    if !remember::rows().remember(e.key, idx as u32, kind, &row) {
        bump(&s.refused);
        return;
    }
    let (factor, kinds, dry, rows) = match kind {
        RowKind::Reward => (cfg.levers().rewards, Kinds::AllButNotAnItem, cfg.dry_run, &ROWS_REWARD),
        RowKind::Lever(g) => {
            let (drops, dry) = cfg.drop_levers(desert_core::drop_levers::load());
            let rows = match g {
                RowGroup::Pouch => &ROWS_POUCH,
                RowGroup::Breakable => &ROWS_BREAKABLE,
            };
            (drops.factor(g), Kinds::ItemsOnly, dry, rows)
        }
    };
    if carry_out(s, dry, buf, &patch::plan_row(&row, factor, kinds)) {
        bump(rows);
    }
}

/// The callback each loader is hooked with.
fn callback(t: Table) -> desert_core::hook::Callback {
    match t {
        Table::FactionNode => on_faction_node_load,
        Table::Dropset => on_dropset_load,
    }
}

fn table_name_bytes(t: Table) -> &'static [u8] {
    match t {
        Table::FactionNode => gimmick::FACTION_NODE_TABLE,
        Table::Dropset => gimmick::DROPSET_TABLE,
    }
}

/// Find `t`'s record loader through `sites`, hand its hook the stream layout
/// its accessor fills, check the prologue is [`LOADER_PROLOGUE`] and patch
/// it. Every doubt is a refusal, logged: a wrong patch is a crash, a refusal
/// only a table this launch does not edit.
pub fn install_loader(module: &crate::module::ScanImage, sites: &gimmick::AccessorSites, t: Table) -> bool {
    let img = module.bytes();
    let name = table_name_bytes(t);
    let target = match sites.record_loader(img, module.base, name) {
        Ok(a) => a,
        Err(e) => {
            crate::log!("[hook] {} record loader NOT found: {e}; that table is not edited this launch", t.name());
            return false;
        }
    };
    crate::log!("[hook] {} record loader at +0x{:X} (0x{target:X})", t.name(), module.rva(target));
    match sites.stream_fill(img, name) {
        Ok(f) => {
            set_stream_layout(t, f.layout);
            let what = match f.cursor {
                gimmick::CursorFill::Register => "one record per load through this accessor, cursor 0",
                gimmick::CursorFill::FileOffset => "whole table through this accessor, cursor at the record's offset",
            };
            crate::log!(
                "[hook] {} stream layout: buffer +0x{:x} size +0x{:x} cursor +0x{:x} ({what}; parsed \
                 from the accessor's fill sequence)",
                t.name(),
                f.layout.buf,
                f.layout.size,
                f.layout.cursor
            );
        }
        Err(e) => crate::log!(
            "[hook] {} stream layout not parsed ({e}); probing the known layouts on the first call",
            t.name()
        ),
    }
    let mut have = [0u8; LOADER_STOLEN];
    if !safe::read_into(target, &mut have) {
        crate::log!("[hook] {} loader prologue at +0x{:X} unreadable; NOT hooking", t.name(), module.rva(target));
        return false;
    }
    if have != LOADER_PROLOGUE {
        crate::log!(
            "[hook] {} loader prologue is {} not {}; NOT hooking",
            t.name(),
            hex(&have),
            hex(&LOADER_PROLOGUE)
        );
        return false;
    }
    // SAFETY: `target` came from `AccessorSites::record_loader`, which finds
    // the loader by content inside the running image, and its first
    // `LOADER_STOLEN` bytes were just read back and compared byte for byte
    // with `LOADER_PROLOGUE`: three whole, position-independent instructions
    // (two rsp-relative stores and an rsp-relative word store), which the
    // stub replays after restoring the registers. The callback has the
    // four-integer-argument shape the stub calls it with. This runs at the
    // start of this subsystem's thread, as early as the scan allows. Since
    // 26949954 the loaders are called all session, and whether one can already
    // be running this early in a launch is not known; a thread inside these
    // 16 bytes at that instant is the residual risk every inline hook here
    // carries, and the gatherer's loader hook carries the same one.
    match unsafe { install(target, LOADER_STOLEN, callback(t)) } {
        Ok(h) => {
            crate::log!(
                "[hook] {} record loader +0x{:X} -> stub 0x{:X}; original bytes: {}",
                t.name(),
                module.rva(h.target),
                h.stub,
                hex(&h.original)
            );
            true
        }
        Err(e) => {
            crate::log!("[hook] {} record loader install FAILED: {e}", t.name());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_validates_the_whole_pair_before_writing() {
        let mut pair = [2i64, 5];
        let at = pair.as_mut_ptr() as usize;
        let max = Edit { at: 8, old: Value::I64(5), new: Value::I64(10) };
        let min = Edit { at: 0, old: Value::I64(2), new: Value::I64(4) };
        assert_eq!(put(at, &max, &mut [].iter()), None);
        assert_eq!(put(at, &max, &mut [max].iter()), None);
        let stale = Edit { old: Value::I64(1), ..min };
        assert_eq!(put(at, &max, &mut [stale].iter()), None);
        assert_eq!(pair, [2, 5]);
        assert_eq!(put(at, &max, &mut [min].iter()), Some(2));
        assert_eq!(pair, [4, 10]);
    }

    #[test]
    fn material_only_load_respects_preview_and_stale_lists() {
        use desert_core::dispatch_walk::fixture;
        let spec = fixture::MissionSpec {
            key: 51, duration: 160, min_operators: 3, skill_req: 66036, reward: 1015055, condition: true,
        };
        let mut raw = fixture::faction_node(77, 0, &[spec]);
        let original = raw.clone();
        let walk = |b: &[u8]| dispatch_walk::faction_node(b, 77, 0).unwrap();
        let node = walk(&raw);
        let lev = crate::config::Levers { material_reduction: 50, ..crate::config::Levers::VANILLA };
        let plan = patch::plan_node(&node, &lev);
        let stats = Stats::new();
        let addr = raw.as_mut_ptr() as usize;
        assert!(carry_out(&stats, true, addr, &plan));
        assert_eq!(raw, original);
        let last = plan.materials.last().unwrap().at;
        raw[last] ^= 1;
        assert!(!carry_out(&stats, false, addr, &plan));
        raw[last] ^= 1;
        assert_eq!(raw, original);
        assert!(carry_out(&stats, false, addr, &plan));
        let mut expected = node;
        expected.missions[0].costs[1].count.value = 113;
        expected.missions[0].costs[2].count.value = 60;
        assert_eq!(walk(&raw), expected);
        assert_eq!(stats.written.load(Ordering::Relaxed), 2);
        assert!(!carry_out(&stats, false, addr, &plan));
        assert_eq!(walk(&raw), expected);
    }

    #[test]
    fn mission_fields_refuse_stale_values() {
        let mut word = 8u32;
        let at = (&raw mut word) as usize;
        let edit = Edit { at: 0, old: Value::U32(8), new: Value::U32(1) };
        assert_eq!(put(at, &edit, &mut [].iter()), Some(1));
        assert_eq!(put(at, &edit, &mut [].iter()), None);
        assert_eq!(word, 1);
    }
}
