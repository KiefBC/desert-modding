//! Name lookup in the game's `*InfoManager` data tables. `*slot` is the
//! manager object, and its record count and entries are read through
//! [`desert_core::manager`] and nowhere else (`u32` count at `+0x20`, 48-byte
//! entries at `+0x18` with the key at `+0`, a name object at `+8` and the
//! object at `+0x20`, since 26949954; 24-byte entries at `+0x20` with the
//! object at `+8` on 26636972; through 26480954 the count was at `+8` and the
//! objects a pointer array at `+0x58`, the traversal the reference mod's
//! `FUN_1800151f0` used). Not every manager uses that entry layout: on
//! 26949954 one getter (`AIEventTableInfo`) indexes 56-byte entries. So only a
//! slot the startup scan saw indexed at 48 (`READABLE_SLOTS`) is ever read,
//! by [`manager_at`] or by the census walks over the RTTI `*InfoManager` list.
//!
//! **Records are loaded lazily and evicted since 26949954**: an entry's
//! object is null until the game asks for the record and again 30 s after it
//! last did. A record's key and name are on the entry whether or not it is
//! loaded, so lookups that only want those ([`gimmick_key`], [`gimmick_name`],
//! [`item_name`], [`item_index_by_key`]) read the entry; only the field reads
//! (a node's output list, an item's tab) need the parsed object, and decline
//! while it is not loaded.
//!
//! The global pointer slots this file needs, `iteminfo`, `gimmickinfo` and
//! `characterinfo`, are not constants here. [`resolve_slots`] asks
//! [`desert_core::gimmick::AccessorSites`] for them once at startup, which
//! finds the `mov rcx,[rip+slot]` the callers of each table's getter load, so
//! nothing in this file is a build-specific address.
//!
//! Neither is the layout of a parsed *gimmick* record: 26361232 moved its key
//! and output list, and 26949954 again, so the `gimmick_record_*` readers go
//! through a layout picked once per session from the loaded records
//! ([`maybe_probe`]). The parsed *item* record's key and name are picked the
//! same way ([`maybe_probe_items`]), against the item ids the gimmick records
//! pay out; since 26949954 the parsed item record carries no name, so only
//! its key can latch there.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use desert_core::gimmick::{ItemLayout, LayoutVote, NameAt, ParsedLayout};
use desert_core::manager::{self, Slot};

use crate::module::MainModule;
use crate::safe;

/// RVAs of the two manager slots, filled in once by [`resolve_slots`]. Empty
/// means the scan failed for that table and every lookup through it declines.
static ITEM_INFO_SLOT: OnceLock<usize> = OnceLock::new();
static GIMMICK_INFO_SLOT: OnceLock<usize> = OnceLock::new();
/// The same slot as an absolute address (`base + rva`), for the record walks
/// that pick the parsed layout ([`maybe_probe`]); the accessors they serve
/// are handed a record pointer and no module.
static GIMMICK_SLOT_ADDR: OnceLock<usize> = OnceLock::new();
/// The `iteminfo` slot as an absolute address, for [`maybe_probe_items`].
static ITEM_SLOT_ADDR: OnceLock<usize> = OnceLock::new();
/// The `characterinfo` slot as an absolute address, for `crate::species`.
/// Resolved in the same scan as the other two; only the absolute address is
/// kept, since nothing here reads that table through an RVA.
static CHARACTER_SLOT_ADDR: OnceLock<usize> = OnceLock::new();
/// Every slot RVA whose getter indexes the one entry layout
/// `desert_core::manager` reads (48 bytes at `+0x18`, object at `+0x20`), from
/// the same scan ([`desert_core::gimmick::AccessorSites::readable_slots`]).
/// On 26949954 `AIEventTableInfo` uses 56-byte entries (on 26636972 three
/// tables used 32); [`manager_at`] and the census walks below decline any slot
/// not in this list, so one of those is never read at the wrong stride. Empty
/// (everything declines) when the scan failed.
static READABLE_SLOTS: OnceLock<Vec<usize>> = OnceLock::new();

/// Is `slot_rva` a manager slot `desert_core::manager` may read?
fn readable_slot(slot_rva: usize) -> bool {
    READABLE_SLOTS.get().is_some_and(|v| v.binary_search(&slot_rva).is_ok())
}

