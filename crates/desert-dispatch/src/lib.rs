//! Desert Dispatch - the dispatch-mission subsystem of `DesertTooling.asi`.
//!
//! It edits the game's dispatch missions and the `dropsetinfo` rows they and
//! two `[Harvest]` levers pay from, **as the game loads them**: two inline
//! hooks on the `FactionNode` and `dropsetinfo` record loaders ([`hook`])
//! rewrite a record's raw bytes just before the game parses it, the way the
//! gathering yield multipliers in `desert_harvest::gatherer::hook` do for
//! `gimmickinfo`. It also keeps a census of every mission and reward row the
//! game has loaded, read straight off the disk's bytes, which is why it
//! exists in the first place (below).
//!
//! # Why hooks (build 26949954)
//!
//! Through 26636972 every static-info table was parsed once during loading and
//! its objects lived for the session, and this crate edited those parsed
//! objects from its own thread. Since 26949954 every record is loaded on
//! demand and its parsed object freed 30 s after its last access, then
//! re-parsed from disk (`desert_core::manager`): a freshly re-parsed record
//! would be vanilla until the next poll, and a dropset row is typically parsed
//! at the very moment the game rolls it, so the roll would pay vanilla. So the
//! edit moved into the loader, where every load passes.
//!
//! # What it writes, and where
//!
//! Two paths edit game records.
//!
//! * **The load path, [`hook`]'s `put`**: into the raw stream buffer the
//!   hooked loader was handed, inside the one record it is about to parse
//!   (the buffer is the whole table body during the boot pass, seen in game
//!   2026-11-29, or that record alone on a lazy load), at
//!   offsets the record's walk to its last byte returned
//!   (`desert_core::dispatch_walk`): a mission's middle-step duration
//!   (`u32`), `needSkillInfo` (`u32`, the raw `0` that means none),
//!   `needOperatorMinCount` (`u32`, `1`), eligible resource quantities
//!   through `materials::write_costs`, and both `i64` halves of a dropset
//!   entry's min/max pair. Nothing under `DryRun=1`.
//! * **The live path, [`apply`]'s `Ctx::put` and `entry`**: into the parsed objects of
//!   records loaded right now, when a lever moves mid-session - the same
//!   fields at their parsed offsets (`node::parsed`), from the vanilla the
//!   hooks remembered ([`remember`]). Preview skips live writes. Outside
//!   preview, disabling the subsystem restores remembered vanilla values.
//!
//! The live path also stamps manager entries' expiry before it writes
//! (`desert_core::manager::pin`), so the game cannot free an object
//! mid-write; that write lands in the manager's permanent entry array.
//!
//! **Nothing is written to save data, and nothing outlives the process.**
//! Every byte written is either a stream buffer the game parses and frees, or
//! a field of a parsed static-info record; those tables are re-read from disk
//! on every load and are never serialised (`docs/reference-internals.md`
//! section 20.18), so removing the plugin restores vanilla with nothing to
//! clean up. What the *game* may bank on its own out of a field this
//! subsystem wrote is the exception below.
//!
//! **No drop-table row is touched that is not named.** `Rewards` reaches only
//! `desert_core::dropset_table::DISPATCH_REWARD_KEYS` (every row a dispatch
//! operation's `rewardDropSetInfo` or `rewardDropMoney` names, generated from
//! the game's archive), and `Pouches` / `Breakables` only that module's
//! `ROWS`, from which every row another source pays from is refused; no key is
//! in both. `dropsetinfo` is the game-wide drop table, and any other row set
//! would make this a global loot mod by accident.
//!
//! **`Enabled=0`** leaves the hooks installed (an inline hook can only be
//! installed safely before the loaders are in use) and makes both return
//! after reading one atomic: nothing is read, remembered or written, and
//! every record loaded while it is 0 is vanilla. Turned off mid-session, the
//! live path also puts the loaded records back.
//!
//! # The levers
//!
//! The loader and live pass use the following fields.
//!
//! | Lever | Raw field (load) | Parsed field (live) | Note |
//! | --- | --- | --- | --- |
//! | `Speed` | middle step `operationProgress`, `u32` tenths of an hour | `steps[1]+0x08` | floored at one tenth |
//! | `MaterialReduction` | fixed material quantity, i64 at row +12 | vector +0x70, quantity at row +8 | camp materials only, never funds |
//! | `NoSkillRequirement` | `needSkillInfo`, `u32` `Skill` key, write `0` | `OP_SKILL_REQ` `+0xA2`, `u16` index, write `0xFFFF` | a parsed `0` makes a mission unstartable |
//! | `AnyOperatorCount` | `needOperatorMinCount`, `u32`, write `1` | `OP_MIN_OPERATORS` `+0x90` | `0` is stricter, not laxer; the one field a save could keep if the banking gates were on |
//! | `Rewards` | entry min/max `i64` pair, every kind but 13 | `+0x38`/`+0x40` | both halves, or entries invert |
//! | `Pouches` / `Breakables` (`[Harvest]`) | the same pair, kind 0 only | the same | harvest publishes them, this crate writes them |
//!
//! The two start-time gates are checked when a mission starts, so a mission
//! already running keeps running under them; a **repeating** mission
//! re-checks on every restart.
//!
//! **The one exception that could outlive the plugin is inert when last
//! measured.** `Rewards` banks nothing: the payout re-reads the `dropsetinfo`
//! amounts at the moment items are granted (section 20.18). The lever that
//! *could* leave something behind is `AnyOperatorCount`: a completed mission
//! stores an `i64` percent whose surplus-worker term is `max(0, workersSent -
//! minOperators)`, so with the minimum forced to `1` a full crew would look
//! like a surplus crew and a deferred payout would be inflated, even after the
//! plugin was gone. Both gates in front of that read `0` when measured
//! (2026-09-11, build 25116796): no mission defers a payout and the stored
//! percent ignores the worker count. They are found **by signature** on the
//! two instructions that test them (`node::globals`, one walk of the image)
//! and printed on the `[banking]` line at startup, which - not this comment -
//! is the check after an update.
//!
//! # Why it exists
//!
//! `docs/findings/2026-09-10-dispatch.md` is a static-analysis study of the
//! game's dispatch missions (**FactionOperation** internally). A mission is
//! a sub-record of a `FactionNodeInfo` record, and which conditions actually
//! appear in a mission's condition list is what static analysis could not
//! settle; the census answers it, and the corrections its dumps forced (the
//! duration is the middle step's, not `+0xC0`; the reward amount is a pair;
//! `kind 13` is not an item drop) are why the levers could be built at all.
//! Since 26949954 the census is fed by the hooks: one line per mission and per
//! reward row the first time it loads, and cumulative summaries, all of it the
//! disk's vanilla whatever the levers say.
//!
//! # The buff/stat census
//!
//! One more diagnostic rides this subsystem's thread, behind `DumpBuffs`:
//! [`buff`] and `census` walk the parsed `buffinfo` and `statusinfo` records
//! and log the buff effects that touch a drop rate, a sell price, a crime
//! price or a dispatch reward rate. They contain no `safe::write`, no hook and
//! no call into a game function. Since 26949954 a record can be loaded on
//! demand and evicted, so a pass sees only the records the game has loaded
//! at that moment, and says so. Its lines carry their own `[buffs]` tag.
//!
//! This crate is an rlib with no `DllMain` of its own: `desert-tooling` owns
//! the entry point, the host-exe gate, the log file and the shared ini, and
//! calls [`start`] on a thread of its own.

