//! Inventory targets for automatic gathering, loose items and hand catches.
//! The worker filters candidates, the sweep checks the bag again and grant
//! callbacks see a short-lived allowance for exactly one actor and row.
//! The HUD and yield cache are not inventory counters.

use super::actors::{self, InventorySlot, InventoryTab};
use super::{game, ground, native, selection::Action, tables};
use crate::{hook, module::ScanImage, safe, trampoline};
use desert_core::{limit_items::{self, MAX_OUTPUTS}, limits, manager};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

type Counts = BTreeMap<u32, u64>;

fn read_bag(tab: InventoryTab) -> Option<(Vec<InventorySlot>, Counts)> {
    if !tab.valid() { return None; }
    let slots = actors::tab_slots(&tab)?;
    // Read the manager once for this walk. Its entries hold stable keys
    // even when the corresponding parsed item records are unloaded.
    let (n, entries) = manager::view(tables::item_slot_addr()?)?;
    let mut counts = Counts::new();
    for slot in &slots {
        if u32::from(slot.item_index) >= n { return None; }
        let key = manager::key(entries, usize::from(slot.item_index)).filter(|&key| key != 0)?;
        let count = counts.entry(key).or_default();
        *count = count.checked_add(u64::try_from(slot.count).ok()?)?;
    }
    Some((slots, counts))
}

/// Menu polling is independent of auto-gathering and doesn't need a scene
/// scan. Never use this (potentially stale) snapshot for pickup decisions.
#[derive(Default)]
pub(crate) struct MenuBag(Option<Instant>);

impl MenuBag {
    pub(crate) fn tick(&mut self, world: Option<&game::World>, tab: Option<i16>) {
        if !limits::counts_requested() { return; }
        if world.is_some() && self.0.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        self.0 = Some(Instant::now());
        let counts = world.and_then(actors::find_manager_current)
            .and_then(actors::player_actor)
            .and_then(actors::inventory_tabs)
            .and_then(|tabs| actors::bag_tab(&tabs, tab))
            .and_then(read_bag).map(|(_, counts)| counts);
        limits::publish_counts(counts);
    }
}

