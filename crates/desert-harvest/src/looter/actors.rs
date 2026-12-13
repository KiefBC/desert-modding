//! Read-only view of the game's actor manager and its actors.
//!
//! Layout knowledge:
//! - The manager singleton is reachable through a global pointer in one of the
//!   exe's writable data sections; the object starts with the
//!   `ClientActorManager` vtable and is 0x498 bytes.
//! - The per-frame sweep walks `Actor** items` at +0x438 with `u32 count` at +0x440.
//!   Other `{u32 count; u32 capacity; Actor** items}` headers inside the object
//!   are transient work lists.
//! - `actor+0x60` is the entity id (u32; the player's starts with 0xA0).
//! - `actor+0x68 -> +0x1A0` is the transform; position floats at +0xB4/+0xB8/+0xBC,
//!   plus an attachment offset at +0xEC/+0xF0/+0xF4 when the u32 at +0xC8 is
//!   neither 0 nor 0xFFFFFFFF.
//!
//! What a creature *is* - the actor type byte and the bug/fish class lists -
//! is not here: it lives in `desert_core::creature`, because Desert
//! Gatherer's catch-count hook has to agree with this file about it. What
//! stays here is how the looter *reaches* those bytes on an arbitrary actor
//! (by RTTI or verified native component slots) and what it does with the answer.

use desert_core::creature::{self, SpeciesClass};
pub use super::classification::{
    container_class, corpse_kind, is_basic_item_record, is_gear_item_record, is_ground_item_record,
    is_owned_or_special, owner_verdict, Catchable, Corpse, CorpseSwitches, Kind, NodeIdentity, Owner,
    StatusBytes, Vec3, BODY_TYPES, GEAR_RECORD_PREFIXES, NO_OWNER,
};
use crate::module::MainModule;
use crate::safe;

pub const MAX_ACTORS: usize = 4000;
/// Manager object size from its constructor's allocation (build 25116796).
pub const MANAGER_SIZE: usize = 0x498;
/// Offsets of the per-frame sweep list (from the single caller of `area_sweep`).
pub const SWEEP_ITEMS_OFF: usize = 0x438;
pub const SWEEP_COUNT_OFF: usize = 0x440;

// Scan current globals in bounded chunks. The startup snapshot is stale by
// the time a world loads. Skip an unreadable page without using partial data.
fn visit_globals(m: &MainModule, mut visit: impl FnMut(usize, usize) -> bool) {
    let mut page = [0u8; 4096];
    for s in m.headers.sections.iter().filter(|s| s.is_data()) {
        let start = s.virtual_address as usize;
        let end = (start + s.virtual_size.max(s.raw_size) as usize).min(m.size);
        for off in (start..end).step_by(page.len()) {
            let len = (end - off).min(page.len());
            let Some(buf) = page.get_mut(..len) else { continue };
            if !safe::read_into(m.base + off, buf) { continue; }
            for (i, word) in buf.as_chunks::<8>().0.iter().enumerate() {
                let p = usize::from_le_bytes(*word);
                if (0x10000..0x7FFF_FFFF_FFFF).contains(&p) && !m.contains(p) && visit(off + 8 * i, p) {
                    return;
                }
            }
        }
    }
}

/// Return (slot address, object address) for the first matching manager.
pub fn find_manager(m: &MainModule, vtables: &[u64]) -> Option<(usize, usize)> {
    let mut found = None;
    visit_globals(m, |off, p| {
        if safe::read::<u64>(p).is_some_and(|vt| vtables.contains(&vt)) {
            found = Some((m.base + off, p));
        }
        found.is_some()
    });
    found
}

pub(super) fn client_manager_slot(client_slot: usize) -> Option<usize> {
    safe::read_ptr(client_slot)?.checked_add(0x30)
}

/// Re-read the global slot; the manager can be re-created on loading screens.
pub fn find_manager_current(w: &crate::looter::game::World) -> Option<usize> {
    if let Some(client) = w.client_slot {
        if client_manager_slot(client)? != w.manager_slot { return None; }
    }
    safe::read_ptr(w.manager_slot).filter(|&p| p == w.manager && safe::readable(p, MANAGER_SIZE))
}

#[derive(Debug, Clone, Copy)]
pub struct ActorList {
    pub header_off: usize,
    pub count: u32,
    pub capacity: u32,
    pub items: usize,
}

impl ActorList {
    /// Non-null, readable actor pointers, at most MAX_ACTORS.
    pub fn actors(&self) -> Vec<usize> {
        let n = (self.count as usize).min(MAX_ACTORS);
        (0..n)
            .filter_map(|i| safe::read_ptr(self.items + i * 8))
            .filter(|&a| safe::readable(a, 0x100))
            .collect()
    }
}

/// Container object hanging off the manager (build 25116796): `ClientActorContainer`.
pub const CONTAINER_OFF: usize = 0x008;
/// The player actor hangs directly off the manager; it is not in the eid map.
pub const PLAYER_OFF: usize = 0x050;

pub fn player_actor(manager: usize) -> Option<usize> {
    safe::read_ptr(manager + PLAYER_OFF)
        .filter(|&a| safe::readable(a, 0x100) && actor_eid(a).is_some_and(is_player_eid))
}
/// How much of the container to scan for list headers.
pub const CONTAINER_SCAN: usize = 0x800;

/// Every `{u32 count; u32 capacity; Actor** items}`-shaped header inside `obj[..size]`.
pub fn candidate_lists_in(obj: usize, size: usize) -> Vec<ActorList> {
    let mut out = Vec::new();
    for off in (0x08..size.saturating_sub(0x10)).step_by(8) {
        let (Some(count), Some(capacity)) =
            (safe::read::<u32>(obj + off), safe::read::<u32>(obj + off + 4))
        else {
            continue;
        };
        let Some(items) = safe::read_ptr(obj + off + 8) else { continue };
        if count == 0 || capacity == 0 || count > capacity || capacity > 0x10000 {
            continue;
        }
        if !safe::readable(items, 8 * count as usize) {
            continue;
        }
        out.push(ActorList { header_off: off, count, capacity, items });
    }
    out
}

/// Lists inside the manager itself.
pub fn candidate_lists(manager: usize) -> Vec<ActorList> {
    candidate_lists_in(manager, MANAGER_SIZE)
}

/// Lists inside the `ClientActorContainer` the manager points at.
pub fn container_lists(manager: usize) -> Option<(usize, Vec<ActorList>)> {
    let c = safe::read_ptr(manager + CONTAINER_OFF)?;
    if !safe::readable(c, 0x40) {
        return None;
    }
    Some((c, candidate_lists_in(c, CONTAINER_SCAN)))
}

/// A candidate evaluated once: its readable actors and whether the player is among them.
pub struct Evaluated {
    pub source: &'static str,
    pub list: ActorList,
    pub actors: Vec<usize>,
    pub has_player: bool,
}

pub fn evaluate(source: &'static str, lists: Vec<ActorList>) -> Vec<Evaluated> {
    lists
        .into_iter()
        .map(|list| {
            let actors = list.actors();
            let has_player = actors.iter().any(|&a| actor_eid(a).is_some_and(is_player_eid));
            Evaluated { source, list, actors, has_player }
        })
        .collect()
}

pub fn evaluate_lists(manager: usize) -> Vec<Evaluated> {
    let mut out = evaluate("mgr", candidate_lists(manager));
    if let Some((_, lists)) = container_lists(manager) {
        out.extend(evaluate("ctr", lists));
    }
    out
}

/// The real actor list: contains the player, and among those the most entries.
pub fn pick_actor_list(evaluated: Vec<Evaluated>) -> Option<Evaluated> {
    evaluated
        .into_iter()
        .max_by_key(|e| (e.has_player as u32, e.actors.len() as u32, e.list.capacity))
}

pub struct RawItem {
    pub value: u64,
    pub readable: bool,
    pub eid: Option<u32>,
    pub class: Option<String>,
    pub sub28_class: Option<String>,
}

/// Raw qwords at the start of the item array, with what they look like.
pub fn raw_items(m: &MainModule, list: &ActorList, n: usize) -> Vec<RawItem> {
    (0..n.min(list.count as usize))
        .filter_map(|i| {
            let value: u64 = safe::read(list.items + i * 8)?;
            let p = value as usize;
            let readable = p != 0 && safe::readable(p, 0x100);
            let (eid, class, sub28_class) = if readable {
                (
                    actor_eid(p),
                    rtti_name(m, p).map(|s| short_name(&s)),
                    safe::read_ptr(p + 0x28).and_then(|s| rtti_name(m, s)).map(|s| short_name(&s)),
                )
            } else {
                (None, None, None)
            };
            Some(RawItem { value, readable, eid, class, sub28_class })
        })
        .collect()
}

pub fn actor_eid(actor: usize) -> Option<u32> {
    safe::read(actor + 0x60)
}

pub fn is_player_eid(eid: u32) -> bool {
    eid & 0xFF00_0000 == 0xA000_0000
}

