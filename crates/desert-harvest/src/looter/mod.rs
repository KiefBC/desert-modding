//! Auto-loot and manual pickups share one worker and game-thread queue.
//!
//! * `actors` and `game::pickup` read the scene and resolve the winning slot.
//! * [`classification`], [`selection`] and [`tracking`] implement the rules
//!   using plain values, without Windows APIs or direct game access.
//! * `autogather` coordinates the inventory check and parks the request.
//!   `events` revalidates it and enqueues it on the game thread.

// Same split as desert-core: anything that talks to the game or to Win32 is
// #[cfg(windows)], the rest links natively on Linux so `cargo test` runs there.
pub mod classification;
pub mod config;
pub mod ground;
mod ground_items;
/// The item-log filter's policy and live settings; the hook is [`itemlog`].
pub mod logfilter;
pub mod native;
pub mod payload;
pub mod recorder;
pub mod selection;
pub mod tracking;

#[cfg(windows)]
pub mod actors;
/// The auto-gather pacing policy. It was `gatherer.rs` while this was its own
/// crate; renamed so that `crate::gatherer` means only the yield half.
#[cfg(windows)]
pub mod autogather;
#[cfg(windows)]
pub mod events;
#[cfg(windows)]
pub mod game;
#[cfg(windows)]
pub mod hunting;
/// The gate hook on the HUD side item log's line builder.
#[cfg(windows)]
pub mod itemlog;
#[cfg(windows)]
pub(crate) mod item_limits;
#[cfg(windows)]
pub(crate) mod notices;
#[cfg(windows)]
pub mod tables;

/// The helpers the one harvest thread (`crate::entry`) calls for this half:
/// the hook installs, the event API, the yields cache, the config reads.
#[cfg(windows)]
pub(crate) mod entry;

#[cfg(any(windows, test))]
pub(crate) mod trust;