/// The `characterinfo` manager slot, once [`resolve_slots`] found it.
pub fn character_slot_addr() -> Option<usize> {
    CHARACTER_SLOT_ADDR.get().copied()
}

/// The `iteminfo` manager slot as an absolute address, once [`resolve_slots`]
/// found it. `crate::looter::itemlog` reads item records through it from the
/// HUD's item-log handler.
pub fn item_slot_addr() -> Option<usize> {
    ITEM_SLOT_ADDR.get().copied()
}

/// Resolve an instance index even when the parsed record has been evicted.
pub(super) fn item_key(idx: u16) -> Option<u32> {
    let (count, entries) = desert_core::manager::view(item_slot_addr()?)?;
    (u32::from(idx) < count).then(|| desert_core::manager::key(entries, usize::from(idx))).flatten()
}

/// The item record's key through the latched [`ItemLayout`], or `None` while
/// no layout has latched. Unlike [`item_record_key`] it never starts a probe,
/// which walks the whole table: this is for callers on a game thread that
/// only want the key for a debug line.
pub fn item_record_key_latched(rec: usize) -> Option<u32> {
    let l = ITEM_LAYOUT.get()?;
    safe::read(rec.checked_add(l.key)?)
}

fn item_slot() -> Option<usize> {
    ITEM_INFO_SLOT.get().copied()
}

pub(super) fn gimmick_slot() -> Option<usize> {
    GIMMICK_INFO_SLOT.get().copied()
}

/// Resolve both slots by content and log one line each, in the style of
/// `game::resolve`'s `[sig]` lines. Called once at startup; a failure for one
/// table leaves the other working.
pub fn resolve_slots(m: &crate::module::ScanImage) {
    // Reuse the direct-encoding scan that resolved Harvest's record loader.
    let sites = match m.direct_accessors() {
        Ok(sites) => sites,
        Err(e) => {
            crate::log!("[slot] the accessor template could not be scanned: {e}");
            return;
        }
    };
    let readable = sites.readable_slots();
    crate::log!(
        "[slot] {} of {} settled slots index 48-byte entries (object at +0x20); the rest are not walked",
        readable.len(),
        {
            let mut all: Vec<usize> = sites.getters().iter().filter_map(|g| g.slot().ok()).collect();
            all.sort_unstable();
            all.dedup();
            all.len()
        }
    );
    let _ = READABLE_SLOTS.set(readable);
    for (name, table, cell) in [
        ("iteminfo", desert_core::gimmick::ITEM_TABLE, &ITEM_INFO_SLOT),
        ("gimmickinfo", desert_core::gimmick::GIMMICK_TABLE, &GIMMICK_INFO_SLOT),
    ] {
        match sites.manager_slot(m.bytes(), table) {
            Ok(rva) => {
                crate::log!("[slot] {name:<22} = +0x{rva:X}");
                // Runs once, so a second `set` cannot happen; ignoring it is
                // still the only sane answer if it ever did.
                let _ = cell.set(rva);
                let abs = if name == "gimmickinfo" { &GIMMICK_SLOT_ADDR } else { &ITEM_SLOT_ADDR };
                if let Some(addr) = m.base.checked_add(rva) {
                    let _ = abs.set(addr);
                }
            }
            Err(e) => crate::log!("[slot] {name:<22} NOT FOUND: {e}"),
        }
    }
    // The species table, for `crate::species`. A failure here costs only the
    // Rice Fish correction: every catch is classified by its bytes as before.
    match sites.manager_slot(m.bytes(), desert_core::gimmick::CHARACTER_TABLE) {
        Ok(rva) => {
            crate::log!("[slot] {:<22} = +0x{rva:X}", "characterinfo");
            if let Some(addr) = m.base.checked_add(rva) {
                let _ = CHARACTER_SLOT_ADDR.set(addr);
            }
        }
        Err(e) => crate::log!("[slot] {:<22} NOT FOUND: {e}; species names off", "characterinfo"),
    }
}

/// The manager object behind `slot_rva`, or `None` for a slot whose getters
/// do not index the entry layout `desert_core::manager` reads.
pub fn manager_at(m: &MainModule, slot_rva: usize) -> Option<usize> {
    if !readable_slot(slot_rva) {
        return None;
    }
    safe::read_ptr(m.base + slot_rva)
}