pub fn actor_position(actor: usize) -> Option<Vec3> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let tf = safe::read_ptr(sub + 0x1A0)?;
    if !safe::readable(tf, 0xF8) {
        return None;
    }
    let mut p = Vec3 {
        x: safe::read(tf + 0xB4)?,
        y: safe::read(tf + 0xB8)?,
        z: safe::read(tf + 0xBC)?,
    };
    let attach: u32 = safe::read(tf + 0xC8)?;
    if attach != 0 && attach != 0xFFFF_FFFF {
        let (ox, oy, oz): (f32, f32, f32) =
            (safe::read(tf + 0xEC)?, safe::read(tf + 0xF0)?, safe::read(tf + 0xF4)?);
        if ox.is_finite() && oy.is_finite() && oz.is_finite() {
            p.x += ox;
            p.y += oy;
            p.z += oz;
        }
    }
    if p.x.is_finite() && p.y.is_finite() && p.z.is_finite() {
        Some(p)
    } else {
        None
    }
}

/// MSVC RTTI class name of a live object, if its vtable is inside the module.
pub fn rtti_name(m: &MainModule, obj: usize) -> Option<String> {
    let vt = safe::read_ptr(obj)?;
    if !m.contains(vt) {
        return None;
    }
    let col = safe::read_ptr(vt - 8)?;
    if !m.contains(col) || safe::read::<u32>(col)? != 1 {
        return None;
    }
    let td_rva: u32 = safe::read(col + 0xC)?;
    let name = m.base + td_rva as usize + 0x10;
    if !m.contains(name) {
        return None;
    }
    let s = safe::read_cstr(name, 96)?;
    if s.starts_with(".?A") {
        Some(s)
    } else {
        None
    }
}

// The module and its component layout are fixed for this process. Only
// published when both component readers and the table slot agree at startup.
static NATIVE_COMPONENTS: std::sync::OnceLock<()> = std::sync::OnceLock::new();

pub(super) fn use_native_components() {
    let _ = NATIVE_COMPONENTS.set(());
}

/// Name only the component slots the native accessors establish. Require
/// each live object to have an in-module vtable. A type-7 gimmick must also
/// resolve to a real record in the independently discovered table.
fn native_components(m: &MainModule, actor: usize, sub: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let component = |off| {
        let c = safe::read_ptr(sub + off)?;
        m.contains(safe::read_ptr(c)?).then_some(c)
    };
    if component(0x20).is_some() {
        out.push((0x20, "ClientStatusActorComponent".into()));
    }
    match creature::type_byte(actor) {
        Some(7) => {
            if component(0x30)
                .and_then(|c| safe::read::<u16>(c + GIMMICK_RECORD_INDEX_OFF))
                .and_then(|idx| super::tables::gimmick_key(m, idx)).is_some()
            {
                out.push((0x30, "ClientGimmickActorComponent".into()));
            }
        }
        Some(_) if component(0x40).is_some() => {
            out.push((0x40, "ClientCharacterControlActorComponent".into()));
        }
        _ => {}
    }
    out
}

/// Component identities on the actor's sub-object, by verified slots or RTTI.
pub fn component_names(m: &MainModule, actor: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    if let Some(sub) = safe::read_ptr(actor + 0x68) {
        if NATIVE_COMPONENTS.get().is_some() {
            return native_components(m, actor, sub);
        }
        for off in (0..0x88).step_by(8) {
            if let Some(c) = safe::read_ptr(sub + off) {
                if let Some(n) = rtti_name(m, c) {
                    out.push((off, n));
                }
            }
        }
    }
    out
}

/// `ClientGimmickActorComponent` -> `Gimmick`, for compact survey lines.
pub fn component_label(short: &str) -> String {
    short
        .trim_start_matches("Client")
        .trim_end_matches("ActorComponent")
        .trim_end_matches("Component")
        .to_string()
}

/// Turn `.?AVClientGimmickActorComponent@pa@@` into `ClientGimmickActorComponent`.
pub fn short_name(mangled: &str) -> String {
    mangled
        .trim_start_matches(".?AV")
        .trim_start_matches(".?AU")
        .split('@')
        .next()
        .unwrap_or(mangled)
        .to_string()
}

/// Every writable-section global that points at a heap object with an RTTI
/// class name: (slot RVA, object, class). Deduplicated by class, first slot kept.
pub fn global_object_census(m: &MainModule) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    visit_globals(m, |off, p| {
        if let Some(name) = rtti_name(m, p) {
            let short = short_name(&name);
            if !out.iter().any(|(_, _, n)| *n == short) {
                out.push((off, p, short));
            }
        }
        false
    });
    out
}

/// Pointer fields of an object that reference RTTI-named objects: (offset, target, class).
pub fn object_fields(m: &MainModule, obj: usize, size: usize) -> Vec<(usize, usize, String)> {
    (0..size)
        .step_by(8)
        .filter_map(|off| {
            let p = safe::read_ptr(obj + off)?;
            let name = rtti_name(m, p)?;
            Some((off, p, short_name(&name)))
        })
        .collect()
}

/// What the reference mod reads off a `ClientGimmickActorComponent`.
#[derive(Debug, Default, Clone)]
pub struct GimmickInfo {
    pub comp_off: usize,
    /// `comp+0xC0 -> u32`; 0xFFFFFFFF means "no instance".
    pub instance: Option<u32>,
    /// `comp+0xE0 -> u16` record id into gimmickinfo/iteminfo.
    pub record_id: Option<u16>,
    /// `comp+0xE0 -> byte +5`.
    pub kind: Option<u8>,
}

pub fn gimmick_info(m: &MainModule, actor: usize) -> Option<GimmickInfo> {
    let (off, _) = component_names(m, actor)
        .into_iter()
        .find(|(_, n)| n.contains("ClientGimmickActorComponent"))?;
    let sub = safe::read_ptr(actor + 0x68)?;
    let comp = safe::read_ptr(sub + off)?;
    let mut g = GimmickInfo { comp_off: off, ..Default::default() };
    if let Some(p) = safe::read_ptr(comp + 0xC0) {
        g.instance = safe::read(p);
    }
    if let Some(p) = safe::read_ptr(comp + 0xE0) {
        g.record_id = safe::read(p);
        g.kind = safe::read(p + 5);
    }
    Some(g)
}

/// The entity-id -> actor map inside `ClientActorContainer` (build 25116796):
/// `{u32 ?, u32 ?, u32 count, u32 buckets, Key* keys, Slot** values}` at +0x88.
/// The value array has `count` slot pointers; the key array is a hash chain
/// (its length is not `count`) and is not used for enumeration.
pub const EIDMAP_OFF: usize = 0x88;

#[derive(Debug, Clone, Copy)]
pub struct EidMap {
    pub count: u32,
    pub capacity: u32,
    pub keys: usize,
    pub values: usize,
}

pub fn eid_map(container: usize) -> Option<EidMap> {
    let base = container + EIDMAP_OFF;
    let count: u32 = safe::read(base + 0x8)?;
    let capacity: u32 = safe::read(base + 0xC)?;
    let keys = safe::read_ptr(base + 0x10)?;
    let values = safe::read_ptr(base + 0x18)?;
    // `capacity` is the key hash's bucket count, not an upper bound on `count`
    // (207 entries with 167 was seen live), and it grows with session uptime:
    // four F11 presses ~90 minutes in read 74997, 75283, 78305 and 78942 while
    // `count` stayed 2394 throughout. It is therefore **not** range-checked -
    // it once was, against 0x10000, which silently shut the whole looter down
    // an hour into every session, because `eid_map` is the single gate in front
    // of `game::scene`. Nothing enumerates by it either; `entries()` walks the
    // value array by `count` alone, so the count's own bound below, the value
    // array's readability, and the per-slot checks in `entries()` are the real
    // safety gate. `capacity` is still read and kept on the struct to document
    // the header's shape and to give the regression test something to assert;
    // the survey's rejection diagnostic that made this findable reads the same
    // word straight out of game memory, not off this struct.
    if count == 0 || count > 0x10000 {
        return None;
    }
    if !safe::readable(values, 8 * count as usize) {
        return None;
    }
    Some(EidMap { count, capacity, keys, values })
}

/// Inside each value slot: `+0x04 u32 eid`, `+0x08 Actor*`.
pub const SLOT_EID_OFF: usize = 0x04;
pub const SLOT_ACTOR_OFF: usize = 0x08;

impl EidMap {
    /// (eid from the slot, actor pointer from the slot), readable only.
    /// The key array is a hash chain and is not index-aligned with the values.
    pub fn entries(&self) -> Vec<(u32, usize)> {
        self.indexed().map(|(_, eid, actor)| (eid, actor)).collect()
    }