// The shared plumbing lives in desert-core, re-exported under the names this
// workspace has always used, so `crate::log!`, `crate::safe::read` and
// `crate::module::MainModule` keep resolving inside every module here. `log`
// names both a module and the exported macro; one `use` brings in both.
// `manager` is the static-info record-manager plumbing the hooks and the live
// path read their tables through. Only the modules this crate uses are named.
// `hook` is not re-exported: this crate's own `hook` module installs its two
// loader hooks through `desert_core::hook` directly, and re-exports what it
// uses of it (`install`, `hex`, `Hook`), as `desert_harvest::gatherer::hook`
// does. Until 26949954 `hook` and `trampoline` were left out on purpose, as a
// guard against a hook being added by habit; the lazy loader made a hook the
// design, so that guard is gone.
pub use desert_core::{gimmick, ini, log, manager, schema};
#[cfg(windows)]
pub use desert_core::{module, safe};

// Same split as every other crate here: anything that talks to the game or to
// Win32 is #[cfg(windows)], the rest links natively on Linux so `cargo test
// --target x86_64-unknown-linux-gnu` runs the unit tests.
// The buff/stat census's pure half (layout, decoders, rendering); its walk
// (`census`, Windows-only) reads and logs and does nothing else.
pub mod buff;
pub mod config;
pub mod materials;
pub mod node;
// The load-time patch over a walked record: pure, so every decision and the
// apply oracle run natively.
pub mod patch;
pub mod remember;

#[cfg(windows)]
mod apply;
#[cfg(windows)]
mod census;
#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
mod scan;
#[cfg(windows)]
pub use scan::start;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What this subsystem's log lines are tagged with in the one shared
/// `DesertTooling.log`.
///
/// `desert_core::log!` expands to `log::write_tagged(crate::LOG_TAG, ...)`, and
/// `crate::` in a `macro_rules!` body resolves at the **call site's** crate, so
/// this one line is what makes every `crate::log!` in this crate compile and
/// come out as `[dispatch]`. Nothing else names it.
pub const LOG_TAG: &str = "dispatch";

#[cfg(test)]
mod tests {
    #[test]
    fn core_is_linked() {
        // Both tables this subsystem walks are found through desert-core's
        // gimmick resolver, so the link is not incidental.
        assert_eq!(super::gimmick::FACTION_NODE_TABLE, b"FactionNode");
        assert_eq!(super::gimmick::DROPSET_TABLE, b"dropsetinfo");
        // And the two the read-only census walks, found the same way.
        assert_eq!(super::gimmick::BUFF_TABLE, b"buffinfo");
        assert_eq!(super::gimmick::STATUS_TABLE, b"statusinfo");
    }
}
