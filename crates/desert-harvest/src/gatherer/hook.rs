//! The gimmickinfo record-loader hook: multiply the yield scalars in the raw
//! table bytes just before the game parses each record.
//!
//! ## The game side
//!
//! The record loader (`+0x3E7730` on 26949954; `FUN_140385cd0` on 25246367),
//! `(mgr, status, idx, stream)`, its RVA resolved at runtime by
//! `desert_core::gimmick::resolve_record_loader`, never hard-coded. Its one
//! lazy caller is the table's accessor, which the getter calls only when the
//! record's entry holds no object (`entries[idx].object == null`); at boot
//! the game also runs the whole table through it, record by record (below,
//! seen in game 2026-11-29). It
//! allocates the record object and then calls the deserializer, which reads
//! the record sequentially out of the stream. Our hook runs before that, while
//! the bytes are still raw.
//!
//! `idx` arrives in `r8w`: the upper 48 bits are garbage, so it is masked
//! with `0xFFFF` exactly as the game does (`movzx r15d,r8w`).
//!
//! ```text
//! Manager (mgr), build 26949954 (desert_core::manager)
//!   +0x18  ptr   entries, 48 bytes each: u32 key at +0, file offset +0x10,
//!                record size +0x14, parsed object +0x20 (null = not loaded),
//!                expiry +0x28
//!   +0x20  u32   record_count
//!                (26636972: entries +0x20 of 24 bytes, count +0x28; through
//!                26480954: count +0x08, offsets table +0x28, objects +0x58)
//!
//! Stream (StreamLayout::NEW since 26361232; StreamLayout::OLD through 25477059)
//!   +0x20  ptr   buffer                                               (+0x10)
//!   +0x28  u32   size                                                 (+0x18)
//!   +0x2c  u32   cursor                                               (+0x1c)
//!     two shapes on 26949954, both read (see "Two stream shapes" below):
//!     whole table (boot, seen in game): the table body, size the body
//!       file's size, cursor == entry.file_offset; the record is the
//!       entry.size bytes at buffer + cursor. The only shape through 26636972.
//!     one record (the lazy accessor, read off its code, not yet seen in
//!       game): the ONE record being loaded, size == entry.size, cursor 0
//!
//! Record  on 26949954 (HeaderShape::KeyOnly):
//!           u32 key, u32 index, 0x00, u32 path_len, path, u8 flag, ...fields...
//!         on 26361232 through 26636972 (HeaderShape::NameFirst):
//!           u32 name_len, name, u32 key, 0x00, u32 path_len, path, u8 flag, ...
//!         through 25477059 (HeaderShape::KeyFirst):
//!           u32 key, u32 name_len, name, 0x00, ...fields...
//! ```
//!
//! The header shape is latched from the first record that validates as
//! exactly one shape and logged once (`[gimmick] record header: ...`). On the
//! first 26361232 launch the old parser rejected every record without a word,
//! as the old stream offsets had before it; so every silent drop is now
//! counted on the `[stat]` line, and a path that eats every record says so
//! once with a `WARN`. Since 26949954 the record no longer carries its name;
//! log lines take it from `desert_core::collect`.
//!
//! ## Two stream shapes (26949954)
//!
//! The 0.17.0 re-target was written offline on the belief that every record
//! reaches this loader alone, in a one-record stream. The first launch
//! (2026-11-29) showed that is half the picture. **At boot the game still
//! parses the table whole through this same loader**: 14218 calls at about
//! 15.6 s, every one handed one stream over the whole table body (size
//! `0x103AE31`, the body file's size) with the cursor at the record's file
//! offset, the 26636972 shape. The guard of that day wanted cursor 0 and
//! size == entry.size, refused all 14218 (`stream unread 14218 ... patched
//! 0`) and the yields did nothing. [`stream_record`] now accepts either
//! shape and reads the record at `buffer + cursor` for `entry.size` bytes;
//! `[gimmick] first record stream read: ...` says which shape came first.
//! Seen in game on the second launch of 2026-11-29: `first record stream
//! read: whole table, cursor at the record's offset (idx 0, cursor 0x0,
//! stream size 0x103AE31, record size 0x21B)`, then `[stat] records seen
//! 14218, stream unread 0, headers unparsed 0, key mismatches 0, gather
//! records recognised 294, patched 294, scalars written 1212`. The
//! one-record arm has never been taken in game. The boot path is presumably the
//! second, whole-table accessor shape (`desert_core::gimmick`, "Getters,
//! accessors and slots"), which the scan does not walk; that is not proven.
//!
//! ## Records are loaded lazily and evicted (26949954, read off the code)
//!
//! By the getter's code, a record is parsed the first time the game asks for
//! it and destroyed 30 s
//! after its last access; the next access parses it again, through this hook
//! again. **Not yet observed for this table**: in the ~6 minutes of play
//! after the boot pass, on both launches of 2026-11-29, the loader was not
//! called once more (and on the second, every remembered record was still
//! loaded 94 s after boot), so how often a `gimmickinfo` record is evicted
//! and reloaded in practice is unmeasured; the `[stat]` counts settled at
//! the table's 14218 records and the 294 `collect` rows. Where it happens, the hook sees the same record
//! again with fresh vanilla bytes read from disk, and multiplies each load - an
//! evicted record comes back multiplied by whatever the ini says at that
//! moment, with nothing for [`reapply`] to do. `remember` is rewritten in
//! place with the same vanilla numbers on every load, and the per-record
//! `[gimmick] ... applied` line is logged only the first time a key is
//! patched (every load under `Debug=1`); the `[stat]` counters count loads,
//! so `gather records recognised` can grow past the `collect.rs` row count
//! over a session, which on 26636972 it never did.
//!
//! ## The stream layout is parsed, not assumed
//!
//! The stream is an object the accessor builds on its own stack just before
//! the loader call, and on 26361232 it grew two zeroed qwords in front of the
//! buffer pointer, moving all three fields by 0x10. With the old offsets
//! hard-coded the hook read a zero buffer and a zero size on every call, so
//! every record failed the size check and the whole half was silently inert
//! for that build, dump included. So the offsets are now read off the
//! accessor's own fill sequence at install time
//! (`desert_core::gimmick::AccessorSites::stream_fill`) and handed to
//! [`set_stream_layout`] before the hook goes in. If that parse fails, the
//! first call probes the known layouts against the live stream instead
//! ([`desert_core::gimmick::choose_layout`]: a non-null buffer, a size equal
//! to the record's entry, a cursor of 0), and if neither validates the hook
//! stays inert for the session and says so once. That probe still knows only
//! the one-record shape: if the fill parse ever fails and the first call is
//! a boot whole-table stream, it validates nothing.
//!
//! The guard on every call: the index is below the count, the entry holds no
//! object yet, the stream is one of the two shapes above (cursor 0 and size
//! == entry.size, or cursor == entry.file_offset and cursor + entry.size
//! inside the stream), and the header's key, once parsed, is the entry's
//! key. Each failure is a vanilla record and, the first time, one log line.
//!
//! ## Why the patch happens here and not once
//!
//! The stream buffer is a heap allocation made for one load: the whole table
//! body during the boot pass (through 26636972 it was freed roughly two
//! seconds after the last load), or one record's bytes on a lazy load.
//! Patching per record inside the hook is the only shape that stays correct
//! for both. It also means nothing is ever cached across calls.
//!
//! ## The live path
//!
//! A change to the ini reaches every record the game loads afterwards through
//! this hook, but not the records that are parsed right now: those keep the
//! multiplier they were loaded with until they are evicted, which for a node
//! the player keeps visiting may be never (and after the boot pass parses
//! the whole table, a later load of any record was not seen at all on
//! either launch so far). [`reapply`] is the answer for
//! those: the callback hands every gather record's vanilla blocks to
//! [`crate::gatherer::remember`] on the way past, whatever the ini says at the
//! time, and `reapply` (on the plugin's own thread, after a change) walks
//! those and rewrites the *parsed* objects that are loaded at that moment to
//! vanilla times the current multiplier; an entry with no object is simply
//! not loaded and is counted as such, not as a skip. That is the one place
//! this plugin writes into a game object rather than into bytes the game has
//! not read yet, so every step of it is checked against what was remembered
//! before anything is written, and the entry's object pointer and key are
//! read again right before each record's writes. The game's eviction sweep
//! runs on its own thread and frees an object whose expiry has passed, so a
//! (non-dry) pass first **pins** every candidate record
//! (`desert_core::manager::pin`: stamp the entry's expiry to never, wait
//! 50 ms, re-read the object pointer) and writes only into the objects that
//! are still in place afterwards; a record that went away meanwhile is
//! counted as evicted mid-pass. Seen in game 2026-11-29 on build 26949954
//! (`97 records rewritten, 197 unchanged, 0 not loaded, 0 skipped; 674
//! scalars written` for a Foraging change): the pin ran and all 294
//! candidates were still in place, but no eviction was observed that
//! session, so the pin has not yet had a sweep to hold against.
//!
//! ## The table dump
//!
//! `[Harvest] DumpTable=1` copies the whole table body out of the stream on
//! the first call, as it did through 26636972. The 0.17.0 re-target assumed
//! a 26949954 stream always holds one record and made the first call refuse
//! in that case (`dump::ONE_RECORD`), pointing at the game's own archive
//! (`just extract-tables`), which is byte-identical. Both launches of
//! 2026-11-29 showed the boot streams hold the whole table after all, so
//! [`first_call`], which decides "whole table" from `size != entry.size`,
//! takes the copy when the first call is a boot one and `DryRun=1` is set;
//! the refusal is left for a first call that is a one-record reload. That
//! has **not been tried in game on this build**, which is what the startup
//! `[ini] DumpTable=1 with DryRun=1: the table body is copied when the game
//! loads it at boot (not tried on this build; ...)` line and the setting's
//! help text say. The decision is
//! [`crate::gatherer::dump::dump_decision`], pure and tested natively; see
//! [`PENDING_DUMP`] for the hand-off.
//!
//! ## Thread safety
//!
//! The hook runs on whichever game thread loads records, and several threads
//! may be inside it at once for different indices. The counters, manager
//! pointer and remember table use atomics. Both settings and the one-time
//! pending dump use nonblocking reads or writes on the game thread.
//! Every write from the callback lands in the
//! heap-buffer bytes of the record this call was handed, through
//! `safe::write`. No game function is ever called, from the callback or from
//! [`reapply`].
//!
//! Every foreign read goes through `desert_core::safe`, so an unmapped page
//! is a `None` and a silent return, never a fault. A failure at any step
//! leaves the record vanilla; that is always the correct fallback.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use desert_core::collect::{self, Family};
use desert_core::gimmick::{self, Edit, HeaderShape, StreamLayout, StreamReading};
use desert_core::manager;
use desert_core::safe;