    pub fn indexed(&self) -> impl Iterator<Item = (usize, u32, usize)> + '_ {
        (0..self.count as usize).filter_map(|i| {
            let (eid, actor) = self.at(i)?;
            Some((i, eid, actor))
        })
    }

    /// Resolve just the selected slot again on the game thread.
    pub fn at(&self, index: usize) -> Option<(u32, usize)> {
        if index >= self.count as usize { return None; }
        let slot = safe::read_ptr(self.values.checked_add(index * 8)?)?;
        let eid = safe::read(slot.checked_add(SLOT_EID_OFF)?)?;
        let actor = safe::read_ptr(slot.checked_add(SLOT_ACTOR_OFF)?)?;
        safe::readable(actor, 0x100).then_some((eid, actor))
    }
}

/// Resource path of a gimmick node, present once the game has filled in the
/// node's interaction data: `Catch component + 0xE0 -> chars` (also mirrored
/// at `Attack + 0x70`).
pub const CATCH_PATH_OFF: usize = 0xE0;
pub const ATTACK_PATH_OFF: usize = 0x70;

pub fn node_path(m: &MainModule, actor: usize) -> Option<String> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let comps = component_names(m, actor);
    for (needle, off) in [("ClientCatchActorComponent", CATCH_PATH_OFF), ("ClientAttackActorComponent", ATTACK_PATH_OFF)] {
        if let Some((coff, _)) = comps.iter().find(|(_, n)| n.contains(needle)) {
            if let Some(comp) = safe::read_ptr(sub + coff) {
                if let Some(p) = safe::read_ptr(comp + off) {
                    if let Some(s) = safe::read_cstr(p, 256) {
                        if s.starts_with('/') {
                            return Some(s);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Node name the way the reference mod reads it (`FUN_180011090`):
/// `gimmick component + 0x68 -> ptr -> ptr -> chars` (4..63 printable chars).
pub const GIMMICK_NAME_OFF: usize = 0x68;

pub fn node_name(m: &MainModule, actor: usize) -> Option<String> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let (off, _) = component_names(m, actor)
        .into_iter()
        .find(|(_, n)| n.contains("ClientGimmickActorComponent"))?;
    let comp = safe::read_ptr(sub + off)?;
    let p1 = safe::read_ptr(comp + GIMMICK_NAME_OFF)?;
    // try both depths; the mod uses two dereferences
    if let Some(p2) = safe::read_ptr(p1) {
        if let Some(s) = safe::read_cstr(p2, 64).filter(|s| s.len() >= 4) {
            return Some(s);
        }
    }
    safe::read_cstr(p1, 64).filter(|s| s.len() >= 4)
}

/// Set once a dead [`SpeciesClass::Protected`] actor has been logged.
static PROTECTED_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Log, once per session, that a dead protected actor was seen and left
/// alone. `classify` runs on the plugin thread only, so logging here is
/// allowed.
fn note_dead_protected(actor: usize, ty: u8, row: Option<u16>) {
    if !PROTECTED_SEEN.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let row = row.map_or_else(|| "?".to_string(), |r| r.to_string());
        crate::log!(
            "[corpse] dead protected actor 0x{actor:X} (type {ty}, species row {row}): a playable \
             character or companion, never searched (logged once per session)"
        );
    }
}

/// `*(*(actor+0x68)+0x118)`: the owner record a body's or carcass's owner id
/// hangs off.
pub const OWNER_RECORD_OFF: usize = 0x118;
/// `owner record + 0x20`: the `u64` owner id, all ones when unowned.
pub const OWNER_ID_OFF: usize = 0x20;
/// Read a corpse's owner id the way the game's own loot gate does
/// ([`owner_verdict`]). Three `safe` reads, no RTTI: cheap enough for the
/// game-thread re-check in `events::send_pickup`.
pub fn corpse_owner(actor: usize) -> Owner {
    let Some(sub) = safe::read_ptr(actor + 0x68) else { return Owner::Unreadable };
    let rec: Option<u64> = safe::read(sub + OWNER_RECORD_OFF);
    let id = match rec {
        Some(r) if r != 0 => usize::try_from(r).ok().and_then(|r| safe::read::<u64>(r.checked_add(OWNER_ID_OFF)?)),
        _ => None,
    };
    owner_verdict(rec, id)
}

/// Does the actor's sub-object reference the player actor (first 0x200 bytes)?
/// The reference mod uses this to recognise the player's own equipment.
pub fn refers_to_player(actor: usize, player: usize) -> bool {
    // The reference mod scans the actor object itself (first 0x200 bytes) for
    // the player actor pointer or the player's sub-object pointer.
    let player_sub = safe::read_ptr(player + 0x68);
    (0..0x200).step_by(8).any(|off| {
        let v = safe::read_ptr(actor + off);
        v == Some(player) || (player_sub.is_some() && v == player_sub)
    })
}

/// Entity id this actor is attached to (`transform+0xC8`), if any. The
/// reference mod calls this the owner: equipment is attached to the player.
pub fn attached_to(actor: usize) -> Option<u32> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let tf = safe::read_ptr(sub + 0x1A0)?;
    let v: u32 = safe::read(tf + 0xC8)?;
    (v != 0 && v != 0xFFFF_FFFF).then_some(v)
}

pub fn classify(m: &MainModule, actor: usize, player: usize) -> Kind {
    if actor == player {
        return Kind::Player;
    }
    if let Some(peid) = actor_eid(player) {
        if attached_to(actor) == Some(peid) {
            return Kind::Equipment;
        }
    }
    let comps = component_names(m, actor);
    let has = |needle: &str| comps.iter().any(|(_, n)| n.contains(needle));
    if has("ClientAiActorComponent") || has("ClientCharacterControlActorComponent") {
        // The dead test comes **first**, and the order is the whole point.
        // `catch_class` reads the status kind byte (`STATUS_KIND_OFF`) and ignores the
        // dead flag beside it, so a corpse satisfies every test it makes and
        // classifies `Catchable` - and `Kind::Catchable` is in the gatherer's
        // candidate set, so until this arm existed F9 beside a dead animal
        // sent a *catch* event at it. Answering `Carcass` here both fixes
        // that and supplies the skinning target, which is why the two land
        // together. The reference mod ordered its own rule the same way:
        // its corpse test (`docs/reference-internals.md` line 326, "dead flag
        // and (category 0x0C or has AI)") ran after the living-creature
        // rejection, never before it.
        //
        // Every dead animal answers here, skinnable or not. Letting an emptied
        // carcass fall through to `catch_class` was a real defect: an emptied
        // corpse still reads type 3/6 with status kind 0, so `catch_class`
        // answered `Some` and the corpse came back as `Catchable` - which is a
        // candidate whatever `GatherCarcass` says. That resurrected the very
        // bug this arm exists to fix (a *catch* event sent at a dead animal,
        // for any corpse whose category is a known class - `B01003D9` was
        // `type=03 cat=23`), and it also defeated the retire path: `review`
        // saw `still_gather` stay true, so the carcass was never retired, came
        // back every `NodeCooldown`, and three rounds of that switched
        // auto-gather off with a "bag full?" line about a bag that was fine.
        // Two kinds, decided here, keep both out of reach.
        //
        // The flag is read through the component list `classify` has already
        // walked. Going through `status_bytes` would re-walk it, and this arm
        // sits in front of `catch_class`, which walks it twice more - the
        // per-creature RTTI passes are the expensive part of a tick that
        // classifies every actor in range.
        //
        // The category byte is asked too, and only to rule people out. Type 3
        // carries NPCs as well as animals (`creature::CATCHABLE_TYPES`: "the
        // type byte alone never decides anything"), and a dead NPC has a
        // dead-drop component like any corpse, so the type gate on its own
        // would have the looter stripping bodies - which is enemy loot, and
        // outside what the README promises. `creature::NPC_CLASSES` is a
        // blacklist rather than a whitelist because the species this actually
        // works on read 0xD9/0x75/0x44/0xD7, classes no recorded catch has
        // shown on a carcass (0x44 is a live type-6 fish class since
        // 26361232), so a whitelist would refuse all of them. Dead status is
        // tested before any class, so a catch class never decides a carcass.
        //
        // Since the species table holds the bodies too, the species decides
        // first ([`corpse_kind`]): a body species is a `Body`/`FriendlyBody`
        // whatever its class byte (bandits on class 0x5A used to pass the
        // blacklist and classify `Carcass`), an animal species is a carcass
        // whatever its class byte, and only an unknown species is left to the
        // blacklist.
        let off = status_off(&comps);
        let dead = off.and_then(|o| status_bytes_at(actor, o)).is_some_and(|st| st.flag == DEAD_FLAG);
        if dead {
            if let Some(ty) = creature::type_byte(actor) {
                let species = off.and_then(|o| species_at(actor, o)).and_then(crate::species::class);
                let category = off.and_then(|o| category_at(actor, o));
                if species == Some(SpeciesClass::Protected) {
                    note_dead_protected(actor, ty, off.and_then(|o| species_at(actor, o)));
                }
                if let Some(corpse) = corpse_kind(ty, species, category) {
                    return corpse.kind(carcass_has_drops(actor));
                }
            }
        }
        return if catch_class(m, actor).is_some() { Kind::Catchable } else { Kind::Character };
    }
    if !has("ClientGimmickActorComponent") {
        return Kind::Other;
    }
    let gi = gimmick_info(m, actor);
    let has_inter = gi.as_ref().is_some_and(|g| g.record_id.is_some());
    let has_inst = gi.as_ref().is_some_and(|g| g.instance.is_some_and(|i| i != 0xFFFF_FFFF));
    if refers_to_player(actor, player) {
        return Kind::Equipment;
    }
    let node = if !has_inter && has_inst { None } else { node_identity(m, actor) };
    super::classification::gimmick_kind(has_inter, has_inst, node.as_ref())
}

/// Compact view of the +0xE0 interaction object: words 0..5 as hex.
pub fn interaction_words(m: &MainModule, actor: usize) -> String {
    let Some(sub) = safe::read_ptr(actor + 0x68) else { return "-".into() };
    let Some((off, _)) = component_names(m, actor).into_iter().find(|(_, n)| n.contains("ClientGimmickActorComponent")) else { return "-".into() };
    let Some(comp) = safe::read_ptr(sub + off) else { return "-".into() };
    let Some(p) = safe::read_ptr(comp + 0xE0) else { return "-".into() };
    (0..6)
        .map(|i| safe::read::<u64>(p + i * 8).map(|v| format!("{v:X}")).unwrap_or_else(|| "?".into()))
        .collect::<Vec<_>>()
        .join(",")
}

/// The gimmick record index the game keeps on the component (`comp+0x48`,
/// u16; 0xFFFF = none). Found via the game's own accessor `FUN_140382240`,
/// which every ClientGimmickActorComponent method calls with `this+0x48`.
pub const GIMMICK_RECORD_INDEX_OFF: usize = 0x48;

pub fn gimmick_record_index(m: &MainModule, actor: usize) -> Option<u16> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let (off, _) = component_names(m, actor)
        .into_iter()
        .find(|(_, n)| n.contains("ClientGimmickActorComponent"))?;
    let comp = safe::read_ptr(sub + off)?;
    let idx: u16 = safe::read(comp + GIMMICK_RECORD_INDEX_OFF)?;
    (idx != 0xFFFF).then_some(idx)
}

pub fn node_identity(m: &MainModule, actor: usize) -> Option<NodeIdentity> {
    let index = gimmick_record_index(m, actor)?;
    // The manager entry's key and name first: since 26949954 records load
    // lazily and the entry holds both whether or not this one is loaded. The
    // parsed record's key is the fallback.
    let key = crate::looter::tables::gimmick_key(m, index).or_else(|| {
        crate::looter::tables::gimmick_record(m, index).and_then(crate::looter::tables::gimmick_record_key)
    });
    let name = crate::looter::tables::gimmick_name(m, index);
    let family = key
        .and_then(crate::collect::family_by_key)
        .or_else(|| name.as_deref().and_then(crate::collect::family_by_name));
    Some(NodeIdentity { index, key, name, family })
}

/// The player's inventory, the way the game's own condition evaluators reach
/// it (`FUN_142073710` then `FUN_1421B1940`, build 25116796):
/// `inv = *(actor->sub + 0xB8)`; `inv+0x18` is an array of tab pointers with
/// the count at `inv+0x20`; each tab has `i16 id @+0x10`, `i16 used @+0x12`,
/// `i16 max @+0x14`. The game computes free slots as `max - used` per tab.
pub const INVENTORY_OFF: usize = 0xB8;
pub const INVENTORY_TABS_OFF: usize = 0x18;
pub const INVENTORY_TAB_COUNT_OFF: usize = 0x20;
const MAX_INVENTORY_TABS: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryTab {
    pub ptr: usize,
    pub id: i16,
    pub used: i16,
    pub max: i16,
}

/// One occupied slot of a tab. Layout from the game's per-tab item counter
/// (`FUN_14234E1F0`): `tab+0x00` slot array, `tab+0x08` low i16 = slot
/// capacity, slots are 200 bytes: `i16 item record index @+0x08` (-1 = empty),
/// `i64 count @+0x10`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventorySlot {
    pub slot: u16,
    pub item_index: u16,
    pub count: i64,
}

pub const SLOT_STRIDE: usize = 200;
const MAX_SLOTS: i16 = 2000;

pub fn tab_slots(tab: &InventoryTab) -> Option<Vec<InventorySlot>> {
    let arr = safe::read_ptr(tab.ptr)?;
    let cap: i16 = safe::read(tab.ptr + 8)?;
    if cap <= 0 || cap > MAX_SLOTS {
        return None;
    }
    let mut out = Vec::new();
    for i in 0..cap as usize {
        let s = arr + i * SLOT_STRIDE;
        let idx: u16 = safe::read(s + 8)?;
        if idx == 0xFFFF {
            continue;
        }
        let count: i64 = safe::read(s + 0x10)?;
        if count <= 0 {
            continue;
        }
        out.push(InventorySlot { slot: i as u16, item_index: idx, count });
    }
    Some(out)
}

impl InventoryTab {
    pub fn valid(&self) -> bool {
        (1..=MAX_SLOTS).contains(&self.max) && (0..=self.max).contains(&self.used)
    }


    pub fn free(&self) -> i32 {
        self.max as i32 - self.used as i32
    }
}

/// A fresh snapshot is required on the game thread before enqueue. Compare
/// slot identities and amounts, without dereferencing old tab pointers.
#[derive(Debug, Clone)]
pub struct BagCheck {
    pub tab: InventoryTab,
    pub stacks: Vec<InventorySlot>,
}

impl BagCheck {
    pub fn current(&self, player: usize) -> bool {
        let Some(tabs) = inventory_tabs(player) else { return false };
        let Some(tab) = bag_tab(&tabs, Some(self.tab.id)) else { return false };
        if tab != self.tab || !tab.valid() { return false; }
        if tab.free() > 0 { return true; }
        if self.stacks.is_empty() { return false; }
        let Some(arr) = safe::read_ptr(tab.ptr) else { return false };
        let Some(cap) = safe::read::<i16>(tab.ptr + 8).filter(|n| (1..=MAX_SLOTS).contains(n)) else {
            return false;
        };
        self.stacks.iter().all(|s| {
            let at = arr + usize::from(s.slot) * SLOT_STRIDE;
            s.slot < cap as u16 && safe::read::<u16>(at + 8) == Some(s.item_index)
                && safe::read::<i64>(at + 0x10) == Some(s.count)
        })
    }
}

pub fn inventory_tabs(actor: usize) -> Option<Vec<InventoryTab>> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let inv = safe::read_ptr(sub + INVENTORY_OFF)?;
    let count: u32 = safe::read(inv + INVENTORY_TAB_COUNT_OFF)?;
    if count == 0 || count > MAX_INVENTORY_TABS {
        return None;
    }
    let arr = safe::read_ptr(inv + INVENTORY_TABS_OFF)?;
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let tab = safe::read_ptr(arr + i * 8)?;
        let id: i16 = safe::read(tab + 0x10)?;
        let used: i16 = safe::read(tab + 0x12)?;
        let max: i16 = safe::read(tab + 0x14)?;
        out.push(InventoryTab { ptr: tab, id, used, max });
    }
    Some(out)
}