/// `(count, entries)` of the manager at `mgr` when the count is in
/// `1..MAX_RECORDS`, the bound every walk in this file holds a table to.
fn bounded(mgr: usize) -> Option<(usize, usize)> {
    let (count, entries) = manager::view_of(mgr)?;
    let n = count as usize;
    (n > 0 && n < MAX_RECORDS).then_some((n, entries))
}

/// [`bounded`], and the whole entries array readable: what the census walks
/// below check before reading one pointer per record.
fn walkable(mgr: usize) -> Option<(usize, usize)> {
    bounded(mgr).filter(|&(n, entries)| safe::readable(entries, manager::ENTRY_STRIDE * n))
}

/// Record `index` of the manager at `mgr`, or `None` past the count or while
/// the game has not loaded it (a null object pointer).
fn record_at(mgr: usize, index: usize) -> Option<usize> {
    let (count, entries) = manager::view_of(mgr)?;
    if index >= count as usize {
        return None;
    }
    manager::record(entries, index)
}

/// Record `index`'s key, off its manager entry: there whether or not the
/// record is loaded. `None` past the count and for an index holding no record.
fn entry_key(m: &MainModule, slot_rva: usize, index: usize) -> Option<u32> {
    let (n, entries) = bounded(manager_at(m, slot_rva)?)?;
    (index < n).then_some(())?;
    manager::key(entries, index).filter(|&k| k != 0)
}

/// Record `index`'s name, off its manager entry (`desert_core::manager::name`).
fn entry_name(m: &MainModule, slot_rva: usize, index: usize) -> Option<String> {
    let (n, entries) = bounded(manager_at(m, slot_rva)?)?;
    (index < n).then_some(())?;
    manager::name(entries, index)
}

/// The key of gimmick record `index`, off its manager entry: there whether or
/// not the record is loaded, which since 26949954 is the common case for a
/// node not in use.
pub fn gimmick_key(m: &MainModule, index: u16) -> Option<u32> {
    entry_key(m, gimmick_slot()?, usize::from(index))
}

/// The name of gimmick record `index`, off its manager entry. The parsed
/// record has carried no name since 26949954.
pub fn gimmick_name(m: &MainModule, index: u16) -> Option<String> {
    entry_name(m, gimmick_slot()?, usize::from(index))
}

/// The name of item record `index`, off its manager entry, loaded or not.
pub fn item_name(m: &MainModule, index: u16) -> Option<String> {
    entry_name(m, item_slot()?, usize::from(index))
}

pub fn record_count(m: &MainModule, slot_rva: usize) -> Option<u32> {
    let (n, _) = bounded(manager_at(m, slot_rva)?)?;
    u32::try_from(n).ok()
}

/// The name of record `id` (an index) of the table at `slot_rva`, for the
/// debug listing `game::dump_table_records`. The two tables this file knows
/// read through their latched layouts ([`item_record_name`],
/// [`gimmick_record_name`]); any other table keeps the generic
/// `**(rec+0x08)`, which is what `iteminfo` used through 25477059 and is not
/// known to hold for any table on 26361232 - the listing prints the raw
/// qwords beside it, so a wrong guess reads `?`, never misleads.
pub fn name(m: &MainModule, slot_rva: usize, id: u32) -> Option<String> {
    let (n, entries) = bounded(manager_at(m, slot_rva)?)?;
    if id as usize >= n {
        return None;
    }
    // Every table's entries carry the name since 26949954.
    if let Some(name) = manager::name(entries, id as usize) {
        return Some(name);
    }
    let rec = manager::record(entries, id as usize)?;
    if item_slot() == Some(slot_rva) {
        return item_record_name(rec);
    }
    if gimmick_slot() == Some(slot_rva) {
        return gimmick_record_name(rec);
    }
    let p = safe::read_ptr(rec + 8)?;
    let s = safe::read_ptr(p)?;
    safe::read_cstr(s, 64).filter(|s| s.len() >= 3)
}