use crate::gatherer::config::LIVE;
use crate::gatherer::dump::{self, DumpDecision};
use crate::gatherer::remember;

// Re-exported so `crate::gatherer::hook::` names both the installer and the callback,
// the way the auto-loot half uses `crate::hook` (the core module) directly.
pub use desert_core::hook::{hex, install, Hook};

/// A single record can never be this big; anything larger means the manager
/// entry or the stream is not what we think it is, and we leave the record
/// alone.
pub const MAX_RECORD: usize = 4 * 1024 * 1024;

/// Ceiling on `Debug=1` lines for non-gather records. The table holds ~13,875
/// records, of which 275 are gather records; without a cap the log would be
/// tens of thousands of lines per session.
pub const DEBUG_CAP: u32 = 400;

/// How many blocks are spelled out in a per-record log line before it is
/// truncated. The largest gather record has a handful of output blocks.
const DETAIL_BLOCKS: usize = 8;

/// The record manager the loader was last called with. A process singleton
/// (one gimmickinfo table), stored on every call so [`reapply`] can find the
/// parsed records long after the load pass is over. 0 = the hook has never
/// fired, so there is nothing loaded to re-apply to.
static MANAGER: AtomicUsize = AtomicUsize::new(0);

/// Records the hook was entered for (gather and non-gather alike).
static RECORDS_SEEN: AtomicU64 = AtomicU64::new(0);
/// Records whose raw bytes could not be read out of the stream: no layout,
/// a failed read, a stream that is neither the one record its manager entry
/// describes (cursor 0, size the entry's) nor a whole table with the cursor
/// at the entry's file offset. Records already loaded
/// (the loader's own early-out) are not counted: nothing is wrong with those.
static STREAM_UNREAD: AtomicU64 = AtomicU64::new(0);
/// Records whose raw bytes were read.
static STREAM_READ: AtomicU64 = AtomicU64::new(0);
/// Records read whose header did not parse in the latched shape.
static HEADERS_UNPARSED: AtomicU64 = AtomicU64::new(0);
/// Records read whose header parsed.
static HEADERS_PARSED: AtomicU64 = AtomicU64::new(0);
/// Records whose key `collect` knows as a gather record.
static RECORDS_RECOGNISED: AtomicU64 = AtomicU64::new(0);
/// Records whose parsed header carries a different key than their manager
/// entry: the stream is not the record the game asked for.
static KEY_MISMATCHES: AtomicU64 = AtomicU64::new(0);
/// Gather records whose yields were multiplied (or, in `DryRun`, would have been).
static RECORDS_PATCHED: AtomicU64 = AtomicU64::new(0);
/// Individual u64 scalars written.
static EDITS_WRITTEN: AtomicU64 = AtomicU64::new(0);

/// The `first record stream read: ...` line, which names the shape of the
/// first stream that was read (one record, or whole table), once.
static STREAM_SHAPE_LOGGED: AtomicBool = AtomicBool::new(false);
/// The "stream is neither a one-record nor a whole-table one" complaint, once.
static CURSOR_MISMATCH_LOGGED: AtomicBool = AtomicBool::new(false);
/// The "record size does not make sense" complaint, once.
static BAD_END_LOGGED: AtomicBool = AtomicBool::new(false);
/// The "header key is not the entry's key" complaint, once.
static KEY_MISMATCH_LOGGED: AtomicBool = AtomicBool::new(false);
/// One line with the raw manager/stream values the first time the hook fires,
/// so a log from a new build shows whether the layout still holds.
static FIRST_CALL_LOGGED: AtomicBool = AtomicBool::new(false);
/// Non-gather `Debug` lines emitted so far.
static DEBUG_LINES: AtomicU32 = AtomicU32::new(0);
/// The "no record stream read" warning, once.
static NO_STREAM_WARNED: AtomicBool = AtomicBool::new(false);
/// The "no record header parsed" warning, once.
static NO_HEADER_WARNED: AtomicBool = AtomicBool::new(false);
/// Records seen before the hook checks its own silent paths without waiting
/// for the plugin thread's `[stat]` line.
const SILENT_CHECK_AT: u64 = 1000;

/// The record header shape this table uses, latched from the first record
/// whose header validates as exactly one shape
/// ([`gimmick::detect_header_shape`]), then held to for every other record:
/// one table has one shape, and a record that fails it is counted, not
/// re-detected. Unset until a record has validated.
static HEADER_SHAPE: OnceLock<HeaderShape> = OnceLock::new();

/// Where the stream object keeps the buffer, size and cursor on this build.
/// Set by [`set_stream_layout`] before the hook is installed, or by the
/// first-call probe; unset means every call returns without touching
/// anything. A `OnceLock` because it is written once and then only read, and
/// its `get` is a plain atomic load on the game threads that read it.
static STREAM: OnceLock<StreamLayout> = OnceLock::new();

/// The table body the first call copied under `DumpTable=1`, waiting for the
/// plugin's own thread to write it out ([`take_pending_dump`], polled from
/// `entry.rs`'s ~1 s reload tick). The file write cannot happen here: 22 MB
/// of disk IO on a game thread in the middle of the loading screen is exactly
/// the stall this hook is built never to cause.
///
/// **Why a `Mutex` here, when the rule in this file is no locks on a game
/// thread.** The rule exists because a lock a game thread can *wait on* turns
/// the plugin thread's scheduling into a hitch in the game, and a lock taken
/// per record would be contended by the several threads loading records at
/// once. Neither applies to this one:
///
/// - the hook touches it **at most once per process**: only from the
///   [`first_call`], which `FIRST_CALL_LOGGED` lets
///   exactly one call into, and only when a dump was decided on;
/// - both sides take it with **`try_lock`** only, so neither ever waits. If
///   the plugin thread happened to be holding it in that instant - an empty
///   check that lasts nanoseconds, once a second - the hook drops the copy and
///   logs it rather than blocking, and the cost is one launch without a file;
/// - there is nothing to be lock-free *about*: a hand-off of one `Vec` from
///   one producer to one consumer, once. An atomic pointer would need a
///   `Box::into_raw` and a matching `from_raw` on the other thread for no gain.
///
/// The log line the hook writes a moment earlier already takes the log's own
/// `Mutex`, so this is not the first lock a game thread sees in this file; it
/// is the only one this file adds.
static PENDING_DUMP: Mutex<Option<Vec<u8>>> = Mutex::new(None);