/// The tab we treat as "the bag": an explicit id, or the one with the
/// largest capacity.
pub fn bag_tab(tabs: &[InventoryTab], wanted: Option<i16>) -> Option<InventoryTab> {
    match wanted {
        Some(id) => tabs.iter().copied().find(|t| t.id == id),
        None => tabs.iter().copied().filter(|t| t.max > 0).max_by_key(|t| t.max),
    }
}

/// Bytes the reference mod reads off `ClientStatusActorComponent` to reject
/// things that are not loot:
/// `+0x2E8` (`+0x2C8` before 26361232): 1 = quest item, 0x0F = shop goods,
/// 0x11 = decoration;
/// `+0x293`: **the alive/dead flag, 0 alive and 1 dead** - see
/// [`is_skinnable_carcass`] for the live readings that settled it. The
/// reference mod read this byte as "6 = catchable creature", which it is not.
///
/// The flag was `+0x273` on 25246367 (measured live; which later build moved
/// it is not known) and is `+0x293` on 26361232: the game's own catch/carcass
/// branch, the function holding the catch-count site (`0x2DD61E0`), now reads
/// `cmp byte [*(*(actor+0x68)+0x20)+0x293], 0` at `+0x2DD65F0` and jumps to the
/// catch site when it is 0, where 25116796's copy (`FUN_142a73c20`) tested
/// `+0x273` in the same branch beside the same owner read (`sub+0x118`, then
/// `+0x20`). Exe-wide, `cmp byte [reg+0x293], 0` occurs 226 times on 26361232
/// and `+0x273` twice. Reading the old offset made every corpse read alive
/// (2026-11-02 launch: a killed watercock surveyed `status=E0/00` and was
/// offered as a class-0x44 fish), so no carcass was ever classified.
///
/// The kind byte moved by the same 0x20, and so did everything else past
/// `+0x5A` (species `+0x30` and category `+0x5A` did not). The component's
/// initialiser proves it: 25116796's `FUN_1416f97a0` stores `0xA13` at `+0x270`
/// (the dword whose high byte is the flag), a global at `+0x2C0`, `0` at
/// `+0x2C8` and `0x28` at `+0x2D0`; on 26361232 the one instruction exe-wide
/// that stores `0xA13` as a dword (`+0x18C433E`) does it at `+0x290`, followed
/// by the global at `+0x2E0`, `0` at `+0x2E8` and `0x2A` at `+0x2F0`. The old
/// offset read unrelated bytes (`E0` on a dead watercock, `D3` on live
/// beetles) where every creature used to read 0.
pub const STATUS_KIND_OFF: usize = 0x2E8;
pub const STATUS_FLAG_OFF: usize = 0x293;
/// The value [`STATUS_FLAG_OFF`] carries on a dead actor. 0 is alive.
pub const DEAD_FLAG: u8 = 1;

