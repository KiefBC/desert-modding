//! Shared plumbing for the Crimson Desert ASI plugins.
//!
//! This crate ships nothing on its own; it is linked into `desert-harvest`,
//! `desert-overlay` and `desert-dispatch`. It holds exactly the things that must not exist twice:
//! the crash-safe logger, the guarded game-memory reads, the inline
//! trampoline hook, PE/RTTI/pattern scanning, the static-info record-manager
//! walk, the ini reader, the settings
//! schema the overlay draws every mod's menu from, and the gather record table
//! both mods classify nodes with.
//!
//! Module split, same rule as the plugins: modules that touch the Win32 API
//! are `#[cfg(windows)]`, everything else compiles (and is unit tested)
//! natively on Linux, so `cargo test --target x86_64-unknown-linux-gnu` works.

/// The tag `log!` puts on a line written from inside this crate.
///
/// Every crate that invokes [`log!`] needs one at its root: the macro expands
/// to `crate::LOG_TAG`, which resolves in the *invoking* crate. `desert-core`
/// is no exception - its own tests invoke the macro, and a shared library that
/// ever logs should say so rather than borrow a plugin's name.
pub const LOG_TAG: &str = "core";

pub mod collect;
pub mod container_table;
pub mod creature;
pub mod dispatch_walk;
pub mod drop_levers;
pub mod dropset_table;
pub mod gimmick;
pub mod ini;
pub mod inventory;
pub mod limit_items;
pub mod limits;
pub mod log;
pub mod live;
pub mod manager;
pub mod pattern;
pub mod pe;
pub mod quest_items;
pub mod range;
pub mod rtti;
pub mod schema;
pub mod species_table;
pub mod telemetry;
pub mod trampoline;
pub mod trust;
pub mod walk;

#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
pub mod module;
#[cfg(windows)]
pub mod safe;