/// key -> record pointer for every record in a table whose key is at `key_off`.
pub fn key_index(m: &MainModule, slot_rva: usize, key_off: usize) -> std::collections::HashMap<u32, usize> {
    let mut out = std::collections::HashMap::new();
    let Some((n, entries)) = manager_at(m, slot_rva).and_then(walkable) else { return out };
    for i in 0..n {
        let Some(rec) = manager::record(entries, i) else { continue };
        if let Some(k) = safe::read::<u32>(rec + key_off) {
            out.entry(k).or_insert(rec);
        }
    }
    out
}

/// Candidate name strings behind a gimmick record's +0x10 pointer.
pub fn gimmick_name_candidates(rec: usize) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(p) = safe::read_ptr(rec + 0x10) {
        if let Some(s) = safe::read_cstr(p, 64) { out.push(format!("p:{s}")); }
        if let Some(q) = safe::read_ptr(p) {
            if let Some(s) = safe::read_cstr(q, 64) { out.push(format!("*p:{s}")); }
            if let Some(r) = safe::read_ptr(q) {
                if let Some(s) = safe::read_cstr(r, 64) { out.push(format!("**p:{s}")); }
            }
        }
    }
    out
}

/// Name by the two record layouts seen so far:
///   A (iteminfo):    record+0x08 -> ptr -> ptr -> chars
///   B (gimmickinfo): record+0x10 -> ptr -> ptr -> chars   (`**(rec+0x10)`)
pub fn record_name_any(rec: usize) -> Option<String> {
    for off in [0x08usize, 0x10] {
        if let Some(p) = safe::read_ptr(rec + off) {
            if let Some(q) = safe::read_ptr(p) {
                if let Some(s) = safe::read_cstr(q, 64).filter(|s| s.len() >= 3) {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// Try every InfoManager the census knows for `id`, by index and by key at
/// +0 / +8. Logs each hit.
pub fn probe_all_tables(_m: &MainModule, census: &[(usize, usize, String)], id: u32) {
    for (rva, obj, class) in census {
        if !class.ends_with("InfoManager") {
            continue;
        }
        // Only a manager whose slot the scan confirmed reads at 24 bytes.
        if !readable_slot(*rva) {
            continue;
        }
        let Some((count, entries)) = walkable(*obj) else { continue };
        if (id as usize) < count {
            if let Some(rec) = manager::record(entries, id as usize) {
                if let Some(n) = record_name_any(rec) {
                    crate::log!("[probe] {class} (+0x{rva:X}) count={count}: [index {id}] = {n}");
                }
            }
        }
        let mut hits = 0;
        for i in 0..count {
            let Some(rec) = manager::record(entries, i) else { continue };
            for koff in [0usize, 8] {
                if safe::read::<u32>(rec + koff) == Some(id) {
                    let n = record_name_any(rec).unwrap_or_else(|| "?".into());
                    crate::log!("[probe] {class} (+0x{rva:X}) count={count}: key@+0x{koff:X} == {id} at [{i}] = {n}");
                    hits += 1;
                }
            }
            if hits >= 3 { break; }
        }
    }
}

/// Every record pointer of a table, keyed by pointer -> (table label, index).
pub fn record_pointer_set(
    census: &[(usize, usize, String)],
    classes: &[&str],
) -> std::collections::HashMap<usize, (String, usize)> {
    let mut out = std::collections::HashMap::new();
    for (rva, obj, class) in census {
        if !classes.iter().any(|c| c == class) {
            continue;
        }
        // Only a manager whose slot the scan confirmed reads at 24 bytes.
        if !readable_slot(*rva) {
            continue;
        }
        let Some((count, entries)) = walkable(*obj) else { continue };
        for i in 0..count {
            if let Some(rec) = manager::record(entries, i) {
                out.insert(rec, (class.clone(), i));
            }
        }
    }
    out
}

/// key -> [(table, index)] over the given tables, trying keys at +0 and +8.
pub fn key_index_multi(
    census: &[(usize, usize, String)],
    classes: &[&str],
) -> std::collections::HashMap<u32, Vec<(String, usize, usize)>> {
    let mut out: std::collections::HashMap<u32, Vec<(String, usize, usize)>> = std::collections::HashMap::new();
    for (rva, obj, class) in census {
        if !classes.iter().any(|c| c == class) {
            continue;
        }
        // Only a manager whose slot the scan confirmed reads at 24 bytes.
        if !readable_slot(*rva) {
            continue;
        }
        let Some((count, entries)) = walkable(*obj) else { continue };
        for i in 0..count {
            let Some(rec) = manager::record(entries, i) else { continue };
            for koff in [0usize, 8] {
                if let Some(k) = safe::read::<u32>(rec + koff) {
                    if k > 0xFFFF && k != 0xFFFF_FFFF {
                        out.entry(k).or_default().push((class.clone(), i, rec));
                    }
                }
            }
        }
    }
    out
}

/// Gimmick record by index (the u16 the game stores on the component).
/// Records are lazily loaded by the game; a null slot means "not loaded yet".
pub fn gimmick_record(m: &MainModule, index: u16) -> Option<usize> {
    record_at(manager_at(m, gimmick_slot()?)?, usize::from(index))
}

/// The record's `u32` key, at the latched layout's `key`: `+0x08` through
/// 25477059 ([`ParsedLayout::OLD`]) and again on 26949954
/// ([`ParsedLayout::LAZY`]), `+0x10` on 26361232 through 26636972
/// ([`ParsedLayout::NEW`]). Until a layout latches it reads the old one.
/// [`gimmick_key`] reads the entry's key instead, which needs no layout.
pub fn gimmick_record_key(rec: usize) -> Option<u32> {
    safe::read(rec.checked_add(record_layout().key)?)
}

/// The record's name, `**(rec+0x10)` as through 25477059, for the debug
/// listing only: no parsed record has carried its name since 26949954, and
/// [`gimmick_name`] reads the entry's instead.
pub fn gimmick_record_name(rec: usize) -> Option<String> {
    read_name(rec, NameAt::OLD)
}

fn read_name(rec: usize, at: NameAt) -> Option<String> {
    desert_core::gimmick::read_name_at(rec, at, &read_bytes)
}

// ---------------------------------------------------------------------------
// The parsed gimmick record layout, latched once per session
// ---------------------------------------------------------------------------
//
// Build 26361232 moved the parsed record object (`ParsedLayout::NEW`): the
// key from `+0x08` to `+0x10`, where the name pointer used to be, and the
// output list from an inline `{ptr, u32 size, u32 cap}` at `+0x278` to a
// pointer at `+0x128` to that header. Read through the old offsets every
// node's key was wrong and its name unreadable, so no node had a family and
// auto-loot found no target. The yield half probes the same move from the
// records it remembered at load time (`gatherer::hook::parsed_layout`); the
// looter has no such samples, so it picks among the known layouts by walking
// the manager's loaded records against the gather keys `collect` knows, and
// then finds the name by matching `collect`'s names.

/// The layout, once at least [`MIN_AGREE`] records agreed on it.
static LAYOUT: OnceLock<ParsedLayout> = OnceLock::new();

/// Bookkeeping for the probe; only the unlatched path takes the lock, and
/// with `try_lock`, so the accessors never wait on it.
struct ProbeState {
    last: Option<Instant>,
    layout_misses: u32,
    layout_warned: bool,
}

static PROBE: Mutex<ProbeState> =
    Mutex::new(ProbeState { last: None, layout_misses: 0, layout_warned: false });

/// Records that must agree before anything latches.
const MIN_AGREE: usize = 3;
/// A walk stops early once a candidate has this many votes.
const ENOUGH: usize = 16;
/// The cap the manager's record count is held to, as everywhere in this file.
const MAX_RECORDS: usize = 0x40000;
/// How often an unlatched probe walks the table.
const PROBE_EVERY: Duration = Duration::from_secs(5);
/// ... and after its WARN line has been printed.
const PROBE_EVERY_AFTER_WARN: Duration = Duration::from_secs(60);
/// Walks over loaded records that found nothing before the WARN line: the
/// table is still filling in for the first few.
const WARN_AFTER: u32 = 3;

/// A guarded read of `len` bytes at `addr`, for the pure readers in
/// `desert_core::gimmick`.
pub(crate) fn read_bytes(addr: usize, len: usize) -> Option<Vec<u8>> {
    if !manager::plausible(addr) {
        return None;
    }
    let mut v = Vec::new();
    v.try_reserve_exact(len).ok()?;
    v.resize(len, 0);
    safe::read_into(addr, &mut v).then_some(v)
}

/// The layout to read records through now: the latched one, else
/// [`ParsedLayout::OLD`]. Probes (rate-limited) while unlatched.
fn record_layout() -> ParsedLayout {
    if let Some(l) = LAYOUT.get() {
        return *l;
    }
    maybe_probe();
    LAYOUT.get().copied().unwrap_or(ParsedLayout::OLD)
}

/// One rate-limited walk of the gimmick manager's loaded records, voting for
/// a layout while none is latched. Nothing latches on a walk that found fewer
/// than [`MIN_AGREE`] agreeing records - the table may still be loading, and
/// since 26949954 only the records the game is using right now are loaded -
/// so a later call tries again. (Through 26636972 this walk also latched the
/// record's name place; names are read off the manager entries now.)
fn maybe_probe() {
    let Ok(mut st) = PROBE.try_lock() else { return };
    let every = if st.layout_warned { PROBE_EVERY_AFTER_WARN } else { PROBE_EVERY };
    if st.last.is_some_and(|t| t.elapsed() < every) {
        return;
    }
    st.last = Some(Instant::now());
    let Some(&slot) = GIMMICK_SLOT_ADDR.get() else { return };
    let Some((count, entries)) = manager::view(slot) else { return };
    let n = (count as usize).min(MAX_RECORDS);

    if LAYOUT.get().is_some() {
        return;
    }
    let mut vote = LayoutVote::default();
    let mut loaded = 0usize;
    for i in 0..n {
        let Slot::Loaded(rec) = manager::slot(entries, i) else { continue };
        loaded += 1;
        vote.observe(rec, |k| crate::collect::family_by_key(k).is_some(), &read_bytes);
        if vote.best() >= ENOUGH {
            break;
        }
    }
    match vote.verdict(MIN_AGREE) {
        Some(l) => {
            let _ = LAYOUT.set(l);
            crate::log!(
                "[yield] parsed layout: {} (gather records agreeing per known layout {:?}, {loaded} loaded records walked)",
                l.describe(),
                vote.hits()
            );
        }
        None if loaded > 0 => {
            st.layout_misses += 1;
            if st.layout_misses >= WARN_AFTER && !st.layout_warned {
                st.layout_warned = true;
                crate::log!(
                    "[yield] WARN no known parsed gimmick layout reads {MIN_AGREE} gather records ({loaded} loaded of {count}; votes per known layout {:?}); reading the old one ({}), so node outputs may not be read",
                    vote.hits(),
                    ParsedLayout::OLD.describe()
                );
            }
        }
        None => {}
    }
}

/// Item record by index (the u16 an inventory slot stores at +0x08).
pub fn item_record(m: &MainModule, index: u16) -> Option<usize> {
    record_at(manager_at(m, item_slot()?)?, usize::from(index))
}

/// The default inventory tab id of an item record: the first of ItemInfo's twelve
/// `u16` inventory fields (`analysis/economy.py` `u240`), which the deserialiser
/// stores converted from the table's inventory key to a tab index (key - 1:
/// Arrow's key 2 reads tab 1). `@0x248` on 26480954 (`+0x240` on 26361232, moved
/// +8 by the two ItemInfo strings 26423880 inserted; `@0x428` through 25477059,
/// where the record layout differed). Verified on 26480954 from an F11
/// `[itemrec]` dump (2026-11-06, `analysis/item_tab_probe.py`): 8 of 10 records
/// hold the tab they sit in, the other two are tab-7 collection items whose
/// default is 1, and all 10 equal the static `u240[0]` minus one. `0x428` reads
/// 0 on every record there. Feeds only the F11 survey's `tab=` display.
pub const ITEM_TAB_OFF: usize = 0x248;

/// The item record's `u32` key, through the latched [`ItemLayout`]: `@0`
/// through 25477059, wherever [`maybe_probe_items`] found it on a later
/// build. Until a layout latches it reads the old one.
pub fn item_record_key(rec: usize) -> Option<u32> {
    safe::read(rec.checked_add(item_layout().key)?)
}

/// The item record's name, through the latched [`ItemLayout`]
/// (`**(rec+0x08)` through 25477059).
pub fn item_record_name(rec: usize) -> Option<String> {
    read_name(rec, item_layout().name)
}

/// See [`ITEM_TAB_OFF`]: the item's default tab (-1 = none).
pub fn item_record_tab(rec: usize) -> Option<i16> {
    safe::read(rec.checked_add(ITEM_TAB_OFF)?)
}

/// Item record index for a key, by scanning the manager entries' own keys (a
/// few thousand reads; call rarely and cache). Since 26949954 the entry is
/// where the key is whether or not the record is loaded, so this no longer
/// needs an item layout or a loaded record.
pub fn item_index_by_key(m: &MainModule, key: u32) -> Option<u16> {
    if key == 0 {
        return None;
    }
    let (count, entries) = bounded(manager_at(m, item_slot()?)?)?;
    (0..count).find(|&i| manager::key(entries, i) == Some(key)).and_then(|i| u16::try_from(i).ok())
}

// ---------------------------------------------------------------------------
// The parsed item record layout, latched once per session
// ---------------------------------------------------------------------------
//
// Through 25477059 an item record was `u32 key @0, **(rec+0x08)` name. On
// 26361232 that reading gave heap-pointer halves for keys (`key=313907456`)
// and no names, which is the shape of the gimmick record's move but is not
// proven to be the same move, so nothing here assumes it: the key offset is
// where several item ids that the loaded gather records pay out are found as
// keys, unique over the table, and the name is the place most records read an
// identifier from, settled by the money record (`Money_Copper`, key 1) when
// two places qualify (`desert_core::gimmick::probe_item_layout`).

/// The layout, once a probe chose one.
static ITEM_LAYOUT: OnceLock<ItemLayout> = OnceLock::new();

struct ItemProbeState {
    last: Option<Instant>,
    misses: u32,
    warned: bool,
}

/// Bookkeeping for the item probe; taken with `try_lock` only.
static ITEM_PROBE: Mutex<ItemProbeState> = Mutex::new(ItemProbeState { last: None, misses: 0, warned: false });

/// Known item ids collected from the gather records before the item probe
/// stops looking for more.
const KNOWN_ITEMS_ENOUGH: usize = 64;

/// The item layout to read through now: the latched one, else
/// [`ItemLayout::OLD`]. Probes (rate-limited, never on the game thread) while
/// unlatched.
fn item_layout() -> ItemLayout {
    if let Some(l) = ITEM_LAYOUT.get() {
        return *l;
    }
    maybe_probe_items();
    ITEM_LAYOUT.get().copied().unwrap_or(ItemLayout::OLD)
}

/// The item ids the loaded gather records pay out, read through the latched
/// gimmick layout (`parsed_outputs`). Empty until that layout latches: an
/// output list read through a wrong layout proves nothing.
fn known_item_ids() -> std::collections::HashSet<u32> {
    let mut out = std::collections::HashSet::new();
    // Give the gimmick probe its chance first; it is rate-limited itself.
    let _ = record_layout();
    let Some(&layout) = LAYOUT.get() else { return out };
    let Some(&slot) = GIMMICK_SLOT_ADDR.get() else { return out };
    let Some((count, entries)) = manager::view(slot) else { return out };
    for i in 0..(count as usize).min(MAX_RECORDS) {
        let Slot::Loaded(rec) = manager::slot(entries, i) else { continue };
        let Some(key) = rec.checked_add(layout.key).and_then(safe::read::<u32>) else { continue };
        if crate::collect::family_by_key(key).is_none() {
            continue;
        }
        if let Some(outputs) = desert_core::gimmick::parsed_outputs(rec, &layout, &read_bytes) {
            out.extend(outputs.iter().map(|o| o.item));
        }
        if out.len() >= KNOWN_ITEMS_ENOUGH {
            break;
        }
    }
    out
}

/// One rate-limited walk of the item manager's loaded records, latching
/// [`ITEM_LAYOUT`] when `probe_item_layout` chooses one. Skipped on the game
/// thread (the skin flush reaches the item readers from the sweep hook), so
/// a full-table walk never lands inside a game frame.
fn maybe_probe_items() {
    if crate::looter::events::game_thread_id() != 0 {
        // SAFETY: `GetCurrentThreadId` takes no arguments and only reads the
        // calling thread's own TEB; it is sound to call from any thread.
        let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        if tid == crate::looter::events::game_thread_id() {
            return;
        }
    }
    let Ok(mut st) = ITEM_PROBE.try_lock() else { return };
    let every = if st.warned { PROBE_EVERY_AFTER_WARN } else { PROBE_EVERY };
    if st.last.is_some_and(|t| t.elapsed() < every) {
        return;
    }
    st.last = Some(Instant::now());
    let Some(&slot) = ITEM_SLOT_ADDR.get() else { return };
    let Some((count, entries)) = manager::view(slot) else { return };
    let objs: Vec<usize> = (0..(count as usize).min(MAX_RECORDS))
        .filter_map(|i| match manager::slot(entries, i) {
            Slot::Loaded(rec) => Some(rec),
            _ => None,
        })
        .collect();
    if objs.is_empty() {
        return;
    }
    let known = known_item_ids();
    let line = match desert_core::gimmick::probe_item_layout(&objs, &known, &read_bytes) {
        Ok(l) => {
            let _ = ITEM_LAYOUT.set(l);
            Some(format!(
                "[item] record layout: {} ({} loaded item records, {} known item ids from gather records)",
                l.describe(),
                objs.len(),
                known.len()
            ))
        }
        Err(why) => {
            st.misses += 1;
            (st.misses >= WARN_AFTER && !st.warned).then(|| {
                st.warned = true;
                format!(
                    "[item] WARN no item record layout validates ({why}); reading the old one ({}), so bag names and keys, the full-bag check and [skin] names may be wrong",
                    ItemLayout::OLD.describe()
                )
            })
        }
    };
    drop(st);
    if let Some(line) = line {
        crate::log!("{line}");
    }
}

/// Resource outputs of a constructed gimmick record, from the record
/// deserializer (`FUN_141472070` on build 25116796, `FUN_1414711e0` on
/// 25246367, `+0x17EFF90` on 26949954). Through 25477059 one vector inline at
/// `record+0x278`, `{ptr data @0, u32 size @8, u32 cap @0xC}`; since 26361232
/// a pointer at `record+0x128` to that same header. Either way 16-byte
/// elements `{Block* @0, u32 @8}` whose `+8` is zero on gather records, and a
/// block with `u64 min @0x20`, `u64 max @0x28` and the item id as the low
/// dword of `u64 @0x68` through 26636972 (`+0x38`, `+0x40`, `+0x80` on
/// 26949954, `ParsedLayout::LAZY`). Read through the latched [`ParsedLayout`]
/// (`desert_core::gimmick::parsed_outputs`); `None` while the record is not
/// loaded.
/// One resource-output block of a gimmick record: a gather pays out exactly one
/// of these, rolled between `min` and `max`. Both are already multiplied if
/// the yield half patched the raw bytes before deserialization.
pub struct DropOutput {
    pub item: u32,
    pub min: u64,
    pub max: u64,
}

/// Every output block of a constructed gimmick record, in vector order.
///
/// Any layout surprise (a bad count, an unreadable element, a nonzero element
/// item that disagrees with its block, an implausible quantity) returns `None` for
/// the whole record rather than a half-right list. `None` is not an error: the
/// caller falls back to the learned-yield path (`events::yield_of`).
pub fn gimmick_record_drops(rec: usize) -> Option<Vec<DropOutput>> {
    let layout = record_layout();
    let outputs = desert_core::gimmick::parsed_outputs(rec, &layout, &read_bytes)?;
    Some(outputs.into_iter().map(|o| DropOutput { item: o.item, min: o.min, max: o.max }).collect())
}

/// Synthetic module slots used only by the isolated Windows replay process.
#[cfg(test)]
pub(super) fn replay_slots(base: usize) {
    GIMMICK_INFO_SLOT.set(0).unwrap();
    ITEM_INFO_SLOT.set(32).unwrap();
    READABLE_SLOTS.set(vec![0, 32]).unwrap();
    CHARACTER_SLOT_ADDR.set(base + 8).unwrap();
    ITEM_SLOT_ADDR.set(base + 32).unwrap();
}