pub fn status_bytes(m: &MainModule, actor: usize) -> Option<StatusBytes> {
    status_bytes_at(actor, status_off(&component_names(m, actor))?)
}

/// The `ClientStatusActorComponent`'s slot offset inside the sub-object, out
/// of a component list already walked. Split out so a caller holding one does
/// not pay for a second RTTI pass over the same actor.
pub fn status_off(comps: &[(usize, String)]) -> Option<usize> {
    comps.iter().find(|(_, n)| n.contains("ClientStatusActorComponent")).map(|(off, _)| *off)
}

/// [`interaction_category`] once the component's slot is known, for a caller
/// that already holds the component list and should not pay for a second RTTI
/// pass to read one more byte out of the same object.
pub fn category_at(actor: usize, off: usize) -> Option<u8> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let comp = safe::read_ptr(sub + off)?;
    safe::read(comp + STATUS_CATEGORY_OFF)
}

/// `ClientStatusActorComponent+0x30`, u16: the actor's `characterinfo` row
/// index, i.e. **which species it is**. The dead-drop gate `FUN_142ab8140`
/// reads it as `*(u16*)(*(*(carcass+0x68)+0x20)+0x30)` and hands it to the
/// `characterinfo` accessor (`docs/findings/2026-09-15-skinning.md` section 4,
/// build 25246367, static). The survey prints it as `chr=` because the class
/// byte is not a species: two fish giving different items both read class 0x23
/// (`docs/reference-internals.md` section 15.5), so only this row can tell
/// whether two actors sharing a class are the same creature. Nothing decides
/// on the row number itself; [`catch_class`] asks `crate::species` how the
/// row's `characterinfo` record (by name) is caught, which is how the Rice
/// Fish and the raccoon (both class 0x80, the insects' class) are told from
/// the insects.
pub const STATUS_SPECIES_OFF: usize = 0x30;

/// [`STATUS_SPECIES_OFF`] once the component's slot is known.
pub fn species_at(actor: usize, off: usize) -> Option<u16> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let comp = safe::read_ptr(sub + off)?;
    safe::read(comp + STATUS_SPECIES_OFF)
}

/// How the actor's species is caught, from its species row through
/// `crate::species` (one RTTI walk). `None` for an unreadable actor, a row
/// the species table does not name, or before the table has been read.
pub fn species_class(m: &MainModule, actor: usize) -> Option<SpeciesClass> {
    let names = component_names(m, actor);
    let off = status_off(&names)?;
    species_at(actor, off).and_then(crate::species::class)
}

/// [`status_bytes`] once the component's slot is known.
pub fn status_bytes_at(actor: usize, off: usize) -> Option<StatusBytes> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let comp = safe::read_ptr(sub + off)?;
    Some(StatusBytes { kind: safe::read(comp + STATUS_KIND_OFF)?, flag: safe::read(comp + STATUS_FLAG_OFF)? })
}

/// Classify a catchable creature by its [`interaction_category`] byte.
///
/// `None` means the actor is not a catch candidate at all: its type byte is
/// not one of `creature::CATCHABLE_TYPES`, the category byte is not
/// readable, or its species record says it is not caught by hand
/// (`SpeciesClass::NotHandCatchable`: ducks, raccoons). That is what
/// [`Kind::Catchable`] means, so the survey still lists every actor this
/// returns `Some` for, whichever class comes back.
///
/// The class is what decides whether the plugin takes it, and it comes from
/// `desert_core::creature::catch_class` so that the yield half's catch-count
/// hook cannot disagree about what a fish is. The same surveys that produced
/// those lists also showed, all reading `type=06 status=00/00` and so all
/// `Kind::Catchable`:
///
/// - `cat=20` actors 9-25 m *above* the player (y 543-559 against the
///   player's 535): birds in flight, never caught by hand.
/// - `cat=2C`, `cat=44`, `cat=65` at ground and water level: unknown species,
///   never caught by hand.
///
/// The type byte alone is therefore not enough, and the category byte alone
/// is not either (type-05 characters at 37 m read `cat=80`, `8C` and `90`):
/// both gates are needed. Nor does the type byte say what a creature *is*:
/// type 3 carries the NPCs that read `cat=33`, `66`, `71` and `21` **and**
/// the Firefly Colony, which reads the insect class `cat=80` and is caught by
/// hand with the same event as every other insect, which is why `creature`
/// holds a list of types rather than a single value. See
/// `docs/reference-internals.md` section 15.5.
pub fn catch_class(m: &MainModule, actor: usize) -> Option<Catchable> {
    catch_details(m, actor).map(|(class, _)| class)
}

/// Keep the row used for classification so a selected catch can be matched
/// to a grant without another component walk or reading a despawned actor.
pub(super) fn catch_details(m: &MainModule, actor: usize) -> Option<(Catchable, Option<u16>)> {
    let ty = creature::type_byte(actor)?;
    if !creature::CATCHABLE_TYPES.contains(&ty) {
        return None;
    }
    // No status-kind test. `status kind == 0` was part of the first-cut
    // catch rule (section 15.3), which the class gate below superseded
    // (section 15.5), and it cost real catches on 26361232: on 2026-11-02 23
    // live type-06 `cat=80` bugs in reach read `0x3C` or `0xD3` there, in two
    // groups, and were passed over while the player caught them by hand with
    // E and the catch hook multiplied every one (`[gather] known-class
    // creature passed over: ... status kind=3C`). The byte marks quest items,
    // shop goods and decoration (`is_owned_or_special`); on a creature it
    // says nothing a catch depends on. A dead creature is still kept out, by
    // `classify`'s dead-flag arm, which runs before this.
    // One RTTI walk for both reads: the class byte, and the species row,
    // whose class decides whenever the species table knows it.
    let names = component_names(m, actor);
    let off = status_off(&names)?;
    let cat = category_at(actor, off)?;
    let row = species_at(actor, off).filter(|&r| r != u16::MAX);
    let class = Catchable::of(ty, cat, row.and_then(crate::species::class))?;
    Some((class, row))
}

/// Is this actor a carcass the player could skin - a dead animal?
///
/// Two bytes, both of which the mod already reads: the actor type byte is one
/// of `creature::CATCHABLE_TYPES` (3 or 6), and the
/// `ClientStatusActorComponent` flag byte at [`STATUS_FLAG_OFF`] (`+0x293` on 26361232, `+0x273` before)
/// is 1. **That flag is the alive/dead bit: 0 alive, 1 dead.**
///
/// Established live on build 25246367 (`docs/findings/2026-09-15-skinning.md`
/// section 7), from three F11 surveys at 224 s / 266 s / 288 s with eight
/// carcasses skinned by hand between 234 s and 283 s. Actor `B01003D9` is the
/// one surveyed on both sides of its own death: it reads `status=00/00` at
/// 224 s and again at 266 s while alive, and `00/01` at 288 s, after being
/// killed and skinned at 283 s. Across every actor surveyed that session all
/// eight skinned carcasses read `flag=01`, and of the 138 actors reading
/// `flag=00` exactly one was ever a carcass - that same one, before it died.
/// `flag=01` appeared only on actors this module classifies `Catchable`,
/// never on `Inert`, `Equipment` or `Character`. The carcass type bytes were
/// `06` (seven of them) and `03` (one), both already in `CATCHABLE_TYPES`.
///
/// The game corroborates it statically: its own carcass gate
/// (`FUN_142a75360` on 25246367) branches on that byte before it ever looks at the
/// owner id.
///
/// The type gate is what keeps this to **animals**. Types 4 and 5 - human and
/// NPC corpses - are deliberately outside it: enemy loot is not in this mod's
/// stated scope, and a dead-drop event is as happy to strip a body as a deer.
///
/// An unreadable actor answers `false`, the same way `is_catchable_type` and
/// `catch_class` do: when the mod cannot tell, it leaves the thing alone.
/// Nothing new is read here either - the flag sits inside the range
/// `events::creature_preflight` already proves readable before a send - so
/// this retires the health words at `+0x2CC`/`+0x2D0`/`+0x2D4` and the
/// handler's own `*(*(actor+0x68)+0xC8)` corpse test as things anyone has to
/// decode.
///
/// It also retires a stale note. `docs/reference-internals.md` line 320
/// records the reference mod's catch rule as `status+0x273 == 6` and calls it
/// stale because "+0x273 reads 0 on a confirmed insect". It read 0 because
/// the insect was **alive**: the byte is not a class marker at all.
pub fn is_skinnable_carcass(m: &MainModule, actor: usize) -> bool {
    is_dead_animal(m, actor) && carcass_has_drops(actor)
}