fn catch_key(row: u16) -> Option<u32> {
    let (n, entries) = manager::view(tables::character_slot_addr()?)?;
    if u32::from(row) >= n { return None; }
    limit_items::catch_item(manager::key(entries, usize::from(row))?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Gather(u16),
    Catch(u16),
    Ground(ground::Stack),
}

#[derive(Debug)]
struct Allowance {
    item: u32,
    held: u64,
    room: u32,
    unconfirmed: AtomicU32,
}

#[derive(Debug)]
struct Grant {
    source: Source,
    allowances: Vec<Allowance>,
}

impl Grant {
    fn get(&self, key: u32) -> Option<&Allowance> {
        self.allowances.iter().find(|a| a.item == key)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Plan {
    rules: Arc<BTreeMap<u32, u32>>,
    limited: Option<Limited>,
}

#[derive(Debug, Clone)]
struct Limited {
    slots: Vec<InventorySlot>,
    grant: Arc<Grant>,
    selected_at: Instant,
}

impl Plan {
    pub(super) fn limited(&self) -> bool { self.limited.is_some() }

    pub(super) fn clip(&self, item: u32, count: u32) -> u32 {
        self.limited.as_ref().and_then(|l| l.grant.get(item)).map_or(count, |a| count.min(a.room))
    }

    /// Called by the sweep only after the normal ownership and bag gates.
    /// Recheck rules even on unrestricted requests. A new rule could have
    /// been saved while the event was parked.
    pub(super) fn arm(&self, eid: u32, tab: InventoryTab, ground_actor: Option<usize>) -> Result<(), String> {
        if !limits::try_rules().is_some_and(|r| r == self.rules) {
            return Err("item limits changed".into());
        }
        // A carrier can keep its entity ID while its contents change. Check
        // even an unrestricted pickup in case it now holds a limited item.
        if let Some(actor) = ground_actor.filter(|_| !self.rules.is_empty()) {
            let stack = ground::stack(actor).ok_or("ground item unavailable")?;
            let expected = self.rules.contains_key(&stack.key).then_some(Source::Ground(stack));
            if self.limited.as_ref().map(|l| l.grant.source) != expected {
                return Err("ground item changed since selection".into());
            }
        }
        let Some(limited) = &self.limited else { return Ok(()) };
        // Even a bag with unchanged free space can have gained a whole stack.
        if actors::tab_slots(&tab).as_ref() != Some(&limited.slots) {
            return Err("bag contents changed".into());
        }
        let mut active = ACTIVE.try_write().map_err(|_| "item grant busy")?;
        if active.as_ref().is_some_and(|p| p.at >= limited.selected_at) {
            return Err("another pickup was already sent".into());
        }
        *active = Some(Pending {
            eid, at: Instant::now(), grant: Arc::clone(&limited.grant), received: AtomicBool::new(false),
        });
        Ok(())
    }
}

static GATHER_READY: AtomicBool = AtomicBool::new(false);
static CATCH_READY: AtomicBool = AtomicBool::new(false);
static GROUND_READY: AtomicBool = AtomicBool::new(false);

// A refused stack can stay in range for minutes. Explain it once per
// entity, with a bounded history for the current world.
static SKIPPED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

fn skip_ground(eid: u32, why: std::fmt::Arguments<'_>) -> bool {
    if let Ok(mut seen) = SKIPPED.try_lock() {
        if seen.len() < 128 && !seen.contains(&eid) {
            seen.push(eid);
            drop(seen);
            crate::log!("[limits] ground eid={eid:08X} {why}, left on ground");
        }
    }
    false
}

/// One lazy bag walk per selection, shared by every nearby candidate.
#[derive(Default)]
pub(crate) struct Filter {
    bag: Option<Option<(Vec<InventorySlot>, Counts)>>,
    pub(super) selected: Option<Plan>,
}

impl Filter {
    pub(super) fn manual() -> Self { Self::default() }

    pub(super) fn automatic() -> Self {
        Self { selected: Some(Plan { rules: limits::rules(), limited: None }), bag: None }
    }

    pub(super) fn accepts(&mut self, action: &Action, actor: usize, eid: u32, tab: Option<InventoryTab>) -> bool {
        let Some(plan) = &mut self.selected else { return true };
        let rules = &plan.rules;
        let single;
        let (source, outputs, ready) = match action {
            Action::Skin(_) => {
                self.selected = None;
                return true;
            }
            _ if rules.is_empty() => return true,
            Action::Item(_) => {
                if !GROUND_READY.load(Ordering::Acquire) { return false; }
                let Some(stack) = ground::stack(actor) else {
                    return skip_ground(eid, format_args!("unreadable stack"));
                };
                single = [stack.key];
                (Source::Ground(stack), single.as_slice(), &GROUND_READY)
            }
            Action::Gather(node, _) => {
                let Some(key) = node.key else { return false };
                (Source::Gather(node.index), limit_items::node_items(key), &GATHER_READY)
            }
            Action::Catch(_, Some(row)) => {
                let Some(key) = catch_key(*row) else { return false };
                single = [key];
                (Source::Catch(*row), single.as_slice(), &CATCH_READY)
            }
            Action::Catch(_, None) => return false,
        };
        if outputs.is_empty() || outputs.len() > MAX_OUTPUTS { return false; }
        if !outputs.iter().any(|item| rules.contains_key(item)) { return true; }
        if !ready.load(Ordering::Acquire) { return false; }
        let selected_at = Instant::now();
        let bag = self.bag.get_or_insert_with(|| tab.and_then(read_bag));
        let Some((slots, counts)) = bag else { return false };
        if waiting(counts) { return false; }
        let mut allowances = Vec::new();
        for &item in outputs {
            let Some(&limit) = rules.get(&item) else { continue };
            let held = counts.get(&item).copied().unwrap_or(0);
            let room = limits::remaining(limit, held);
            // PickUpItem takes the entire object. Reducing the original
            // quantity in the grant would silently delete the remainder.
            if let Source::Ground(stack) = source {
                if stack.count > room {
                    return skip_ground(eid, format_args!(
                        "item {item} held {held} limit {limit} stack {}", stack.count
                    ));
                }
            }
            // The game chooses the output after the request. Never consume
            // a mixed node when one of its possible results has no room.
            if room == 0 { return false; }
            allowances.push(Allowance { item, held, room, unconfirmed: AtomicU32::new(0) });
        }
        plan.limited = Some(Limited {
            selected_at, slots: slots.clone(),
            grant: Arc::new(Grant { source, allowances }),
        });
        true
    }
}

// Serialize only limited requests. A grant can run before enqueue returns,
// and the client bag can lag behind that grant. Wait for the amount to show
// in the actual bag or the normal receipt window to expire on a failed send.
struct Pending {
    eid: u32,
    at: Instant,
    grant: Arc<Grant>,
    received: AtomicBool,
}

static ACTIVE: RwLock<Option<Pending>> = RwLock::new(None);
const WINDOW: Duration = Duration::from_secs(2);

pub(super) fn clear() {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = None;
    SKIPPED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Don't let a failed send leave a matching manual pickup subject to the cap.
pub(super) fn disarm(eid: u32) {
    if let Ok(mut active) = ACTIVE.try_write() {
        if active.as_ref().is_some_and(|p| p.eid == eid) { *active = None; }
    }
}

fn waiting(counts: &Counts) -> bool {
    let active = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
    let Some(p) = active.as_ref().filter(|p| p.at.elapsed() < WINDOW) else { return false };
    if !p.received.load(Ordering::Acquire) { return true; }
    let mut outstanding = false;
    for a in &p.grant.allowances {
        let paid = a.unconfirmed.load(Ordering::Relaxed);
        if paid == 0 { continue; }
        if counts.get(&a.item).copied().unwrap_or(0) < a.held + u64::from(paid) {
            outstanding = true;
        } else {
            // Once observed, spending or dropping some must not make this
            // old grant look pending again for the rest of the window.
            a.unconfirmed.store(0, Ordering::Relaxed);
        }
    }
    outstanding
}

impl Pending {
    fn matches(&self, eid: u32, source: Source) -> bool {
        self.eid == eid && self.grant.source == source && self.at.elapsed() < WINDOW
            && !self.received.load(Ordering::Acquire)
    }
}

/// The catch hook has already applied the correct species multiplier.
pub(crate) fn catch_count(eid: u32, row: u16, count: u32) -> u32 {
    let Ok(active) = ACTIVE.try_read() else { return count };
    let Some(p) = active.as_ref().filter(|p| p.matches(eid, Source::Catch(row))) else { return count };
    let [a] = p.grant.allowances.as_slice() else { return count };
    let after = count.min(a.room);
    a.unconfirmed.store(after, Ordering::Relaxed);
    p.received.store(true, Ordering::Release);
    crate::log!("[limits] catch eid={eid:08X} item {} held {} grant {count} -> {after}", a.item, a.held);
    after
}

/// Let the existing loose-item hook scale only the bonus that fits. Record
/// the actual grant even at 1x or after a discard so a second pickup waits
/// for the bag to catch up. Manual and unrelated grants keep normal yield.
pub(super) fn ground_grant(frame: usize, stack: ground::Stack, grant: impl FnOnce(u32) -> u32) -> u32 {
    let Ok(active) = ACTIVE.try_read() else { return stack.count };
    let Some(p) = active.as_ref().filter(|p| matches!(p.grant.source, Source::Ground(_))
        && !p.received.load(Ordering::Acquire) && p.at.elapsed() < WINDOW)
    else { return grant(u32::MAX) };
    let Some(eid) = frame.checked_add(0x28).and_then(safe::read_ptr).and_then(actors::actor_eid)
    else { return stack.count };
    if p.eid != eid { return grant(u32::MAX); }
    if p.grant.source != Source::Ground(stack) { return stack.count; }
    let Some(a) = p.grant.get(stack.key) else { return stack.count };
    let after = grant(a.room);
    a.unconfirmed.store(after, Ordering::Relaxed);
    p.received.store(true, Ordering::Release);
    crate::log!("[limits] ground eid={eid:08X} item {} held {} stack {} grant {after}", stack.key, a.held, stack.count);
    after
}

/// Build 27471360 merges stackable results before the inventory call.
#[derive(Clone, Copy, Default)]
struct Roll {
    item: usize,
    key: u32,
    count: u32,
}

fn rolled(frame: usize, storage: &mut [Roll; MAX_OUTPUTS]) -> Option<&[Roll]> {
    let data = safe::read_ptr(frame.checked_add(0xe0)?)?;
    let n = safe::read::<u32>(frame.checked_add(0xe8)?)?;
    let cap = safe::read::<u32>(frame.checked_add(0xec)?)?;
    if n == 0 || n > cap || cap > 16 || !data.is_multiple_of(8)
        || (cap == 1) != (data == frame.checked_add(0xf0)?)
    { return None; }
    let rows = storage.get_mut(..n as usize)?;
    for (i, result) in rows.iter_mut().enumerate() {
        let row = data.checked_add(i * 0x38)?;
        if safe::read::<u8>(row)? != 0 { return None; }
        let item = safe::read_ptr(row + 0x30)?;
        if !item.is_multiple_of(8) || safe::read::<u64>(item)? != u64::MAX { return None; }
        let key = tables::item_key(safe::read::<u16>(item + 8)?)?;
        let count = u32::try_from(safe::read::<i64>(item + 0x10)?).ok()?;
        if count == 0 { return None; }
        *result = Roll { item, key, count };
    }
    for row in rows.iter() {
        if rows.iter().filter(|r| r.key == row.key).count() != 1 { return None; }
    }
    Some(rows)
}

fn target(frame: usize) -> Option<(u32, Source)> {
    let actor = safe::read_ptr(frame.checked_add(0x28)?)?;
    let component = safe::read_ptr(frame.checked_add(0x3b0)?)?;
    if safe::read_ptr(component + 8)? != actor { return None; }
    let index = safe::read::<u16>(component + actors::GIMMICK_RECORD_INDEX_OFF)?;
    Some((actors::actor_eid(actor)?, Source::Gather(index)))
}

/// # Safety
/// Only the checked gathering site (or an owned replay frame) may supply
/// this pointer. Its newly created items belong to this transaction.
pub(crate) unsafe extern "system" fn on_gather(frame: usize) -> u32 {
    let Ok(active) = ACTIVE.try_read() else { return 0 };
    let Some(p) = active.as_ref() else { return 0 };
    if p.received.load(Ordering::Acquire) || p.at.elapsed() >= WINDOW { return 0; }
    let Some((eid, source)) = target(frame) else { return 0 };
    if !p.matches(eid, source) { return 0; }
    let mut storage = [Roll::default(); MAX_OUTPUTS];
    let Some(rows) = rolled(frame, &mut storage) else {
        crate::log!("[limits] eid={eid:08X} unexpected gathering rows, grant unchanged");
        return 0;
    };
    for &Roll { item, key, count } in rows {
        let Some(a) = p.grant.get(key) else { continue };
        let after = count.min(a.room);
        // SAFETY: isolated item instance checked above, immediately before the
        // game validates its count. No bag or shared static record is writable here.
        if after < count && !unsafe { safe::write(item + 0x10, i64::from(after)) } {
            crate::log!("[limits] item {key} grant write refused");
            return 0;
        }
        a.unconfirmed.store(after, Ordering::Relaxed);
        crate::log!("[limits] gather eid={eid:08X} item {key} held {} grant {count} -> {after}", a.held);
    }
    p.received.store(true, Ordering::Release);
    0 // the replayed code and subsequent argument setup replace r8
}

pub(crate) fn install(module: &ScanImage, anchors: &game::Anchors, catching: bool, ground: bool) {
    CATCH_READY.store(catching, Ordering::Release);
    GROUND_READY.store(ground, Ordering::Release);
    if !ground {
        crate::log!("[limits] ground item layout unavailable, skipping loose auto-loot while limits are set");
    }
    let hit = |name: &str| anchors.get(name)?.checked_sub(module.base);
    let Some(site) = native::gather_grant_site(module.bytes(), hit) else {
        crate::log!("[limits] gathering layout unavailable, skipping capped nodes");
        return;
    };
    let Some(target) = module.base.checked_add(site) else { return };
    let mut bytes = [0; native::GATHER_REPLAY.len()];
    if !safe::read_into(target, &mut bytes) || bytes != native::GATHER_REPLAY { return; }
    let Some(resume) = target.checked_add(bytes.len()) else { return };
    let callback: hook::CountCallback = on_gather;
    let stub = trampoline::count_hook_stub(callback as usize, resume, &bytes, 5); // rbp
    // SAFETY: startup, four whole position-independent instructions. No
    // incoming branch inside them. rsp is call-aligned and all volatile
    // arguments are assigned after this point, before the inventory call.
    match unsafe { hook::install_raw(target, bytes.len(), &stub) } {
        Ok(_) => {
            GATHER_READY.store(true, Ordering::Release);
            crate::log!("[limits] gathering grant +0x{site:X} installed, catch hook={catching}");
        }
        Err(e) => crate::log!("[limits] gathering hook refused: {e}"),
    }
}

#[cfg(test)]
pub(crate) fn enable_for_replay() {
    GATHER_READY.store(true, Ordering::Release);
    CATCH_READY.store(true, Ordering::Release);
    GROUND_READY.store(true, Ordering::Release);
}
