//! The species store: how each `characterinfo` row is caught, by name.
//!
//! The class bytes do not say what a creature is. The Rice Fish carries the
//! insect class byte 0x80 on type 6, and so does the raccoon (row 6684 on
//! 26361232), which is carried and skinned, never bagged
//! (`desert_core::creature::BUG_CLASSES`). The species record does say: the
//! generated table `desert_core::species_table` files every `Animal_*`
//! record as a `Bug`, `Fish` or `Critter` bag catch or as `NotHandCatchable`,
//! and every other record with the `Dead_Loot` interaction by its spawn ally
//! group: a `Body` (`Ally_Enemy`: bandits, criminals, monsters), a
//! `FriendlyBody` (`Ally_NPC`, `Ally_Guard`, `Ally_Mercenary`: citizens,
//! traders, named uniques, mercenaries), or `Protected` (`Ally_Player` and
//! the playable characters: never touched); a record in no ally group falls
//! back to its `isEnableFriendly` flag.
//! Rows shift between game builds (3935 on 25477059, 3966 on 26361232), so
//! the row is never the key: the record's **name** is. This module reads
//! every `characterinfo` row's name once, on the plugin thread, looks it up in
//! that table and stores one byte per row. Both halves then ask one atomic
//! byte through [`class`]: the looter's catch classifier and the catch-count
//! hook, which runs on a game thread and may do nothing more than that.
//!
//! **Since 26949954 the name comes off the manager entry**
//! (`desert_core::manager::name`, `[[entry+8]]`), not off the parsed record:
//! every `*Info` record lost its `stringKey`, and records are loaded lazily
//! and evicted, so most rows have no parsed object at any given moment. The
//! entry holds the name for every row, loaded or not, so one walk names the
//! whole table. (Through 26636972 the name place in the parsed record was
//! probed, `gimmick::probe_record_name`, and only loaded rows were named.)
//!
//! Everything here is plugin-thread work, after the boot grace, rate-limited,
//! and every read goes through `safe`. A walk that reads no name at all says
//! so once and is retried on the same cadence.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use desert_core::creature::{SpeciesBits, SpeciesClass, SpeciesClasses, SPECIES_ROWS};
use desert_core::species_table::species_class;
use desert_core::manager;

use crate::looter::tables::character_slot_addr;

/// Each row's class, by its name. Set by the plugin thread, read by anyone.
static CLASSES: SpeciesClasses = SpeciesClasses::new();
/// Rows whose name has been read and judged, whether the table knows the
/// name or not; the walk skips them.
static EXAMINED: SpeciesBits = SpeciesBits::new();
/// True once a walk has named at least one row.
static BUILT: AtomicBool = AtomicBool::new(false);

/// Species rows seen in the live 26361232 log (2026-11-02): the Rice Fish
/// (3966, class 0x80), the bugs (3887, 3888, 3895, 3902, 3916), the fish
/// (4031 class 0x23, 4036 class 0x65) and the Raccoon (6684,
/// `Animal_Raccoon_Wild_30042`, class 0x80, `NotHandCatchable`: the class
/// byte alone took it for a bug). Their names and classes are logged once
/// each, so the next log shows what the table is matching against.
/// Build-specific on purpose: these are only ever printed, never decided on.
const LOG_ROWS: [u16; 9] = [3966, 3887, 3888, 3895, 3902, 3916, 4031, 4036, 6684];

/// Walks that named nothing before the WARN line.
const WARN_AFTER: u32 = 3;
/// How often the table is walked for rows not named yet.
const WALK_EVERY: Duration = Duration::from_secs(10);
/// The manager's record count is held to this, as everywhere else.
const MAX_RECORDS: u32 = 0x40000;

struct State {
    last_walk: Option<Instant>,
    misses: u32,
    warned: bool,
    /// Bit `i` set once `LOG_ROWS[i]` has been logged.
    rows_logged: u16,
    /// The counts the last `[species] table:` line printed.
    last_counts: Option<Counts>,
}

/// Bookkeeping, plugin thread only, taken with `try_lock`.
static STATE: Mutex<State> = Mutex::new(State {
    last_walk: None,
    misses: 0,
    warned: false,
    rows_logged: 0,
    last_counts: None,
});

/// The `[species] table:` line's numbers.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Counts {
    bug: usize,
    fish: usize,
    critter: usize,
    not_catchable: usize,
    body: usize,
    friendly_body: usize,
    protected: usize,
    /// Rows whose name was read and is not in the species table: people,
    /// mounts, props without loot, and any species newer than the table.
    unknown: usize,
}

/// How `row`'s species is caught, by its record's name. One atomic load: safe
/// on the game thread, inside a hook. `None` for a name the species table
/// does not hold and for every row until the walk has read it, which the
/// classifiers (`creature::catch_class_by_species`) answer with the class
/// bytes, exactly as before the table existed.
pub fn class(row: u16) -> Option<SpeciesClass> {
    CLASSES.get(row)
}