/// The dumped table body, if the hook has copied one the plugin thread has not
/// collected yet. Never blocks: `None` both when there is nothing and in the
/// one instant the hook might be storing into the slot, which the next tick
/// picks up instead.
pub fn take_pending_dump() -> Option<Vec<u8>> {
    PENDING_DUMP.try_lock().ok()?.take()
}

/// `DumpTable=1`: copy the whole table body out of the stream buffer and park
/// it in [`PENDING_DUMP`]. Called once, from [`first_call`], on a game
/// thread.
///
/// Reads the live `DumpTable` and `DryRun` rather than the startup ones: the
/// ini can change in the ~9 s between launch and the first load, and what
/// matters is whether the hook is writing *now*. That is also why the
/// "ignored: needs DryRun=1" line is logged again here although the startup
/// summary already said it - this one is the decision actually taken, printed
/// beside the `first call` line whose size it was taken for.
///
/// Only the first call copies. Under `DryRun=1` every call leaves the buffer
/// vanilla, so any call's copy would do, but the first is the one moment the
/// buffer is certain to hold the table the game has just read, and taking the
/// copy there keeps `DumpTable` off the per-record path entirely: after the
/// first call nothing here is so much as loaded.
fn take_dump(buf: usize, size: usize, whole_table: bool) {
    let Some(cfg) = LIVE.try_load() else { return };
    match dump::dump_decision(cfg.dump_table, cfg.dry_run, size, whole_table) {
        DumpDecision::Skip => {}
        DumpDecision::Refuse(why) => crate::log!("[dump] {why}"),
        DumpDecision::Take => {
            // `try_reserve_exact` rather than `vec![0; size]`: an allocation
            // failure there is an abort (panic = "abort"), on a game thread,
            // for a diagnostic. Here it is a log line.
            let mut bytes = Vec::new();
            if bytes.try_reserve_exact(size).is_err() {
                crate::log!("[dump] table NOT dumped: could not allocate {size} bytes");
                return;
            }
            bytes.resize(size, 0);
            if !safe::read_into(buf, &mut bytes) {
                crate::log!(
                    "[dump] table NOT dumped: the guarded read of 0x{size:X} bytes at 0x{buf:X} failed"
                );
                return;
            }
            match PENDING_DUMP.try_lock() {
                Ok(mut slot) => *slot = Some(bytes),
                Err(_) => crate::log!(
                    "[dump] table NOT dumped: the hand-off to the plugin thread was busy; \
                     try again next launch"
                ),
            }
        }
    }
}

/// A best-effort set of record keys, for "say this once per key". A fixed
/// table of atomics rather than a `Mutex<HashSet>`: the callback must not take
/// a lock a game thread could contend on, and 294 gather records fit
/// comfortably.
const WARN_SLOTS: usize = 512;
struct KeySet([AtomicU32; WARN_SLOTS]);

impl KeySet {
    const fn new() -> Self {
        KeySet([const { AtomicU32::new(0) }; WARN_SLOTS])
    }

    /// True the first time this key is passed. A full table simply stops
    /// reporting rather than growing or blocking.
    fn first(&self, key: u32) -> bool {
        if key == 0 {
            return false;
        }
        let start = (key as usize) % WARN_SLOTS;
        for i in 0..WARN_SLOTS {
            // `(start + i) % WARN_SLOTS` is always in range; a miss simply
            // moves on to the next probe, which is what the loop does anyway.
            let Some(slot) = self.0.get((start + i) % WARN_SLOTS) else { continue };
            match slot.compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return true,
                Err(v) if v == key => return false,
                Err(_) => continue,
            }
        }
        false
    }
}

/// Keys already warned about for a name mismatch.
static NAME_WARNED: KeySet = KeySet::new();
/// Keys whose patch line has been logged: since 26949954 every eviction is a
/// reload through the hook, so the line is logged once per key, not per load.
static PATCH_LOGGED: KeySet = KeySet::new();

/// `(records seen, gather records patched, scalars written)`.
pub fn counters() -> Counters {
    let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
    Counters {
        seen: r(&RECORDS_SEEN),
        stream_unread: r(&STREAM_UNREAD),
        stream_read: r(&STREAM_READ),
        headers_unparsed: r(&HEADERS_UNPARSED),
        headers_parsed: r(&HEADERS_PARSED),
        recognised: r(&RECORDS_RECOGNISED),
        patched: r(&RECORDS_PATCHED),
        written: r(&EDITS_WRITTEN),
        key_mismatches: r(&KEY_MISMATCHES),
    }
}

/// Everything the hook counted, for the `[stat]` line. `stream_read` and
/// `headers_parsed` are not printed; they are what [`check_silent_paths`]
/// tests against zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    pub seen: u64,
    pub stream_unread: u64,
    pub stream_read: u64,
    pub headers_unparsed: u64,
    pub headers_parsed: u64,
    pub recognised: u64,
    pub patched: u64,
    pub written: u64,
    pub key_mismatches: u64,
}

impl Counters {
    /// The `[stat]` line's body.
    pub fn line(&self) -> String {
        format!(
            "records seen {}, stream unread {}, headers unparsed {}, key mismatches {}, gather records \
             recognised {}, patched {}, scalars written {}",
            self.seen,
            self.stream_unread,
            self.headers_unparsed,
            self.key_mismatches,
            self.recognised,
            self.patched,
            self.written
        )
    }
}

/// Say once, loudly, when a whole silent path has eaten every record: no
/// stream read at all, or streams read and not one header parsed. Each of
/// those is a format change that leaves yields vanilla and, before this, said
/// nothing (two of them on 26361232 alone). Called by the plugin thread with
/// every `[stat]` line and by the hook itself once [`SILENT_CHECK_AT`] records
/// have gone past.
pub fn check_silent_paths() {
    let c = counters();
    if c.seen == 0 {
        return;
    }
    if c.stream_read == 0 && c.stream_unread > 0 && !NO_STREAM_WARNED.swap(true, Ordering::Relaxed) {
        crate::log!(
            "[gimmick] WARN no record stream read in {} records: the stream layout changed; yields stay vanilla",
            c.seen
        );
    }
    if c.stream_read > 0 && c.headers_parsed == 0 && !NO_HEADER_WARNED.swap(true, Ordering::Relaxed) {
        crate::log!(
            "[gimmick] WARN no record header parsed in {} records: the record format changed; yields stay vanilla",
            c.seen
        );
    }
}

/// The header of `bytes` in the latched shape, latching (and logging) it from
/// the first record that validates as exactly one shape.
fn record_header(bytes: &[u8]) -> Option<gimmick::RecordHeader> {
    if let Some(&shape) = HEADER_SHAPE.get() {
        return gimmick::parse_header_as(bytes, shape);
    }
    let h = gimmick::parse_header(bytes)?;
    if HEADER_SHAPE.set(h.shape).is_ok() {
        let what = match h.shape {
            HeaderShape::KeyOnly => "key and index first, no name (26949954 shape)",
            HeaderShape::NameFirst => "name first, key after it (26361232 shape)",
            HeaderShape::KeyFirst => "key first (25477059 shape)",
        };
        crate::log!("[gimmick] record header: {what}");
    }
    // Another thread may have latched first; hold this record to that shape.
    match HEADER_SHAPE.get() {
        Some(&s) if s != h.shape => gimmick::parse_header_as(bytes, s),
        _ => Some(h),
    }
}

/// The name `desert_core::collect` has on file for a key.
fn table_name(key: u32) -> Option<&'static str> {
    collect::COLLECT_RECORDS.iter().find(|(k, _, _, _)| *k == key).map(|(_, n, _, _)| *n)
}

/// `"3->6/5->10, 1->2/2->4"`: one `min->min/max->max` group per output block.
/// `multiply` emits the two scalars of a block adjacent and in offset order,
/// so pairing consecutive edits reconstructs the blocks.
fn describe(edits: &[Edit]) -> String {
    let mut out = String::new();
    for (n, pair) in edits.chunks(2).enumerate() {
        if n == DETAIL_BLOCKS {
            out.push_str(&format!(", +{} more", edits.chunks(2).count() - DETAIL_BLOCKS));
            break;
        }
        if n > 0 {
            out.push_str(", ");
        }
        match pair {
            [lo, hi] => out.push_str(&format!("{}->{}/{}->{}", lo.old, lo.new, hi.old, hi.new)),
            [only] => out.push_str(&format!("{}->{}", only.old, only.new)),
            _ => {}
        }
    }
    out
}