/// A dead animal: the type gate and the dead flag, and nothing about whether
/// anything is left on it. `classify` needs the two halves separately, because
/// an emptied carcass must still be answered as a corpse rather than fall
/// through to `catch_class` - see the comment at that call site for what went
/// wrong when one did. `classify` itself does not call this: it holds the
/// component list already and reads the flag through [`status_bytes_at`] to
/// avoid a second RTTI pass.
pub fn is_dead_animal(m: &MainModule, actor: usize) -> bool {
    let comps = component_names(m, actor);
    let Some(off) = status_off(&comps) else { return false };
    let Some(ty) = creature::type_byte(actor) else { return false };
    status_bytes_at(actor, off).is_some_and(|st| st.flag == DEAD_FLAG)
        && corpse_kind(
            ty,
            species_at(actor, off).and_then(crate::species::class),
            category_at(actor, off),
        ) == Some(Corpse::Animal)
}

/// The dead-drop component, `*(*(actor+0x68)+0xC8)`. Non-null is the game's
/// own test for "this corpse can be looted": the dead-drop handler
/// (`FUN_142b62d90`) reads exactly this and does nothing at all when it is
/// null.
pub const DEAD_DROP_COMP_OFF: usize = 0xC8;
/// `comp+0x6C`: a byte latched to 1 the first time the drops are rolled
/// (`FUN_142ab7dd0`, `if (*(char *)(comp + 0x6c) == '\0') { ... = 1; }`).
pub const DROPS_ROLLED_OFF: usize = 0x6C;
/// `comp+0x50`: the live count of the **item** rows at `comp+0x48`, 0x18 bytes
/// each, `{u32 flags, u16 item index @+8, i64 count @+0x10}`. These are the
/// leather/meat/bone rows: `FUN_141e93920` appends them while walking
/// `characterinfo rec+0x2B8`, `FUN_142ab7dd0` stores the list here through
/// `FUN_14043b830`, and the grant (`FUN_142ab6f20`) builds its item stacks
/// from them - `FUN_1423507b0(obj, row+8, row+0x10)` - then subtracts through
/// `FUN_1420903e0`, which deletes a row once its count drops below 1 and
/// decrements this word.
///
/// This is the list that matters, and reading [`DROP_ROWS_OFF`] *instead* of
/// it was a defect: a rolled-but-ungranted carcass reads `item_rows > 0` with
/// `set_rows == 0`, so testing only the other list called it empty.
pub const ITEM_ROWS_OFF: usize = 0x50;
/// `comp+0x60`: the live count of the 0x40-byte **drop-set** rows at
/// `comp+0x58`, which `FUN_141e93700` rolls out of `characterinfo rec+0x280`
/// and stamps with each entry's loot-method mask. `FUN_142ab6f20` erases only
/// the rows whose mask matches the method in play (`FUN_1420905e0`), so rows
/// for other methods can linger here on an otherwise-empty carcass - a known
/// caveat of using this count, and the reason the item list above is checked
/// too rather than instead.
///
/// It is also where a failed inventory add puts refused stacks **back**
/// (`FUN_142090560`), which is what makes a carcass skinned into a full bag
/// stay a target.
pub const DROP_ROWS_OFF: usize = 0x60;
/// `comp+0x58`: the base of those 0x40-byte drop-set rows.
pub const DROP_ROWS_PTR_OFF: usize = 0x58;
/// Stride of a drop-set row.
pub const DROP_ROW_STRIDE: usize = 0x40;
/// The loot-method mask skinning is granted under.
///
/// `FUN_142ab5270` builds the mask it hands the grant as
/// `1 << (*param_5 & 0x1f)`, `param_5` being the loot method, and the dead-drop
/// chain passes method 0 - so the mask is exactly 1. `FUN_142ab6f20` then walks
/// the drop-set rows and, for each, `if ((*row & *mask) == 0)` **skips it and
/// leaves it in place**; only a matching row is granted and erased. A row whose
/// mask lacks this bit is therefore loot for some other method and can never be
/// taken by skinning, however many times the event is fired.
///
/// A refused stack that the game puts back carries mask word 1
/// (`FUN_141e93920` writes it for item-derived stacks), so it matches and is
/// correctly still counted as loot waiting.
pub const SKIN_METHOD_MASK: u32 = 1;
/// How many drop-set rows are worth walking. The count comes out of game
/// memory, so it is bounded rather than trusted; no carcass seen in game has
/// carried more than four.
const DROP_ROWS_MAX: u32 = 64;

/// Whether a carcass still has anything to give.
///
/// This is what keeps a skinned carcass from being skinned again forever. A
/// carcass **stays in the world after it is looted**, with its type byte and
/// its dead flag unchanged - `B01003D9` was skinned at 283 s and still
/// surveyed `status=00/01` at 288 s - so the dead flag alone cannot tell an
/// untouched corpse from an emptied one. Without this test the gatherer's
/// `review` would hand the same carcass back every `NodeCooldown`, the game
/// would grant nothing each time (the handler is idempotent), and the
/// temporary pause after three attempts would only delay the next retry.
///
/// Emptied means **rolled and now empty on both lists**: the latch at
/// [`DROPS_ROLLED_OFF`] is set and *neither* [`ITEM_ROWS_OFF`] nor
/// [`DROP_ROWS_OFF`] still counts a row. All three words matter. An untouched
/// carcass has not rolled yet, so both counts are legitimately zero and only
/// the latch separates it from an empty one. The item rows are what the grant
/// turns into inventory stacks, so they are the ones that say there is loot
/// left. And when the inventory add fails part-way the game puts the refused
/// stacks **back** - onto the drop-set list, not the item list - so a carcass
/// skinned into a full bag keeps a non-zero count there and stays a target,
/// which is exactly right.
///
/// One known hole, unobserved across the 14 carcasses skinned in game on
/// 2026-09-15 (classes 0xD9, 0x75, 0x44, 0xD7, every one of which went to
/// `1/0/0`): the grant erases only the drop-set rows whose mask matches the
/// method in play, so a species carrying rows for some other method would keep
/// a non-zero [`DROP_ROWS_OFF`] forever and stay a `Carcass` after being
/// emptied. Closing it means testing each row's mask rather than the count,
/// which needs the mask bit confirmed against the exe first.
pub fn carcass_has_drops(actor: usize) -> bool {
    match dead_drop_state(actor) {
        // Not rolled yet: the counts are legitimately zero and the latch is
        // the only thing that separates an untouched carcass from an empty one.
        Some(dd) if dd.rolled == 0 => true,
        // Rolled: item rows are always ours, but a drop-set row only counts if
        // its mask says skinning can take it. Counting every drop-set row was a
        // real bug, seen in game: class 0x82 sits at `1/0/4` and 0xD7 at
        // `1/0/3` after being fully skinned, so both stayed `Carcass`, came back
        // every `NodeCooldown`, and three in a row switched auto-gather off with
        // a "bag full?" line about a bag that was fine.
        Some(dd) => dd.item_rows > 0 || dd.grantable_set_rows > 0,
        // No component, or it would not read: the game itself would do nothing
        // with this corpse, so neither do we.
        None => false,
    }
}

/// The dead-drop component's three interesting words.
#[derive(Debug, Clone, Copy)]
pub struct DeadDrop {
    /// `comp+0x6C`, latched to 1 the first time the drops are rolled.
    pub rolled: u8,
    /// `comp+0x50`, the live count of 0x18-byte **item** rows at `comp+0x48`.
    pub item_rows: u32,
    /// `comp+0x60`, the live count of 0x40-byte **drop-set** rows at `comp+0x58`.
    pub set_rows: u32,
    /// How many of those rows skinning could actually take: their mask word
    /// intersects [`SKIN_METHOD_MASK`]. This is the number that decides whether
    /// a carcass still has loot, not `set_rows` - see [`carcass_has_drops`].
    pub grantable_set_rows: u32,
}

/// `*(*(actor+0x68)+0xC8)`, the dead-drop component, or `None` if either read
/// falls on an unmapped page. One definition, because three things now walk to
/// it and a chain copied a third time is a chain that can be copied wrong.
pub fn dead_drop_comp(actor: usize) -> Option<usize> {
    let sub = safe::read_ptr(actor + 0x68)?;
    safe::read_ptr(sub + DEAD_DROP_COMP_OFF)
}