/// The word the log lines use for a row's species class.
pub fn class_name(class: Option<SpeciesClass>) -> &'static str {
    match class {
        Some(SpeciesClass::Bug) => "bug",
        Some(SpeciesClass::Fish) => "fish",
        Some(SpeciesClass::Critter) => "critter",
        Some(SpeciesClass::NotHandCatchable) => "not-catchable",
        Some(SpeciesClass::Body) => "body",
        Some(SpeciesClass::FriendlyBody) => "friendly-body",
        Some(SpeciesClass::Protected) => "protected",
        None => "unknown",
    }
}

/// Has the first walk finished? Before it, [`class`] answers `None` for
/// every row and the classifiers behave exactly as they did without it.
pub fn built() -> bool {
    BUILT.load(Ordering::Relaxed)
}

/// True on the game thread (the sweep hook's), where nothing here may read a
/// string.
fn on_game_thread() -> bool {
    let game = crate::looter::events::game_thread_id();
    if game == 0 {
        return false;
    }
    // SAFETY: `GetCurrentThreadId` takes no arguments and only reads the
    // calling thread's own TEB; it is sound to call from any thread.
    let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    tid == game
}

/// `(record count, entries)` of the `characterinfo` manager, when it is there
/// and its count is in range.
fn table() -> Option<(u32, usize)> {
    let (count, entries) = manager::view(character_slot_addr()?)?;
    (count > 0 && count < MAX_RECORDS).then_some((count, entries))
}

/// The species name of `row`, off its manager entry. `None` for a row past
/// the table, a name that will not read, and always on the game thread. For
/// the F11 survey and the log; nothing decides on it.
pub fn name(row: u16) -> Option<String> {
    if on_game_thread() {
        return None;
    }
    let (count, entries) = table()?;
    (u32::from(row) < count).then_some(())?;
    manager::name(entries, usize::from(row))
}

/// Name every row not named yet and store its class. Returns the log lines
/// to print.
fn walk(st: &mut State, now: Instant) -> Vec<String> {
    let mut lines = Vec::new();
    if st.last_walk.is_some_and(|t| now.duration_since(t) < WALK_EVERY) {
        return lines;
    }
    st.last_walk = Some(now);
    let Some((count, entries)) = table() else { return lines };
    let n = (count as usize).min(SPECIES_ROWS);
    let first = !built();
    let mut named_now = 0usize;
    for i in 0..n {
        let Ok(row) = u16::try_from(i) else { break };
        if EXAMINED.contains(row) {
            continue;
        }
        let Some(name) = manager::name(entries, i) else { continue };
        EXAMINED.set(row);
        named_now += 1;
        if let Some(c) = species_class(&name) {
            CLASSES.set(row, c);
        }
    }
    if EXAMINED.count() == 0 {
        st.misses += 1;
        if st.misses >= WARN_AFTER && !st.warned {
            st.warned = true;
            lines.push(format!(
                "[species] WARN no characterinfo name read off the manager entries ({count} rows); catches are classified by their class bytes alone"
            ));
        }
        return lines;
    }
    BUILT.store(true, Ordering::Relaxed);
    if named_now == 0 && !first {
        return lines;
    }

    let [bug, fish, critter, not_catchable, body, friendly_body, protected] = CLASSES.counts();
    let unknown =
        EXAMINED.count().saturating_sub(bug + fish + critter + not_catchable + body + friendly_body + protected);
    let counts = Counts { bug, fish, critter, not_catchable, body, friendly_body, protected, unknown };
    if st.last_counts != Some(counts) {
        st.last_counts = Some(counts);
        lines.push(format!(
            "[species] table: {bug} bug, {fish} fish, {critter} critter, {not_catchable} not catchable, \
             {body} body, {friendly_body} friendly body, {protected} protected, {unknown} unknown ({} of {count} characterinfo names read off the manager entries)",
            EXAMINED.count()
        ));
    }

    for (i, &want) in LOG_ROWS.iter().enumerate() {
        let bit = 1u16 << i;
        if st.rows_logged & bit != 0 || u32::from(want) >= count {
            continue;
        }
        if let Some(n) = manager::name(entries, usize::from(want)) {
            st.rows_logged |= bit;
            lines.push(format!("[species] row {want} = {n} ({})", class_name(class(want))));
        }
    }
    lines
}

/// One step of the species work: fill and grow the class store from the
/// manager entries' names. Called once a second by the harvest thread
/// after the boot grace; everything inside is rate-limited, and it does
/// nothing without the `characterinfo` slot.
pub fn tick() {
    if character_slot_addr().is_none() || on_game_thread() {
        return;
    }
    let Ok(mut st) = STATE.try_lock() else { return };
    let lines = walk(&mut st, Instant::now());
    drop(st);
    for line in lines {
        crate::log!("{line}");
    }
}