/// Hand the hook the stream layout parsed from the accessor's fill sequence.
/// Called once, before the hook is installed; `false` if a layout was already
/// set (which nothing does, so it would be a second install).
pub fn set_stream_layout(l: StreamLayout) -> bool {
    STREAM.set(l).is_ok()
}

/// `buffer +0x20 size +0x28 cursor +0x2c`, the way every log line names a
/// layout.
pub fn describe_layout(l: &StreamLayout) -> String {
    format!("buffer +0x{:x} size +0x{:x} cursor +0x{:x}", l.buf, l.size, l.cursor)
}

/// The first call's one-off work, on whichever game thread got there first:
/// settle the stream layout if install time could not (the probe), print the
/// raw values a log from a new build is read for, and say what became of the
/// table dump.
///
/// The probe is here because only a live stream can validate a layout, and
/// here only, so exactly one thread runs it; every other call returns without
/// touching anything until [`STREAM`] is set, and for good once the probe has
/// failed.
fn first_call(mgr: usize, count: usize, idx: usize, stream: usize) {
    let entry = manager::view_of(mgr).and_then(|(_, entries)| manager::entry(entries, idx));
    let layout = match STREAM.get() {
        Some(l) => Some(*l),
        None => probe_layout(stream, entry),
    };
    let (key, offset, esize) = entry.map_or((0, 0, 0), |e| (e.key, e.file_offset, e.size));
    let Some(l) = layout else {
        crate::log!(
            "[gimmick] first call: mgr=0x{mgr:X} count={count} idx={idx} stream=0x{stream:X} \
             stream layout unknown entry[idx] key={key} offset=0x{offset:X} size=0x{esize:X}"
        );
        return;
    };
    let buf = safe::read_ptr(stream + l.buf as usize).unwrap_or(0);
    let size = safe::read::<u32>(stream + l.size as usize).unwrap_or(0);
    let cursor = safe::read::<u32>(stream + l.cursor as usize).unwrap_or(0);
    crate::log!(
        "[gimmick] first call: mgr=0x{mgr:X} count={count} idx={idx} stream=0x{stream:X} \
         buf=0x{buf:X} size=0x{size:X} cursor=0x{cursor:X} entry[idx] key={key} offset=0x{offset:X} \
         size=0x{esize:X} ({})",
        describe_layout(&l)
    );
    // A stream whose size is the record's own is one record, not the table.
    // On the first 26949954 launch the first call was a boot whole-table
    // stream (size 0x103AE31 against an entry of 0x21B), so this is `true`
    // there and the dump is decided as it was through 26636972.
    take_dump(buf, size as usize, size != esize || esize == 0);
}

/// Try every known layout against the live stream and keep the one that
/// validates; see [`gimmick::choose_layout`]. Logs which won and why, or that
/// none did, once (it is only reached from [`first_call`]).
fn probe_layout(stream: usize, entry: Option<manager::Entry>) -> Option<StreamLayout> {
    let readings = StreamLayout::KNOWN.map(|l| StreamReading {
        layout: l,
        buf: safe::read_ptr(stream + l.buf as usize),
        size: safe::read::<u32>(stream + l.size as usize),
        cursor: safe::read::<u32>(stream + l.cursor as usize),
    });
    let chosen = match entry {
        Some(e) => gimmick::choose_layout(&readings, e.size),
        None => Err("the manager entry for this record is unreadable".to_string()),
    };
    match chosen {
        Ok((l, why)) => {
            // The only writer left: install time did not set one, or this
            // would not be running.
            let _ = STREAM.set(l);
            crate::log!("[gimmick] stream layout: {} (probed on the first call: {why})", describe_layout(&l));
            Some(l)
        }
        Err(why) => {
            crate::log!(
                "[gimmick] stream layout unknown on this build: not patching anything and not \
                 dumping ({why})"
            );
            None
        }
    }
}

/// Read the record's raw bytes out of the stream buffer, with its manager
/// entry's key.
///
/// Returns `None` for every reason the record must be left alone: no stream
/// layout, a read that failed, an index out of range, a record already loaded,
/// or a stream that is neither of the two shapes [`stream_record`] reads.
fn record_bytes(mgr: usize, idx: usize, stream: usize) -> Option<(usize, Vec<u8>, u32)> {
    // The count comes first and alone, *before* the first-call diagnostic
    // below; the entries array is read after it. Every address is
    // `desert_core::manager`'s: this file computes none.
    let unread = || {
        STREAM_UNREAD.fetch_add(1, Ordering::Relaxed);
        None
    };
    let Some(count) = manager::count(mgr) else { return unread() };
    let count = count as usize;
    if !FIRST_CALL_LOGGED.swap(true, Ordering::Relaxed) {
        first_call(mgr, count, idx, stream);
    }
    // Unset while the first call is still probing on another thread, and for
    // the whole session when no layout validated: either way, touch nothing.
    let Some(&layout) = STREAM.get() else { return unread() };
    if idx >= count {
        return unread();
    }
    let Some((_, entries)) = manager::view_of(mgr) else { return unread() };
    let Some(entry) = manager::entry(entries, idx) else { return unread() };
    // The accessor only reaches the loader when the entry's object is null.
    // If it is not, the game will not parse anything and a patch would be
    // pointless. Not a failure, so not counted.
    if entry.object != 0 {
        return None;
    }
    match stream_record(idx, entry, stream, layout) {
        Some((at, bytes)) => {
            STREAM_READ.fetch_add(1, Ordering::Relaxed);
            Some((at, bytes, entry.key))
        }
        None => unread(),
    }
}

/// The record's bytes out of the stream buffer at `layout`, checked against
/// its manager entry. Either the buffer is that one record (cursor 0, the
/// stream's size the entry's size) or it is the whole table body with the
/// cursor at the entry's file offset and the record inside the stream; the
/// record is the `entry.size` bytes at `buffer + cursor` in both. `None`
/// (counted as unread by the caller) on any doubt. Until the same-day fix of
/// 2026-11-29 only the first shape was accepted, and the boot pass of the
/// first launch was refused whole; the second launch read all 14218 records
/// through the whole-table arm.
fn stream_record(idx: usize, entry: manager::Entry, stream: usize, layout: StreamLayout) -> Option<(usize, Vec<u8>)> {
    let buf = safe::read_ptr(stream + layout.buf as usize)?;
    let size = safe::read::<u32>(stream + layout.size as usize)?;
    let cursor = safe::read::<u32>(stream + layout.cursor as usize)?;
    // Two stream shapes reach the loader on 26949954. Seen in game: at boot
    // the game parses each table whole, out of one stream over the table
    // body with the cursor at the record's file offset. Read off the lazy
    // accessor's code and not yet seen in game: a load on demand (first
    // access, or after an eviction) gets a stream holding that one record,
    // cursor 0.
    let one_record = cursor == 0 && size == entry.size;
    let whole_table = cursor == entry.file_offset && u64::from(cursor) + u64::from(entry.size) <= u64::from(size);
    if !one_record && !whole_table {
        if !CURSOR_MISMATCH_LOGGED.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[gimmick] idx {idx}: stream cursor 0x{cursor:X} size 0x{size:X} is neither a one-record \
                 stream (cursor 0, size 0x{:X}) nor a whole-table one (cursor at entry[idx].offset \
                 0x{:X}); not patching anything (logged once)",
                entry.size, entry.file_offset
            );
        }
        return None;
    }
    if !STREAM_SHAPE_LOGGED.swap(true, Ordering::Relaxed) {
        crate::log!(
            "[gimmick] first record stream read: {} (idx {idx}, cursor 0x{cursor:X}, stream size 0x{size:X}, \
             record size 0x{:X})",
            if one_record { "one record per load" } else { "whole table, cursor at the record's offset" },
            entry.size
        );
    }
    let buf = if buf == 0 { 0 } else { buf.checked_add(cursor as usize)? };
    let size = entry.size as usize;
    if size == 0 || size > MAX_RECORD || buf == 0 {
        if !BAD_END_LOGGED.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[gimmick] idx {idx}: record size 0x{size:X} at 0x{buf:X} not in (0, 0x{MAX_RECORD:X}]; \
                 not patching this record (logged once)"
            );
        }
        return None;
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).ok()?;
    bytes.resize(size, 0);
    if !safe::read_into(buf, &mut bytes) {
        return None;
    }
    Some((buf, bytes))
}