/// Read the dead-drop component's state, or `None` when there is no readable
/// component. Printed by the survey for every dead animal, which is what makes
/// the two counts diagnosable from a log instead of guessable.
pub fn dead_drop_state(actor: usize) -> Option<DeadDrop> {
    let comp = dead_drop_comp(actor)?;
    let set_rows: u32 = safe::read(comp + DROP_ROWS_OFF)?;
    let mut grantable_set_rows = 0;
    if let Some(rows) = safe::read_ptr(comp + DROP_ROWS_PTR_OFF) {
        for i in 0..set_rows.min(DROP_ROWS_MAX) {
            let mask: u32 = safe::read(rows + i as usize * DROP_ROW_STRIDE).unwrap_or(0);
            if mask & SKIN_METHOD_MASK != 0 {
                grantable_set_rows += 1;
            }
        }
    }
    Some(DeadDrop {
        rolled: safe::read(comp + DROPS_ROLLED_OFF)?,
        item_rows: safe::read(comp + ITEM_ROWS_OFF)?,
        set_rows,
        grantable_set_rows,
    })
}

// ---------------------------------------------------------------------------
// `Hunting`: multiplying what a carcass is about to give
// ---------------------------------------------------------------------------

/// `comp+0x48`: the base of the 0x18-byte **item** rows whose live count is
/// [`ITEM_ROWS_OFF`].
pub const ITEM_ROWS_PTR_OFF: usize = 0x48;
/// Stride of an item row.
pub const ITEM_ROW_STRIDE: usize = 0x18;
/// The loot-method mask at the head of a row, on **both** lists.
///
/// The drop-set rows have always been known to carry one - [`SKIN_METHOD_MASK`]
/// documents the grant's `if ((*row & *mask) == 0)` skip. The item rows carry
/// one too, at the same offset, and `FUN_142ab6f20` gates them on it
/// identically (`if (((uint)*puVar14 & *param_2) != 0)`). `FUN_141e93920`
/// writes a literal `1` there for every row it appends, so route A's output is
/// method-0-only by construction and this test never refuses one in practice -
/// it is here because reading the mask is what makes that a property of the
/// code rather than of the data.
pub const ROW_MASK_OFF: usize = 0x00;
/// `item row + 0x10`: the `i64` count the grant hands the item-stack builder,
/// `FUN_1423507b0(newObj, (u16 *)(row + 0x08), *(i64 *)(row + 0x10))`.
pub const ITEM_ROW_COUNT_OFF: usize = 0x10;
/// `drop-set row + 0x38`: the prebuilt item object for a kind-0 payload.
///
/// A drop-set row is `{u32 mask @+0x00, 0x38-byte payload @+0x08}`, and the
/// payload's kind byte is its first. For kind 0 - an item stack, the only kind
/// a carcass has been seen to carry - `FUN_141a375e0` stores the object it
/// built at payload `+0x30`, so the object pointer sits at row `+0x38`.
pub const SET_ROW_ITEM_OBJ_OFF: usize = 0x38;
/// The payload kind byte, at the head of the payload (`row + 0x08`). Only kind
/// 0 has an item object to scale; every other kind of the game's 18 is
/// something else entirely and is left alone.
pub const SET_ROW_KIND_OFF: usize = 0x08;
/// The one payload kind that is a quantity of an item.
pub const SET_ROW_KIND_ITEM: u8 = 0;
/// `item object + 0x10`: where `FUN_1423507b0` stores its count argument
/// (`param_1[2] = param_3`).
pub const ITEM_OBJ_COUNT_OFF: usize = 0x10;
/// How many item rows are worth walking, bounded for the same reason
/// [`DROP_ROWS_MAX`] is: the count comes out of game memory.
const ITEM_ROWS_MAX: u32 = 64;
/// Ceiling on a scaled count, and the band a vanilla one has to be inside
/// before it is touched at all.
///
/// Carcass amounts are single digits in vanilla, so at the `Hunting` ceiling of
/// 100 this is never reached by an honest value - which is the point. A count
/// outside `1..=MAX_DROP_COUNT` is not a count we recognise, and the row is
/// left exactly as it was rather than multiplied on a guess.
pub const MAX_DROP_COUNT: i64 = 100_000;

/// What one pass of [`multiply_carcass_drops`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scaled {
    /// Item rows (route A, `characterinfo rec+0x2B8`) whose count was raised.
    pub item_rows: u32,
    /// Drop-set rows (route B, `rec+0x280` -> `dropsetinfo`) whose item
    /// object's count was raised.
    pub set_rows: u32,
    /// Rows left alone because their mask says skinning cannot take them.
    pub not_ours: u32,
    /// Rows left alone because something would not read, or because the value
    /// there was not a plausible drop count. Every one of these is a place the
    /// layout stopped matching, so they are counted and logged rather than
    /// swallowed.
    pub refused: u32,
}

impl Scaled {
    /// Rows actually changed.
    pub fn changed(&self) -> u32 {
        self.item_rows + self.set_rows
    }
}

/// What happened to one row.
enum Row {
    Scaled,
    NotOurs,
    Refused,
}

/// Multiply the `i64` at `count_at` by `mult`, if the row at `mask_at` is one
/// skinning can take and the value looks like a drop count.
fn scale_row(mask_at: usize, count_at: usize, mult: u32) -> Row {
    let Some(mask) = safe::read::<u32>(mask_at) else { return Row::Refused };
    if mask & SKIN_METHOD_MASK == 0 {
        return Row::NotOurs;
    }
    let Some(old) = safe::read::<i64>(count_at) else { return Row::Refused };
    if !(1..=MAX_DROP_COUNT).contains(&old) {
        return Row::Refused;
    }
    // Saturating and then capped: `i64` cannot overflow at a multiplier of 100
    // against a value this band has already bounded, and the cap is what makes
    // that true of the code and not only of today's data. A negative would be
    // the worst outcome of the three - `FUN_141e93920` *adds* a row's count
    // into an existing one, so a wrapped value would shrink a stack.
    let new = old.saturating_mul(i64::from(mult)).clamp(1, MAX_DROP_COUNT);
    // SAFETY: this is the checked count field of the matching inventory stack.
    if !unsafe { safe::write(count_at, new) } {
        return Row::Refused;
    }
    Row::Scaled
}

/// Multiply everything a dead-drop component is about to give by `mult`, in
/// place.
///
/// # Why this is a memory write and not a table edit
///
/// Carcass loot does not come from one table. It comes from two arrays on the
/// creature's `characterinfo` record, **both** rolled in one call by
/// `FUN_141e93920`, and a species can have either one empty:
///
/// * `rec+0x2B8` - per-species item rows, private to that record. These
///   produce the component's [`ITEM_ROWS_PTR_OFF`] list.
/// * `rec+0x280` - keys into **`dropsetinfo`**, the game's general-purpose
///   reward table. These produce the [`DROP_ROWS_PTR_OFF`] list.
///
/// The second is why the multiplier is not a table edit. `dropsetinfo` is
/// reached from 35 call sites across the exe and a row is a shared reward
/// definition with nothing marking one as a carcass's, so raising a row's
/// amounts would raise it for every chest and mission that names it. Worse,
/// `desert_dispatch::apply` already writes those exact fields for its own
/// `Rewards` lever and remembers the value it first saw as vanilla; a second
/// subsystem writing them first would make dispatch remember an already
/// multiplied number and never be able to revert it.
///
/// So the scaling happens **downstream of both**, at the one place where the
/// two routes have already been separated by loot method and are already
/// private to one corpse: the dead-drop component, between the roll and the
/// grant. Nothing static is edited, so there is nothing to remember and
/// nothing to put back - uninstalling the plugin is the revert.
///
/// # Why it is called from the grant and not before the event
///
/// Because for most species there is nothing to multiply before the event. The
/// roll is **lazy**: `FUN_142ab8140` rolls the two arrays only when it finds
/// `comp+0x6C` still zero, and then grants in the same synchronous call, so a
/// write from another thread beforehand has no rows to find. In the live
/// 2026-09-15 log every `cat=D9` and `cat=85` corpse read `dd=0/0/0(0)` while
/// dead and unlooted and skinned normally afterwards. Only some species are
/// pre-rolled when they die (`cat=82` reads `1/0/4(4)`), which is exactly the
/// shape a "works on the species I tested" bug has.
///
/// By the time [`crate::looter::hunting`]'s hook has the component, every roll path has
/// run and the rows are there.
///
/// # What it may and may not do
///
/// Runs on the game thread, inside the game's own grant. It reads and writes
/// through [`desert_core::safe`] only, calls no game function and allocates
/// nothing. **Every failure leaves vanilla behind**: an unreadable pointer, a
/// count outside the plausible band, a row whose mask is not skinning's.
///
/// The caller is responsible for calling this **at most once per component**:
/// the counts written here are read back by the grant that is about to run, and
/// an inventory add that fails on a full bag puts the refused rows *back* on
/// the component at their multiplied counts. A second pass over those would
/// multiply twice. [`crate::looter::hunting`] is where that guard lives.
pub fn multiply_carcass_drops(comp: usize, mult: u32) -> Result<Scaled, String> {
    let mut out = Scaled::default();
    if mult <= 1 {
        return Ok(out);
    }

    // Route A: the per-species item rows.
    let item_rows: u32 = safe::read(comp + ITEM_ROWS_OFF).ok_or("comp+0x50 unreadable")?;
    if let Some(base) = safe::read_ptr(comp + ITEM_ROWS_PTR_OFF) {
        for i in 0..item_rows.min(ITEM_ROWS_MAX) {
            let row = base + i as usize * ITEM_ROW_STRIDE;
            match scale_row(row + ROW_MASK_OFF, row + ITEM_ROW_COUNT_OFF, mult) {
                Row::Scaled => out.item_rows += 1,
                Row::NotOurs => out.not_ours += 1,
                Row::Refused => out.refused += 1,
            }
        }
    }

    // Route B: the rows rolled out of `dropsetinfo`. The count is not in the
    // row - the row carries a prebuilt item object and the count is inside it.
    let set_rows: u32 = safe::read(comp + DROP_ROWS_OFF).ok_or("comp+0x60 unreadable")?;
    if let Some(base) = safe::read_ptr(comp + DROP_ROWS_PTR_OFF) {
        for i in 0..set_rows.min(DROP_ROWS_MAX) {
            let row = base + i as usize * DROP_ROW_STRIDE;
            // The mask first, so a row some other loot method owns is never
            // walked into at all.
            match safe::read::<u32>(row + ROW_MASK_OFF) {
                Some(m) if m & SKIN_METHOD_MASK != 0 => {}
                Some(_) => {
                    out.not_ours += 1;
                    continue;
                }
                None => {
                    out.refused += 1;
                    continue;
                }
            }
            // Only a kind-0 payload has an item object behind it. Anything
            // else is not a quantity of an item and is not ours to scale.
            match safe::read::<u8>(row + SET_ROW_KIND_OFF) {
                Some(SET_ROW_KIND_ITEM) => {}
                Some(_) => {
                    out.not_ours += 1;
                    continue;
                }
                None => {
                    out.refused += 1;
                    continue;
                }
            }
            let Some(obj) = safe::read_ptr(row + SET_ROW_ITEM_OBJ_OFF) else {
                out.refused += 1;
                continue;
            };
            match scale_row(row + ROW_MASK_OFF, obj + ITEM_OBJ_COUNT_OFF, mult) {
                Row::Scaled => out.set_rows += 1,
                Row::NotOurs => out.not_ours += 1,
                Row::Refused => out.refused += 1,
            }
        }
    }
    Ok(out)
}