/// Installed on `FUN_140385cd0`. Runs before the deserializer, on a game thread.
///
/// # Safety
/// Called from the trampoline stub with the hooked function's first four
/// integer arguments. It only reads through `safe` and only writes into the
/// stream buffer bytes of the record it was handed.
pub unsafe extern "system" fn on_record_load(mgr: usize, status: usize, idx: usize, stream: usize) {
    // `status` is the loader's out-parameter; we neither read nor touch it.
    let _ = status;
    // r8w: the upper bits are whatever was in r8, exactly as the game masks it.
    let idx = idx & 0xFFFF;
    if RECORDS_SEEN.fetch_add(1, Ordering::Relaxed) + 1 == SILENT_CHECK_AT {
        check_silent_paths();
    }
    // The manager is a process singleton and this is the only place its
    // address is ever seen. `reapply` needs it after the load pass is over.
    MANAGER.store(mgr, Ordering::Relaxed);

    let Some((at, bytes, entry_key)) = record_bytes(mgr, idx, stream) else { return };
    let Some(header) = record_header(&bytes) else {
        HEADERS_UNPARSED.fetch_add(1, Ordering::Relaxed);
        return;
    };
    HEADERS_PARSED.fetch_add(1, Ordering::Relaxed);
    // The cheap identity check the key-first prefix allows, in either stream
    // shape: the record read is the one the game asked for.
    if header.key != entry_key {
        KEY_MISMATCHES.fetch_add(1, Ordering::Relaxed);
        if !KEY_MISMATCH_LOGGED.swap(true, Ordering::Relaxed) {
            crate::log!(
                "[gimmick] idx {idx}: record key {} != entry[idx] key {entry_key}; not patching it \
                 (logged once)",
                header.key
            );
        }
        return;
    }
    // The record carries no name since 26949954; the collect table's is the
    // one every line names it by.
    let name = if header.name.is_empty() { table_name(header.key).unwrap_or("?") } else { header.name.as_str() };

    let Some(family) = collect::family_by_key(header.key) else {
        if LIVE.try_load().is_some_and(|c| c.debug) && DEBUG_LINES.fetch_add(1, Ordering::Relaxed) < DEBUG_CAP {
            crate::log!("[gimmick] idx {idx} key {}: not a gather record", header.key);
        }
        return;
    };
    RECORDS_RECOGNISED.fetch_add(1, Ordering::Relaxed);

    // A key whose name moved means the table was regenerated under us. Worth
    // knowing, but the key is what identifies the record, so carry on.
    if let Some(expected) = table_name(header.key).filter(|_| !header.name.is_empty()) {
        if !expected.eq_ignore_ascii_case(&header.name) && NAME_WARNED.first(header.key) {
            crate::log!(
                "[gimmick] key {}: collect table says {expected:?}, the game says {:?}; continuing",
                header.key, header.name
            );
        }
    }

    // Before any gate, and for every gather record: these bytes are the only
    // place the vanilla yields exist, and `reapply` cannot scale a number it
    // never saw. That holds even at `Enabled=0` and 1x - both of those can be
    // turned up later, and this is the only chance to record what to turn up
    // from. Every reload of an evicted record lands here again with the same
    // vanilla bytes, and `remember` rewrites its one slot in place.
    let blocks = gimmick::output_blocks(&bytes);
    if !remember::remember(header.key, idx as u16, &blocks) { return; }

    // `Enabled=0` writes nothing. The reads above already happened; they cost
    // one guarded copy of a record and are what keeps a later `Enabled=1` (or
    // a raised multiplier) able to do anything at all. Installing the hook
    // later is not an option either: the loader prologue can only be patched
    // before the table starts loading, so `LiveConfig::enabled` is the only
    // thing deciding whether this writes.
    let Some(cfg) = LIVE.try_load() else { return };
    if !cfg.enabled {
        return;
    }

    let mult = cfg.multiplier(family);
    if mult <= 1 {
        return;
    }

    let edits = gimmick::edits_for_blocks(&blocks, mult);
    if edits.is_empty() {
        if PATCH_LOGGED.first(header.key) {
            crate::log!("[gimmick] {name} (key {}, {family:?}) x{mult}: no output lists", header.key);
        }
        return;
    }
    let blocks = edits.len().div_ceil(2);

    // Once per key, or every load under `Debug=1`: an evicted record is
    // reloaded through here every time the game wants it again.
    let say = PATCH_LOGGED.first(header.key) || cfg.debug;
    if cfg.dry_run {
        RECORDS_PATCHED.fetch_add(1, Ordering::Relaxed);
        if say {
            let detail = describe(&edits);
            crate::log!(
                "[dry] {name} key={} {family:?} x{mult} blocks={blocks} would write {}: {detail}",
                header.key,
                edits.len()
            );
        }
        return;
    }

    let mut applied = 0usize;
    let mut written = 0u64;
    for [min, max] in edits.as_chunks::<2>().0 {
        let (Some(lo), Some(hi)) = (at.checked_add(min.offset), at.checked_add(max.offset)) else { break };
        // SAFETY: the loader owns this stream. Both fields came from the same bounded block.
        let result = unsafe {
            safe::write_range((lo, hi), (min.old, max.old), (min.new, max.new), || true)
        };
        if result != desert_core::range::Outcome::Complete {
            crate::log!("[gimmick] key={} range at +{}: {result:?}", header.key, min.offset);
            break;
        }
        written += u64::from(min.new != min.old) + u64::from(max.new != max.old);
        applied += 2;
    }
    if applied == edits.len() {
        RECORDS_PATCHED.fetch_add(1, Ordering::Relaxed);
    }
    EDITS_WRITTEN.fetch_add(written, Ordering::Relaxed);
    if say || applied != edits.len() {
        let detail = describe(&edits);
        crate::log!(
            "[gimmick] {name} key={} {family:?} x{mult} blocks={blocks} applied {applied}/{}: {detail}",
            header.key,
            edits.len()
        );
    }
}

// ---------------------------------------------------------------------------
// The live path: re-apply the current multipliers to the already parsed records
// ---------------------------------------------------------------------------

/// Where the yields lived in a *parsed* record through 25477059
/// (`gimmick::ParsedLayout::OLD`), as opposed to the raw bytes the callback
/// edits. Established by decompile and disassembly of build 25116796 and
/// written up in `docs/reference-internals.md` section 16. Since 26361232 the
/// layout a pass uses is the probed one ([`parsed_layout`]), which tries this
/// one first.
///
/// ```text
/// mgr+0x08    u32   record_count            (mgr+0x28 on 26636972, +0x20 since 26949954)
/// mgr+0x58    ptr   array of record pointers (entries+idx*24+8 on 26636972,
///                   entries+idx*48+0x20 since 26949954)
/// rec+0x08    u32   key, the same one the raw record header carries
/// rec+0x278   ptr   output list data: entries of 16 bytes
/// rec+0x280   u32   entry count
/// entry+0x00  ptr   block object (0x70 bytes), null when the disk flag was 0
/// entry+0x08  u32   unnamed (raw block +64); ZERO on gather records
/// block+0x0C  u32   DropInfoData._dropTagNameHash (raw block +22); the
///                   collect-drop-rate tag, nonzero on every gather block
/// block+0x20  u64   MIN   (raw block +42)
/// block+0x28  u64   MAX   (raw block +50)
/// block+0x68  u32   item id (raw block +1, echoed at +60)
/// ```
///
/// `rec+0x288` holds one further optional block of the same type with no
/// count. The raw scanner has never touched it, so neither does this: the two
/// paths must produce the same yields or a session's numbers would depend on
/// when the ini was last edited.
// The manager itself is not here: the count and the entries are
// `desert_core::manager`'s (`view_of`, `slot`, `file_offset`), which
// `desert_dispatch` and the looter read their managers through as well. One
// definition, so a stride cannot be right in one subsystem and wrong in the
// other - which is what made the 26636972 move one file.
//
// The rest of the table above was `mod parsed`'s constants through 0.10.0 and
// is `gimmick::ParsedLayout::OLD` now. Two notes from it stay true:
//
// - the entry's key field (`entry+0x08` with 16-byte entries) is zero on
//   every gather record, measured over all 896 output blocks in the clean
//   body (build 25246367), so it identifies nothing and is checked against zero, never against
//   an item id. The 142 blocks that carry a nonzero value there are chests,
//   dig sites and dungeon loot (`docs/reference-internals.md` section 16);
// - the block's item id was corrected on 2026-09-12 from `0x6C`, always zero,
//   to `0x68`: the block parser takes eight bytes from disk `+1` into
//   `block+0x68`, so the low dword is the item id and the high one is disk
//   `+5`, a pad.
//
// On 26361232 the key is no longer at `+0x08` on any remembered record, so the
// layout is probed once per session by [`parsed_layout`]; on 26949954 it is at
// `+0x08` again and the block's scalars moved (`gimmick::ParsedLayout::LAZY`,
// derived offline, confirmed in game 2026-11-29).
///
/// The parsed record layout this session's re-apply passes use, probed on the
/// first pass that has a manager and loaded remembered records.
static PARSED: OnceLock<gimmick::ParsedLayout> = OnceLock::new();
/// The probe ran and did not converge: no re-apply this session.
static PARSED_FAILED: AtomicBool = AtomicBool::new(false);
/// Keys the `Debug=1` dump of the first pass prints: the well, plus the first
/// other remembered record.
const DUMP_KEY: u32 = 1_001_081;
/// Bytes of a parsed object the `Debug=1` dump prints.
const DUMP_OBJ: usize = 0x300;
/// Bytes of an entry and of its block the dump prints.
const DUMP_BLOCK: usize = 0x80;

/// A guarded read of `len` bytes at `addr`, for the probe.
fn read_bytes(addr: usize, len: usize) -> Option<Vec<u8>> {
    if !plausible(addr) {
        return None;
    }
    let mut v = Vec::new();
    v.try_reserve_exact(len).ok()?;
    v.resize(len, 0);
    safe::read_into(addr, &mut v).then_some(v)
}

/// `bytes` as `[live] [<what>] +0x..` lines, 16 bytes each.
fn hex_lines(what: &str, bytes: &[u8]) {
    for (i, row) in bytes.chunks(16).enumerate() {
        crate::log!("[live] [{what}] +0x{:03x}  {}", i * 16, hex(row));
    }
}

/// The `Debug=1` dump: the well and one more remembered record's object, and
/// their first list entry and its block. With a layout the list is the
/// layout's. Without one (the probe failed) the pointer chain to the first
/// remembered block's item id is searched for instead
/// ([`gimmick::find_item_paths`]) and every path printed, with the windows
/// along the first one: that path is the layout, offsets included, which is
/// what an object dump alone could not show on 26361232. What a layout is
/// read off when the probe fails.
fn dump_objects(samples: &[gimmick::ParsedSample], layout: Option<&gimmick::ParsedLayout>) {
    let well = samples.iter().find(|s| s.key == DUMP_KEY);
    let other = samples.iter().find(|s| s.key != DUMP_KEY);
    for s in well.into_iter().chain(other) {
        crate::log!(
            "[live] [obj] key {} ({}) at 0x{:X}, {} remembered block(s) {:?}",
            s.key,
            table_name(s.key).unwrap_or("?"),
            s.obj,
            s.blocks.len(),
            s.blocks
        );
        match read_bytes(s.obj, DUMP_OBJ) {
            Some(b) => hex_lines("obj", &b),
            None => crate::log!("[live] [obj] unreadable"),
        }
        let Some(l) = layout else {
            find_and_dump(s);
            continue;
        };
        let entry = list_of(s.obj, l).map(|(_, p)| p).filter(|&p| plausible(p));
        let Some(entry) = entry else {
            crate::log!("[live] [entry] no plausible list under {}", l.describe());
            continue;
        };
        if let Some(b) = read_bytes(entry, DUMP_BLOCK) {
            hex_lines("entry", &b);
        }
        let block = safe::read::<usize>(entry).filter(|&p| plausible(p));
        if let Some(b) = block.and_then(|p| read_bytes(p, DUMP_BLOCK)) {
            hex_lines("block", &b);
        }
    }
}

/// `(entry count, entries pointer)` of the record object at `obj` under
/// `l`: read from the object itself for an inline list header, or from the
/// header the object points at (`ParsedLayout::head`, 26361232). `None` when a
/// read fails or the header pointer is not plausible; the entries pointer is
/// handed back raw, null included, for the caller's own checks.
fn list_of(obj: usize, l: &gimmick::ParsedLayout) -> Option<(u32, usize)> {
    let base = match l.head {
        None => obj,
        Some(h) => safe::read::<usize>(obj + h).filter(|&p| plausible(p))?,
    };
    Some((safe::read::<u32>(base + l.count)?, safe::read::<usize>(base + l.list)?))
}

/// Depth, window and hit bounds of the `Debug=1` item search.
const FIND_DEPTH: usize = 3;
const FIND_NODES: usize = 4000;
const FIND_HITS: usize = 8;

/// Search from `s`'s object for its first remembered block's item id and log
/// every pointer path that reaches it, then the windows the first path
/// passes through (the last two: the entry and the block).
fn find_and_dump(s: &gimmick::ParsedSample) {
    let Some(&(item, min, max)) = s.blocks.first() else { return };
    let paths = gimmick::find_item_paths(s.obj, item, read_bytes, FIND_DEPTH, FIND_NODES, FIND_HITS);
    if paths.is_empty() {
        crate::log!(
            "[live] [find] key {} item {item}: not reachable within {FIND_DEPTH} pointers ({FIND_NODES} windows)",
            s.key
        );
        return;
    }
    for p in &paths {
        let mut text = String::from("obj");
        for (i, o) in p.iter().enumerate() {
            text.push_str(&format!("{}+0x{o:x}", if i == 0 { "" } else { " -> " }));
        }
        crate::log!("[live] [find] key {} item {item} (vanilla {min}..{max}): {text}", s.key);
    }
    // Walk the first path, keeping the windows it passes through.
    let Some(first) = paths.first() else { return };
    let mut addr = s.obj;
    let mut trail = vec![addr];
    for &o in first.iter().take(first.len().saturating_sub(1)) {
        let Some(next) = safe::read::<usize>(addr + o).filter(|&p| plausible(p)) else { return };
        addr = next;
        trail.push(addr);
    }
    let n = trail.len();
    for (i, &a) in trail.iter().enumerate().skip(1) {
        let what = if i + 1 == n { "block" } else { "entry" };
        crate::log!("[live] [{what}] at 0x{a:X}");
        if let Some(b) = read_bytes(a, DUMP_BLOCK) {
            hex_lines(what, &b);
        }
    }
}

/// The parsed layout for this pass: the latched one, or the probe's answer on
/// the first pass with loaded remembered records (logged once, either way).
/// `None` once the probe has failed: the pass is skipped, and the load path
/// still multiplies every record the game loads later.
fn parsed_layout(entries: usize, count: usize, debug: bool) -> Option<gimmick::ParsedLayout> {
    if let Some(&l) = PARSED.get() {
        return Some(l);
    }
    if PARSED_FAILED.load(Ordering::Relaxed) {
        return None;
    }
    let samples: Vec<gimmick::ParsedSample> = remember::snapshot()
        .into_iter()
        .filter(|r| (r.idx as usize) < count)
        .filter_map(|r| match manager::slot(entries, r.idx as usize) {
            manager::Slot::Loaded(obj) => Some(gimmick::ParsedSample { key: r.key, obj, blocks: r.blocks }),
            _ => None,
        })
        .collect();
    if samples.is_empty() {
        // Nothing loaded to probe against yet; the pass has nothing to do
        // either, so the old layout costs nothing and nothing is latched.
        return Some(gimmick::ParsedLayout::OLD);
    }
    match gimmick::probe_parsed_layout(&samples, read_bytes) {
        Ok(l) => {
            crate::log!(
                "[live] parsed layout: {} (probed against {} remembered records)",
                l.describe(),
                samples.len()
            );
            if debug {
                dump_objects(&samples, Some(&l));
            }
            Some(*PARSED.get_or_init(|| l))
        }
        Err(why) => {
            PARSED_FAILED.store(true, Ordering::Relaxed);
            crate::log!(
                "[live] WARN parsed layout not found ({why}); sliders have no effect until the next \
                 load, the hook still multiplies at load"
            );
            if debug {
                dump_objects(&samples, None);
            }
            None
        }
    }
}