/// The interaction category byte the game's own interaction handler switches
/// on (`FUN_1429DB730`, build 25116796: `*(status + 0x5A)`), read off
/// `ClientStatusActorComponent`. Diagnostic only for now; it is printed in
/// the survey so the catch rule above can be sharpened from real logs.
pub const STATUS_CATEGORY_OFF: usize = 0x5A;

pub fn interaction_category(m: &MainModule, actor: usize) -> Option<u8> {
    let sub = safe::read_ptr(actor + 0x68)?;
    let (off, _) = component_names(m, actor)
        .into_iter()
        .find(|(_, n)| n.contains("ClientStatusActorComponent"))?;
    let comp = safe::read_ptr(sub + off)?;
    safe::read(comp + STATUS_CATEGORY_OFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_pickup_requires_the_same_bag_and_stack() {
        let mut slots = [0u64; 25];
        slots[1] = 1309;
        slots[2] = 15;
        let mut tab = [0usize; 3];
        tab[0] = slots.as_ptr() as usize;
        tab[1] = 1;
        tab[2] = 1 | (1 << 16) | (1 << 32);
        let mut tab_ptr = tab.as_ptr() as usize;
        let mut inventory = [0usize; 5];
        inventory[3] = (&raw mut tab_ptr) as usize;
        inventory[4] = 1;
        let mut sub = [0usize; 24];
        sub[INVENTORY_OFF / 8] = inventory.as_ptr() as usize;
        let mut actor = [0usize; 14];
        actor[0x68 / 8] = sub.as_ptr() as usize;
        let player = actor.as_ptr() as usize;
        let check = BagCheck {
            tab: InventoryTab { ptr: tab_ptr, id: 1, used: 1, max: 1 },
            stacks: vec![InventorySlot { slot: 0, item_index: 1309, count: 15 }],
        };
        assert!(check.current(player));
        slots[2] += 1;
        assert!(!check.current(player));
        slots[2] = 15;
        tab[2] += 1 << 16;
        assert!(!check.current(player));
        for (used, max) in [(146, 145), (-1, 145), (0, 0), (1, 2001)] {
            assert!(!InventoryTab { used, max, ..check.tab }.valid());
        }
        std::hint::black_box((&slots, &tab, &tab_ptr, &inventory, &sub, &actor));
    }

    /// [`corpse_owner`] against a real (own-process) actor -> sub -> record
    /// chain, since `safe::read` reads this process.
    #[test]
    fn corpse_owner_walks_the_chain() {
        let make = |id: u64| -> ([u8; 0x40], [u8; 0x200], [u8; 0x80]) {
            let mut rec = [0u8; 0x40];
            rec[OWNER_ID_OFF..OWNER_ID_OFF + 8].copy_from_slice(&id.to_le_bytes());
            (rec, [0u8; 0x200], [0u8; 0x80])
        };
        for (id, want) in [(NO_OWNER, Owner::Unowned), (7u64, Owner::Id(7))] {
            let (rec, mut sub, mut actor) = make(id);
            sub[OWNER_RECORD_OFF..OWNER_RECORD_OFF + 8].copy_from_slice(&(rec.as_ptr() as usize).to_le_bytes());
            actor[0x68..0x70].copy_from_slice(&(sub.as_ptr() as usize).to_le_bytes());
            assert_eq!(corpse_owner(actor.as_ptr() as usize), want);
        }
        // A null owner record is unowned, as in the game.
        let sub = [0u8; 0x200];
        let mut actor = [0u8; 0x80];
        actor[0x68..0x70].copy_from_slice(&(sub.as_ptr() as usize).to_le_bytes());
        assert_eq!(corpse_owner(actor.as_ptr() as usize), Owner::Unowned);
        // No sub-object at all: unreadable.
        let actor = [0u8; 0x80];
        assert_eq!(corpse_owner(actor.as_ptr() as usize), Owner::Unreadable);
    }

    /// [`eid_map`] used to also reject any map whose `capacity` exceeded
    /// 0x10000, and `capacity` is the key hash's bucket count, which grows with
    /// session uptime: on build 25246367, ~90 minutes into a session, it read
    /// **78942** with `count` at 2394, so every call returned `None` and the
    /// whole looter went quiet - `game::scene` is gated on this one function,
    /// and the AutoGather tick swallows its error. 78942 is that live reading.
    ///
    /// This whole module is `#[cfg(windows)]`, so the test runs under
    /// `just test-win` and is not compiled natively at all. That is what makes
    /// it work: `safe::read` reads *our own* process through
    /// `ReadProcessMemory`, so a map built in local buffers and handed over by
    /// address is a genuine map as far as `eid_map` can tell.
    #[test]
    fn a_grown_bucket_count_does_not_reject_the_eid_map() {
        /// The bucket count observed live when the old check rejected the map.
        const CAPACITY: u32 = 78942;
        const EID: u32 = 0xB000_0123;

        // Every buffer below stays in scope to the end of the test: the map is
        // nothing but addresses, so one dropped early would leave the
        // assertions reading freed memory and the test a coin flip. These are
        // stack arrays, and a Win64 user-mode stack sits far above the 0x10000
        // floor `safe::read_into` enforces.
        let actor = [0u8; 0x100];
        let actor_addr = actor.as_ptr() as usize;

        let mut slot = [0u8; SLOT_ACTOR_OFF + 8];
        slot[SLOT_EID_OFF..SLOT_EID_OFF + 4].copy_from_slice(&EID.to_le_bytes());
        slot[SLOT_ACTOR_OFF..SLOT_ACTOR_OFF + 8].copy_from_slice(&actor_addr.to_le_bytes());

        let values = [slot.as_ptr() as usize];
        // The key array is a hash chain nothing enumerates; it only has to be a
        // non-null pointer for `read_ptr` to hand it back.
        let keys = [0usize; 1];

        let mut container = [0u8; EIDMAP_OFF + 0x20];
        let b = EIDMAP_OFF;
        container[b + 0x8..b + 0xC].copy_from_slice(&1u32.to_le_bytes());
        container[b + 0xC..b + 0x10].copy_from_slice(&CAPACITY.to_le_bytes());
        container[b + 0x10..b + 0x18].copy_from_slice(&(keys.as_ptr() as usize).to_le_bytes());
        container[b + 0x18..b + 0x20].copy_from_slice(&(values.as_ptr() as usize).to_le_bytes());

        let map = eid_map(container.as_ptr() as usize).expect("a bucket count of 78942 is fine");
        assert_eq!(map.count, 1);
        assert_eq!(map.capacity, CAPACITY);
        assert_eq!(map.entries(), vec![(EID, actor_addr)]);
    }
}