/// What one [`reapply`] pass did, for the single summary line its caller logs.
///
/// The skip counters are the point of the struct: every one of them is a place
/// where the parsed layout above stopped matching what we remembered, which is
/// the first thing a game update breaks. A pass that skips nothing prints one
/// line; a pass that skips anything prints the reasons too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// False when the hook has never fired, so nothing is loaded yet.
    pub manager_known: bool,
    /// True when the manager itself would not read: the pointer is stale or
    /// the layout moved, and nothing at all was attempted.
    pub manager_unreadable: bool,
    /// True when the parsed-layout probe did not converge this session:
    /// nothing was attempted.
    pub layout_unknown: bool,
    /// Remembered records walked.
    pub visited: usize,
    /// Records at least one scalar was written for (would have been, in DryRun).
    pub rewritten: usize,
    /// Records already carrying exactly the wanted numbers.
    pub unchanged: usize,
    /// Remembered records not loaded right now (evicted, or not asked for
    /// yet): not a skip, the hook multiplies them at their next load.
    pub not_loaded: usize,
    /// Records nothing was attempted on; the sum of the five reasons below.
    pub skipped: usize,
    /// `u64` yields written (would have been, in DryRun).
    pub scalars: usize,
    /// Blocks skipped inside records that were otherwise fine.
    pub blocks_skipped: usize,

    /// The remembered index is past the manager's record count.
    pub skip_index: usize,
    /// Unused since 26949954, where a null slot is [`Self::not_loaded`]; kept
    /// so the warning's reasons read the same.
    pub skip_unloaded: usize,
    /// The entry or the object at that slot carries a different key than we
    /// remembered.
    pub skip_key: usize,
    /// The record was not in place after the pin (loaded after it, or
    /// evicted during its wait), or the entry's object pointer or key changed
    /// between the checks and the write.
    pub skip_moved: usize,
    /// The parsed list has a different number of entries than the raw record had.
    pub skip_count: usize,
    /// The record has no output list pointer at all.
    pub skip_list: usize,
    /// A guarded read of the record failed (an unmapped page, a stale pointer).
    pub skip_read: usize,

    /// The list entry's block pointer is null (the disk flag byte was 0).
    pub block_null: usize,
    /// The block's item id is not the one the raw block had, or the list
    /// entry's key field is not the zero every gather record carries there.
    pub block_item: usize,
    /// A guarded read of the block failed.
    pub block_read: usize,
    /// The block's current min/max is not one whole multiple of the
    /// remembered vanilla pair.
    pub block_value: usize,
    /// The write itself failed, having read the same address a moment earlier.
    pub block_write: usize,
    pub block_restored: usize,
    pub block_partial: usize,
}

impl Outcome {
    /// The hook has never fired: no manager, nothing loaded, nothing to say.
    pub const NOT_LOADED: Self = Self::empty(false);

    const fn empty(manager_known: bool) -> Self {
        Outcome {
            manager_known,
            manager_unreadable: false,
            layout_unknown: false,
            visited: 0,
            rewritten: 0,
            unchanged: 0,
            not_loaded: 0,
            skipped: 0,
            scalars: 0,
            blocks_skipped: 0,
            skip_index: 0,
            skip_unloaded: 0,
            skip_key: 0,
            skip_moved: 0,
            skip_count: 0,
            skip_list: 0,
            skip_read: 0,
            block_null: 0,
            block_item: 0,
            block_read: 0,
            block_value: 0,
            block_write: 0,
            block_restored: 0,
            block_partial: 0,
        }
    }

    /// `"82 records rewritten, 193 unchanged, 19 not loaded, 0 skipped; 644
    /// scalars written"`.
    pub fn summary(&self) -> String {
        format!(
            "{} records rewritten, {} unchanged, {} not loaded, {} skipped; {} scalars written",
            self.rewritten, self.unchanged, self.not_loaded, self.skipped, self.scalars
        )
    }

    /// The reasons anything was skipped, or `None` when nothing was.
    ///
    /// This is the line that says a game update moved the parsed layout: in a
    /// healthy session every remembered record that is loaded is keyed and
    /// shaped exactly as it was on disk, so nothing is skipped at all. Records
    /// not loaded are not skips (every table is lazy since 26949954).
    pub fn warning(&self) -> Option<String> {
        if self.manager_unreadable {
            return Some("the record manager is unreadable; nothing was re-applied".to_string());
        }
        if self.layout_unknown {
            return Some(
                "the parsed record layout is unknown on this build (see the parsed layout line); \
                 nothing was re-applied"
                    .to_string(),
            );
        }
        if self.skipped == 0 && self.blocks_skipped == 0 {
            return None;
        }
        let mut why: Vec<String> = Vec::new();
        for (n, what) in [
            (self.skip_index, "index past the record count"),
            (self.skip_unloaded, "not loaded"),
            (self.skip_key, "key mismatch"),
            (self.skip_moved, "evicted or reloaded mid-pass"),
            (self.skip_count, "block count mismatch"),
            (self.skip_list, "no output list"),
            (self.skip_read, "unreadable record"),
            (self.block_null, "null block"),
            (self.block_item, "item mismatch"),
            (self.block_read, "unreadable block"),
            (self.block_value, "yield not a multiple of vanilla"),
            (self.block_write, "write refused"),
            (self.block_restored, "range restored"),
            (self.block_partial, "range partial or unverified"),
        ] {
            if n > 0 {
                why.push(format!("{what} {n}"));
            }
        }
        Some(format!(
            "{} of {} records and {} blocks skipped ({}); the parsed record layout may have \
             moved in this game build",
            self.skipped,
            self.visited,
            self.blocks_skipped,
            why.join(", ")
        ))
    }
}

/// A pointer the game could really have handed us: non-null, inside user
/// address space, and far enough below the top that adding a struct offset to
/// it cannot wrap a `usize`. Everything [`reapply`] reads out of the game goes
/// through this before it is used as a base, so none of the `base + offset`
/// expressions there can overflow, which `safe::read` would refuse anyway,
/// but only after the addition had already happened.
///
/// `desert_core::manager::plausible` under the name this file has always used.
/// It was byte-identical to `desert_dispatch`'s copy, and a bound that differed
/// between two subsystems walking the same managers would be a bug in whichever
/// one was looser.
use desert_core::manager::plausible;

/// The multiplier a remembered record should be at right now: its family's
/// live value, or 1 when `Enabled=0` or the key is not a gather record after
/// all. Never 0: that would zero the record's yields.
fn wanted_multiplier(key: u32, cfg: &super::config::Config) -> (Option<Family>, u64) {
    let family = collect::family_by_key(key);
    match family {
        Some(f) if cfg.enabled => (family, u64::from(cfg.multiplier(f).max(1))),
        _ => (family, 1),
    }
}

/// Rewrite the already parsed records so their yields are the vanilla ones
/// times the multiplier the ini says *now*.
///
/// Called on the plugin's main thread after an ini change, never from the
/// callback. The game reads its gimmickinfo table once per session, so without
/// this a change made while playing has nothing to act on until the next
/// launch; with it, the numbers move on the next gather.
///
/// Every value written is `remembered × current`, never `current × something`:
/// the vanilla blocks `crate::gatherer::remember` holds are the only fixed point, and
/// scaling what is already there would compound every edit. A block is only
/// written when the record's key and the block's item id both still match what
/// was remembered, so a record the game has replaced or a layout that moved is
/// skipped rather than corrupted. Every read is a guarded `safe::read`, every
/// write a guarded `safe::write::<u64>`, and no game function is called.
pub fn reapply() -> Outcome {
    let mgr = MANAGER.load(Ordering::Relaxed);
    if mgr == 0 {
        // The hook has not fired yet: the table is not loaded, and the load
        // path will apply the current multipliers when it is.
        return Outcome::NOT_LOADED;
    }
    let mut out = Outcome::empty(true);
    if !plausible(mgr) {
        out.manager_unreadable = true;
        return out;
    }
    let cfg = LIVE.load();
    let dry = cfg.dry_run;
    let debug = cfg.debug;

    // `manager::view_of` reads the `u32` count and the entries pointer and
    // requires the pointer to be `plausible`, so an entry address, with a
    // `u16` index adding at most 0x17FFE8, cannot wrap. Every failure lands on
    // the `manager_unreadable` flag.
    let Some((count, entries)) = manager::view_of(mgr) else {
        out.manager_unreadable = true;
        return out;
    };
    let count = count as usize;
    let Some(layout) = parsed_layout(entries, count, debug) else {
        out.layout_unknown = true;
        return out;
    };

    // Pin the loaded remembered records before anything is written into
    // them, so the eviction sweep cannot free one mid-write; only the objects
    // still in place after the pin's wait are written below. A dry pass
    // writes nothing, so it pins nothing.
    let remembered = remember::snapshot();
    let pinned: std::collections::HashSet<(usize, usize)> = if dry {
        std::collections::HashSet::new()
    } else {
        let candidates: Vec<(usize, usize)> = remembered
            .iter()
            .filter(|r| (r.idx as usize) < count && manager::key(entries, r.idx as usize) == Some(r.key))
            .map(|r| r.idx as usize)
            .filter_map(|idx| match manager::slot(entries, idx) {
                manager::Slot::Loaded(obj) => Some((idx, obj)),
                _ => None,
            })
            .collect();
        // SAFETY: candidates were bounded by this permanent table's count.
        unsafe { manager::pin(entries, &candidates) }.into_iter().collect()
    };

    for rec in remembered {
        out.visited += 1;
        let idx = rec.idx as usize;
        if idx >= count {
            out.skipped += 1;
            out.skip_index += 1;
            continue;
        }
        // The entry's own key first: it is there loaded or not, and a
        // different one means the index no longer names the record.
        match manager::key(entries, idx) {
            Some(k) if k == rec.key => {}
            Some(_) => {
                out.skipped += 1;
                out.skip_key += 1;
                continue;
            }
            None => {
                out.skipped += 1;
                out.skip_read += 1;
                continue;
            }
        }
        // Read, null, `plausible`. `manager::slot` is where `desert_dispatch`
        // walks its managers through as well.
        let obj = match manager::slot(entries, idx) {
            manager::Slot::Loaded(p) => p,
            manager::Slot::Empty => {
                // Not loaded right now (not yet, or evicted): the loader will
                // fill it through the hook, which applies the current
                // multiplier itself. Not a skip.
                out.not_loaded += 1;
                continue;
            }
            manager::Slot::Unreadable => {
                out.skipped += 1;
                out.skip_read += 1;
                continue;
            }
        };
        // Loaded after the pin, or evicted during its wait: not pinned, so
        // not written this pass (the hook multiplies a record loaded later).
        if !dry && !pinned.contains(&(idx, obj)) {
            out.skipped += 1;
            out.skip_moved += 1;
            continue;
        }
        match safe::read::<u32>(obj + layout.key) {
            Some(k) if k == rec.key => {}
            Some(_) => {
                out.skipped += 1;
                out.skip_key += 1;
                continue;
            }
            None => {
                out.skipped += 1;
                out.skip_read += 1;
                continue;
            }
        }
        let Some((n, data)) = list_of(obj, &layout) else {
            out.skipped += 1;
            out.skip_read += 1;
            continue;
        };
        if data == 0 {
            out.skipped += 1;
            out.skip_list += 1;
            continue;
        }
        if !plausible(data) {
            out.skipped += 1;
            out.skip_read += 1;
            continue;
        }
        if n as usize != rec.blocks.len() {
            // The parsed list is not the list we read off the disk bytes, so
            // entry i is not block i and nothing here can be trusted.
            out.skipped += 1;
            out.skip_count += 1;
            continue;
        }

        let (family, mult) = wanted_multiplier(rec.key, &cfg);
        let skipped_before = out.blocks_skipped;
        let mut wrote = 0usize;
        let mut detail = String::new();
        let mut shown = 0usize;

        for (i, &(item, min, max)) in rec.blocks.iter().enumerate() {
            let entry = data + i * layout.entry;
            let Some(block) = safe::read::<usize>(entry) else {
                out.blocks_skipped += 1;
                out.block_read += 1;
                continue;
            };
            if block == 0 {
                out.blocks_skipped += 1;
                out.block_null += 1;
                continue;
            }
            if !plausible(block) {
                out.blocks_skipped += 1;
                out.block_read += 1;
                continue;
            }
            // A layout without an entry key field reads it as the zero it
            // would have been.
            let entry_item = match layout.entry_item {
                Some(o) => safe::read::<u32>(entry + o),
                None => Some(0),
            };
            let (Some(entry_item), Some(block_item)) = (entry_item, safe::read::<u32>(block + layout.block_item))
            else {
                out.blocks_skipped += 1;
                out.block_read += 1;
                continue;
            };
            // The block's item id has to be the one the raw block carried, or
            // this is not the block we remembered. `entry_item` is not a second
            // copy of it - it is the list entry's own key field, zero on every
            // gather record (see the notes above `PARSED`) - so it is checked
            // against the zero it should be rather than against `item`.
            // Comparing it to `item` is what the pre-2026-09-12 code did, and
            // it only ever passed because `item` was itself being read from a
            // pad and was also zero.
            if block_item != item || entry_item != 0 {
                out.blocks_skipped += 1;
                out.block_item += 1;
                continue;
            }
            // The same saturating arithmetic `gimmick::multiply` does, so the
            // live path and the load path produce identical numbers.
            let (want_min, want_max) = (min.saturating_mul(mult), max.saturating_mul(mult));
            let (Some(cur_min), Some(cur_max)) =
                (safe::read::<u64>(block + layout.block_min), safe::read::<u64>(block + layout.block_max))
            else {
                out.blocks_skipped += 1;
                out.block_read += 1;
                continue;
            };
            // What sits there now must be the remembered vanilla times one
            // whole multiplier (the load-time one, or a previous pass's): a
            // field that reads anything else is not this block's yield, and
            // writing to it would corrupt whatever it is.
            if gimmick::vanilla_factor(cur_min, cur_max, min, max).is_none() {
                out.blocks_skipped += 1;
                out.block_value += 1;
                continue;
            }
            if cur_min == want_min && cur_max == want_max {
                continue;
            }
            // The object is pinned (see above), so the sweep will not free
            // it; read the entry again anyway and write only if it still
            // holds the same object for the same key, which is the check
            // that a record was not replaced since the pin.
            if !dry && (manager::record(entries, idx) != Some(obj) || manager::key(entries, idx) != Some(rec.key)) {
                out.blocks_skipped += 1;
                out.skip_moved += 1;
                break;
            }
            let changed = usize::from(cur_min != want_min) + usize::from(cur_max != want_max);
            if !dry {
                use desert_core::range::Outcome;
                let owned = || manager::key(entries, idx) == Some(rec.key)
                    && manager::still_pinned(entries, idx, obj)
                    && list_of(obj, &layout) == Some((n, data))
                    && safe::read_ptr(entry) == Some(block)
                    && safe::read::<u32>(block + layout.block_item) == Some(item);
                // SAFETY: each store rechecks the pinned object, list, block and item.
                let result = unsafe {
                    safe::write_range(
                        (block + layout.block_min, block + layout.block_max),
                        (cur_min, cur_max), (want_min, want_max), owned,
                    )
                };
                match result {
                    Outcome::Complete => wrote += changed,
                    other => {
                        match other {
                            Outcome::Restored => out.block_restored += 1,
                            Outcome::Partial => out.block_partial += 1,
                            _ => out.block_write += 1,
                        }
                        out.blocks_skipped += 1;
                        break;
                    }
                }
            } else {
                wrote += changed;
            }
            if shown < DETAIL_BLOCKS {
                if shown > 0 {
                    detail.push_str(", ");
                }
                detail.push_str(&format!("{cur_min}->{want_min}/{cur_max}->{want_max}"));
            }
            shown += 1;
        }

        if out.blocks_skipped > skipped_before {
            out.skipped += 1;
        } else if wrote > 0 {
            out.rewritten += 1;
        } else {
            out.unchanged += 1;
        }
        if wrote == 0 { continue; }
        out.scalars += wrote;
        if !dry {
            EDITS_WRITTEN.fetch_add(wrote as u64, Ordering::Relaxed);
        }
        if debug {
            if shown > DETAIL_BLOCKS {
                detail.push_str(&format!(", +{} more", shown - DETAIL_BLOCKS));
            }
            let name = table_name(rec.key).unwrap_or("?");
            let fam = family.map_or_else(|| "?".to_string(), |f| format!("{f:?}"));
            crate::log!(
                "[{}] {name} key={} {fam} x{mult} blocks={} {} {wrote}: {detail}",
                if dry { "dry" } else { "live" },
                rec.key,
                rec.blocks.len(),
                if dry { "would write" } else { "wrote" }
            );
        }
    }
    out
}
