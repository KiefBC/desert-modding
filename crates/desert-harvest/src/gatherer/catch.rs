//! The catch-count hook: decide how many of a creature a hand catch grants.
//!
//! ## Why this is a code patch and not a table edit
//!
//! Everything else this plugin does is data: a gather node's yields live in
//! `gimmickinfo`, so multiplying them is a matter of rewriting scalars the
//! game has not read yet. Insects and fish are not gimmicks. They are
//! characters, taken with `TrocTrPushCharacterToInventoryOnceTimer`
//! (`docs/reference-internals.md` section 15), and the amount granted is a
//! **hard-coded immediate in the handler**: there is no record to multiply
//! (section 17.6). So this one lever is a patch on the game's own code.
//!
//! ## The site (build 26345091; section 17.3/17.4 has 25246367's)
//!
//! Inside the catch handler (`FUN_142a75360(inventory, &err, actor, creature,
//! &out_list, &mode)` on 25246367, RVA `0x2DD5F00` on 26345091):
//!
//! ```text
//! +2dd6448  41 B8 01 00 00 00        mov  r8d,1              <- the count
//! +2dd644e  48 8D 95 D0 01 00 00     lea  rdx,[rbp+0x1d0]
//! +2dd6455  48 8D 8D B0 00 00 00     lea  rcx,[rbp+0xb0]
//! +2dd645c  E8 ...                   call +25fa160           ; (out, &item_index, count)
//! ```
//!
//! [`CATCH_SITE`] matches those 21 bytes and hits exactly once in the mapped
//! image, so nothing here is hard-coded to an address - the RVAs above are
//! 26345091's (file offset `0x2DD5848`; the site is `+0x2DD6778`, file `0x2DD5B78`, on 26356046, and `+0x2DD6728`,
//! file `0x2DD5B28`, calling `+0x25FA420`, on 26361232, and `+0x2DDBF68`, file `0x2DDB368`,
//! calling `+0x25FDFA0`, on 26423880, and `+0x2DDCBD8`, file `0x2DDBFD8`, calling
//! `+0x25FED70`, on 26480954) and are illustration only: the site
//! shifted 0x1740 from 25116796 to 25246367 and has moved on every build since
//! without a byte of the pattern changing. The hook steals the
//! first **13** bytes (the whole `mov r8d,1` and the whole
//! `lea rdx,[rbp+0x1d0]`, both position-independent), which is the 12 the
//! `mov rax,<stub>; jmp rax` patch needs plus one `nop`. The stub does not
//! replay the `mov r8d,1`: it *replaces* it with our callback's return value
//! ([`desert_core::trampoline::count_hook_stub`]), replays the `lea` and
//! jumps back to `site + 13`.
//!
//! Three facts about the site make that stub legal, all read off the
//! disassembly: a callee-saved register holds the creature actor there (the
//! instructions just past the call reload `[reg+0x68]` for the same component
//! this callback reads; `r15` through 26480954, `rsi` on 26636972, so the
//! hook reads which one off that reload with
//! [`desert_core::creature::catch_actor_register`] and refuses if it cannot), every volatile register is dead because the very next thing is a
//! call whose only arguments (rcx, rdx, r8) are all set after this point,
//! and `rsp` is 16-byte aligned because that call is about to happen. The one
//! branch that reaches this range (`je 0x2a75891` at `0x2a75771`) targets its
//! first byte, not the middle of it.
//!
//! ## What the callback may and may not do
//!
//! It runs on a game thread, inside the game's own function, with the game's
//! registers live around it. It reads two pointer chains through
//! `desert_core::safe`, loads a couple of atomics and returns. It never calls
//! a game function, never allocates beyond a log line, never blocks, and
//! **returns 1 on every single failure**: an unreadable pointer, a type byte
//! that is not a creature's, a class byte no recorded catch has ever shown.
//! Vanilla is always the right answer when anything is unclear.
//!
//! `FUN_142a73c20` has five callers and only one is the catch event handler
//! (section 17.6), so the class gate is not a nicety: it is the only thing
//! keeping this multiplier off whatever the other four grant.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use desert_core::creature::{
    self, CATCH_BYTES, CATCH_CALL_END, CATCH_REPLACED, CATCH_SITE, CATCH_STOLEN,
};
use desert_core::pattern::{Found, Pattern};
use desert_core::safe;
use desert_core::trampoline;

use crate::gatherer::config::{LIVE, MULT_MAX, MULT_MIN};
use crate::module::ScanImage;

// Re-exported for the same reason `crate::gatherer::hook` re-exports them.
pub use desert_core::hook::{hex, install_raw, CountCallback, Hook};

/// Where the class byte lives, relative to the creature actor.
///
/// `*(*(actor+0x68)+0x20)` is the `ClientStatusActorComponent`, and `+0x5A`
/// is the interaction category byte (`docs/reference-internals.md` sections
/// 15.6 and 17.3). The `+0x20` slot is the game's own constant here: the
/// instructions right after the patched call read the same component the same
/// way (`mov rdx,[rsi+0x68]` on 26636972, `[r15+0x68]` before; `mov rax,[rdx+0x20]`), so this is not the RTTI
/// component lookup the auto-loot half does: it is what this function does. That
/// is why this stays local while the byte it leads to, and the type byte in
/// front of it, are `desert_core::creature`'s.
mod off {
    pub const ACTOR_SUB: usize = 0x68;
    pub const SUB_STATUS: usize = 0x20;
    pub const STATUS_CLASS: usize = 0x5A;
    /// u16 `characterinfo` row: the species. `crate::species` says how that
    /// species is caught, which decides the multiplier whenever it is known.
    pub const STATUS_SPECIES: usize = 0x30;
}

/// Ceiling on `[catch]` lines per session. Catches are rare (a good session
/// is a few dozen), so this is only there to stop a pathological caller of
/// `FUN_142a73c20` from filling the log.
pub const CATCH_LOG_CAP: u32 = 500;

/// `[catch]` lines emitted so far.
static CATCH_LINES: AtomicU32 = AtomicU32::new(0);

/// What the callback decided, counted per exit, for the `[catch] stat:` line.
/// A grant that leaves no `[catch]` line at all (a bug caught by hand on
/// 26361232 did exactly that) shows up here as the reason it went quiet.
static GRANTS: AtomicU64 = AtomicU64::new(0);
static TYPE_UNREADABLE: AtomicU64 = AtomicU64::new(0);
static NOT_CATCHABLE: AtomicU64 = AtomicU64::new(0);
static CLASS_UNREADABLE: AtomicU64 = AtomicU64::new(0);
static UNKNOWN_CLASS: AtomicU64 = AtomicU64::new(0);
/// The species table says this creature is not caught by hand (a duck, a
/// raccoon): vanilla whatever its class byte says.
static NOT_HAND_CATCHABLE: AtomicU64 = AtomicU64::new(0);
static MULTIPLIED: AtomicU64 = AtomicU64::new(0);
/// Known class, but `Enabled=0`, a 1x multiplier or `DryRun=1`.
static LEFT_AT_1X: AtomicU64 = AtomicU64::new(0);

fn bump(c: &AtomicU64) {
    c.fetch_add(1, Ordering::Relaxed);
}

/// The counters as one line body, or `None` before the first grant.
pub fn stat_line() -> Option<String> {
    let r = |a: &AtomicU64| a.load(Ordering::Relaxed);
    let grants = r(&GRANTS);
    (grants > 0).then(|| {
        format!(
            "grants seen {grants}, type unreadable {}, not a catchable type {}, class unreadable {}, \
             not hand-catchable species {}, unknown class {}, multiplied {}, left at 1x {}",
            r(&TYPE_UNREADABLE),
            r(&NOT_CATCHABLE),
            r(&CLASS_UNREADABLE),
            r(&NOT_HAND_CATCHABLE),
            r(&UNKNOWN_CLASS),
            r(&MULTIPLIED),
            r(&LEFT_AT_1X)
        )
    })
}

/// Log the `[catch] stat:` line when it moved since `last`. Called by the
/// harvest thread on the gatherer's summary cadence.
pub fn log_counters(last: &mut Option<String>) {
    let now = stat_line();
    if now.is_some() && now != *last {
        if let Some(line) = &now {
            crate::log!("[catch] stat: {line}");
        }
        *last = now;
    }
}

/// One bit per class byte value, set the first time an unknown class is seen,
/// so the "not a known bug/fish class" line is logged once per value per
/// session. A bitmap of atomics rather than anything with a lock: this is
/// touched from a game thread inside the game's own function.
static UNKNOWN_LOGGED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// True the first time this class byte is passed.
fn first_unknown(class: u8) -> bool {
    let Some(word) = UNKNOWN_LOGGED.get(usize::from(class >> 6)) else { return false };
    let bit = 1u64 << (class & 63);
    word.fetch_or(bit, Ordering::Relaxed) & bit == 0
}

/// How many distinct `(type, class)` pairs [`first_odd_pair`] can remember.
/// A handful: the pairs that reach it are actor types the game hands this
/// function, and the interesting ones are the two or three a new creature
/// would arrive on.
const ODD_PAIRS: usize = 16;

/// One slot per `(type, class)` pair reported as "a known class on a
/// non-catchable type", claimed by compare-exchange. A fixed table rather
/// than a map because this runs on a game thread inside the game's own
/// function: it may not allocate and it may not lock. `0` is the empty
/// marker, so a claimed slot carries a bit above the packed pair. Once the
/// table is full nothing further is reported, which is the right failure for
/// a diagnostic.
static ODD_LOGGED: [AtomicU32; ODD_PAIRS] = [const { AtomicU32::new(0) }; ODD_PAIRS];

/// True the first time this `(type, class)` pair is passed, and false forever
/// after - including when the table is full.
///
/// A pair always contends for the lowest free slot first, so two threads
/// carrying the same pair can never both claim one: whichever loses the
/// compare-exchange reads its own key back out of that slot.
fn first_odd_pair(ty: u8, class: u8) -> bool {
    let key = 1 << 16 | u32::from(ty) << 8 | u32::from(class);
    for slot in &ODD_LOGGED {
        match slot.compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(seen) if seen == key => return false,
            Err(_) => {}
        }
    }
    false
}

/// True while the `[catch]` line budget lasts. The call that runs it out says
/// so, once: a silent cap is one more way for a catch to leave no line.
fn may_log() -> bool {
    let n = CATCH_LINES.fetch_add(1, Ordering::Relaxed);
    if n == CATCH_LOG_CAP {
        crate::log!(
            "[catch] line cap of {CATCH_LOG_CAP} reached; further [catch] lines dropped (the \
             [catch] stat: line still counts every grant)"
        );
    }
    n < CATCH_LOG_CAP
}

/// `*(*(actor+0x68)+0x20) + 0x5A`, the interaction category byte.
fn class_byte(actor: usize) -> Option<u8> {
    let sub = safe::read_ptr(actor + off::ACTOR_SUB)?;
    let status = safe::read_ptr(sub + off::SUB_STATUS)?;
    safe::read(status + off::STATUS_CLASS)
}

/// `*(*(actor+0x68)+0x20) + 0x30`, the species row (`characterinfo` index).
fn species_row(actor: usize) -> Option<u16> {
    let sub = safe::read_ptr(actor + off::ACTOR_SUB)?;
    let status = safe::read_ptr(sub + off::SUB_STATUS)?;
    safe::read(status + off::STATUS_SPECIES)
}

/// With `[Harvest] Debug=1`, one line per creature granted: its type, class
/// and species, read at the moment the game grants it. Every other `[catch]`
/// line is once per class per session, so a second species sharing an
/// already-logged class (or on a type outside `CATCHABLE_TYPES`) was silent;
/// this is the line that names a fish caught by hand, with its `[recv]`
/// following in the same millisecond. Reads only, and inside the line cap.
///
/// Printed before anything is decided, so an unreadable type byte (`type=?`)
/// or class byte (`class=?`) shows here too, with the actor pointer the stub
/// handed over.
fn debug_line(actor: usize, eid: Option<u32>, ty: Option<u8>, row: Option<u16>) {
    if !LIVE.try_load().is_some_and(|c| c.debug) || !may_log() {
        return;
    }
    let ty = ty.map_or_else(|| "?".to_string(), |t| format!("{t:02X}"));
    let class = class_byte(actor).map_or_else(|| "?".to_string(), |c| format!("{c:02X}"));
    let eid = eid.map_or_else(|| "?".to_string(), |id| format!("{id:08X}"));
    let chr = row.map_or_else(|| "?".to_string(), |r| r.to_string());
    // One atomic byte, never the name: this is a game thread. `?` until the
    // species store is built; the name is in the `[species] row N` lines.
    let species = match row {
        Some(r) if crate::species::built() => crate::species::class_name(crate::species::class(r)),
        _ => "?",
    };
    crate::log!("[catch] debug: actor=0x{actor:X} eid={eid} type={ty} class={class} chr={chr} species={species}");
}

/// The count the game should use for this creature, or 1 for vanilla.
///
/// Split out of the callback so the decision has one exit and the callback
/// has none of its own. Every `None` on the way is vanilla.
fn count_for(actor: usize) -> u32 {
    // Not a creature at all: one of the four non-event callers of
    // `FUN_142a73c20`, or an actor whose pointers are not readable this
    // instant. Silent, since this is the common case for those callers, with
    // the one exception below.
    //
    // The type byte is read here rather than through
    // `creature::is_catchable_type` so that exception can name the value
    // without walking the same pointers twice; the list it is checked against
    // is still `desert_core`'s, so this and the auto-loot half cannot come to
    // disagree about what is creature-shaped.
    let at = std::time::Instant::now();
    bump(&GRANTS);
    let ty = creature::type_byte(actor);
    let eid = crate::looter::actors::actor_eid(actor);
    let row = species_row(actor).filter(|&r| r != u16::MAX);
    debug_line(actor, eid, ty, row);
    let Some(ty) = ty else {
        bump(&TYPE_UNREADABLE);
        return 1;
    };
    if !creature::CATCHABLE_TYPES.contains(&ty) {
        bump(&NOT_CATCHABLE);
        // A **known** bug/fish class on a type the list does not hold is
        // exactly what the Firefly Colony looked like before type 3 was added
        // (`docs/reference-internals.md` section 15.5): a creature caught by
        // hand that this hook silently left vanilla and said nothing about.
        // Reported once per `(type, class)` pair per session so the next one
        // costs a log line rather than a field session. Everything else stays
        // silent (the four non-event callers must not fill the log), and the
        // three extra `safe` reads sit on a path the game takes on inventory
        // grants, not per frame.
        // A species the table calls a bag catch is reported the same way:
        // the critters are new, and nobody has yet read which types they
        // arrive on.
        if let Some(class) = class_byte(actor) {
            let species = row.and_then(crate::species::class);
            let caught = creature::is_catch_class(class)
                || creature::catch_class_by_species(ty, class, species).is_some();
            if caught && first_odd_pair(ty, class) && may_log() {
                crate::log!(
                    "[catch] type={ty:02X} class={class:02X} species={} is a known catch on a \
                     non-catchable type; vanilla (logged once)",
                    crate::species::class_name(species)
                );
            }
        }
        return 1;
    }
    let Some(class) = class_byte(actor) else {
        bump(&CLASS_UNREADABLE);
        return 1;
    };

    // The species decides when it is known: one more pointer walk and one
    // atomic byte, never a name. A duck or a raccoon (`NotHandCatchable`) is
    // vanilla whatever its class byte says - the raccoon reads the insects'
    // 0x80 - and a Bug, Fish or Critter species is that class. An unknown
    // species, or every species until the plugin thread has read the table,
    // falls back to the class bytes with the type beside them: 0x23 is a fish
    // on type 6 and a deer on type 3 (`creature::FISH_TYPES`), and only the
    // first is multiplied.
    let species = row.and_then(crate::species::class);
    // A body species (a person or monster) is vanilla the same way: never a
    // hand catch.
    if creature::is_never_a_catch(species) {
        bump(&NOT_HAND_CATCHABLE);
        return 1;
    }
    let Some(kind) = creature::catch_class_by_species(ty, class, species) else {
        bump(&UNKNOWN_CLASS);
        if first_unknown(class) && may_log() {
            crate::log!(
                "[catch] type={ty:02X} class={class:02X} not a known bug/fish class on this \
                 type; vanilla (logged once per class)"
            );
        }
        return 1;
    };

    // Only a classified creature can settle a pending catch. This is
    // independent of whether its count is modified.
    if let (Some(eid), Some(row)) = (eid, row) {
        crate::looter::autogather::note_catch(eid, row, at);
    }

    let count = multiplied(kind, class);
    match (eid, row) {
        (Some(eid), Some(row)) => crate::looter::item_limits::catch_count(eid, row, count),
        _ => count,
    }
}

fn multiplied(kind: creature::CatchClass, class: u8) -> u32 {
    let Some(cfg) = LIVE.try_load() else { return 1 };
    if !cfg.enabled {
        bump(&LEFT_AT_1X);
        return 1;
    }
    // The ini parser already refuses anything outside the range, but this
    // number goes straight into a register the game builds an inventory stack
    // from, so it is clamped here too rather than trusted.
    let mult = cfg.catch_multiplier(kind).clamp(MULT_MIN, MULT_MAX);
    if mult <= 1 {
        bump(&LEFT_AT_1X);
        return 1;
    }
    if cfg.dry_run {
        bump(&LEFT_AT_1X);
        if may_log() {
            crate::log!(
                "[dry] {} class={class:02X} would be x{mult}, granting 1",
                kind.name()
            );
        }
        return 1;
    }
    bump(&MULTIPLIED);
    if may_log() {
        crate::log!("[catch] {} class={class:02X} -> x{mult}", kind.name());
    }
    mult
}

/// Installed over the `mov r8d,1` at the catch site. Runs on a game thread,
/// once per creature granted, and its return value is the count.
///
/// # Safety
/// Called from a [`trampoline::count_hook_stub`] stub with the creature
/// actor in `rcx` (copied from the register [`creature::catch_actor_register`]
/// read off the site: `r15` through 26480954, `rsi` on 26636972). It only reads through
/// `desert_core::safe`, writes nothing anywhere, calls no game function and
/// returns a value in `MULT_MIN..=MULT_MAX`.
pub unsafe extern "system" fn on_catch_count(actor: usize) -> u32 {
    count_for(actor)
}

/// Find the catch site, check the 13 bytes really are what we are about to
/// overwrite, and patch. Any doubt means refusing: the gather multipliers go
/// on working and only catches stay vanilla.
///
/// Installed at start, like the record-loader hook. A catch cannot happen
/// before the world exists, so no thread is executing these bytes yet.
pub fn install_catch_hook(module: &ScanImage) -> bool {
    let Some(pat) = Pattern::parse(CATCH_SITE) else {
        crate::log!("[catch] the catch-site pattern is malformed; catch multipliers off");
        return false;
    };
    let (target, off) = match pat.find_unique(module.bytes()) {
        Found::Unique(off) => (module.base + off, off),
        Found::None => {
            crate::log!("[catch] signature not found; catch multipliers off");
            return false;
        }
        Found::Ambiguous(n) => {
            crate::log!("[catch] signature ambiguous ({n} hits); catch multipliers off");
            return false;
        }
    };

    let mut have = [0u8; CATCH_STOLEN];
    if !safe::read_into(target, &mut have) {
        crate::log!(
            "[catch] site at +0x{:X} unreadable; NOT hooking",
            module.rva(target)
        );
        return false;
    }
    if have != CATCH_BYTES {
        crate::log!(
            "[catch] site at +0x{:X} is {} not {}; NOT hooking",
            module.rva(target),
            hex(&have),
            hex(&CATCH_BYTES)
        );
        return false;
    }

    // Which register holds the creature actor here is read off the game's
    // own reload of its component just past the call (`mov r64,[base+0x68]`):
    // it was r15 through 26480954 and is rsi on 26636972, and the stub that
    // still passed r15 there handed the callback 0x1FE on every catch.
    let after = module
        .bytes()
        .get(off + CATCH_CALL_END..off + CATCH_CALL_END + 8)
        .unwrap_or(&[]);
    let Some(actor_reg) = creature::catch_actor_register(after) else {
        crate::log!(
            "[catch] no `mov r64,[actor+0x68]` past the call at +0x{:X} ({}); the actor \
             register is unknown, NOT hooking",
            module.rva(target),
            hex(after)
        );
        return false;
    };

    // The tail of the stolen bytes: everything the stub replays, which is
    // every stolen instruction except the `mov r8d,imm32` it replaces.
    let Some(replay) = CATCH_BYTES.get(CATCH_REPLACED..) else {
        crate::log!("[catch] internal: REPLACED past the stolen bytes; NOT hooking");
        return false;
    };
    // Through the alias first: that is what makes the compiler check the
    // callback really has the one-pointer-in, u32-out shape the stub calls,
    // and it is what stops the cast being a bare function-item-to-integer.
    let callback: CountCallback = on_catch_count;
    let stub_code =
        trampoline::count_hook_stub(callback as usize, target + CATCH_STOLEN, replay, actor_reg);

    // SAFETY: `target` is the unique `CATCH_SITE` hit inside the running
    // image and its 13 bytes were just read back and compared byte for byte
    // with `CATCH_BYTES`, so they are the whole, position-independent
    // `mov r8d,1` and `lea rdx,[rbp+0x1d0]` of section 17.4 and nothing
    // branches into the middle of them. `stub_code` calls `on_catch_count`
    // with `actor_reg` (the creature actor at that site, read off the game's
    // own `[reg+0x68]` reload past the call), puts its `u32` result in
    // `r8d` in place of the replaced immediate, replays the `lea` and jumps
    // to `target + CATCH_STOLEN`, so the game's own code continues from the
    // next instruction with every non-volatile register untouched; the
    // volatile ones it clobbers are dead there, and `rsp` is 16-aligned so
    // the stub's own call is ABI-correct. This runs at plugin start, long
    // before a world exists to catch anything in, so no thread is executing
    // those bytes.
    match unsafe { install_raw(target, CATCH_STOLEN, &stub_code) } {
        Ok(h) => {
            crate::log!(
                "[catch] hook at +0x{:X} -> stub 0x{:X}; original bytes: {}; actor in {}",
                module.rva(h.target),
                h.stub,
                hex(&h.original),
                creature::reg_name(actor_reg)
            );
            true
        }
        Err(e) => {
            crate::log!("[catch] install FAILED: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pattern_the_scan_uses_parses() {
        let pat = Pattern::parse(CATCH_SITE).expect("the catch-site pattern parses");
        assert_eq!(pat.len(), 21, "the 21 bytes of section 17.4");
        // That the stolen bytes are a literal prefix of it, and that they are
        // the two instructions they claim to be, is asserted in desert-core
        // right next to the constants themselves.
    }

    #[test]
    fn the_stub_jumps_back_past_every_stolen_byte() {
        let site = 0x1_4000_0000usize;
        let replay = CATCH_BYTES.get(CATCH_REPLACED..).expect("replay tail");
        let s = trampoline::count_hook_stub(0xCAFE, site + CATCH_STOLEN, replay, 6);
        // The stub ends with `mov rax,imm64` (10 bytes) then `jmp rax` (2).
        let tail = s.len() - 12;
        assert_eq!(s.get(tail..tail + 2), Some(&[0x48u8, 0xB8][..]));
        let imm: [u8; 8] = s.get(tail + 2..tail + 10).and_then(|b| b.try_into().ok()).expect("imm64");
        assert_eq!(u64::from_le_bytes(imm) as usize, site + CATCH_STOLEN);
        assert_eq!(s.get(tail + 10..), Some(&[0xFFu8, 0xE0][..]));
    }

    #[test]
    fn unknown_classes_are_reported_once_each() {
        // The bitmap is a session-global, so use values the rest of the file
        // never touches. 0x11 and 0x51 share a low six bits, which is the
        // interesting case: they must not mask each other out.
        assert!(first_unknown(0x11));
        assert!(!first_unknown(0x11));
        assert!(first_unknown(0x51));
        assert!(!first_unknown(0x51));
        assert!(first_unknown(0xFE));
        assert!(!first_unknown(0xFE));
    }

    /// One test, not two: `ODD_LOGGED` is a session-global and cargo runs the
    /// tests of a binary in parallel threads, so filling it has to happen
    /// after the once-per-pair assertions in the same test rather than beside
    /// them.
    #[test]
    fn a_known_class_on_an_odd_type_is_reported_once_per_pair() {
        // Same class on two types, and two classes on one type, are all
        // separate reports.
        assert!(first_odd_pair(0xA1, 0x80));
        assert!(!first_odd_pair(0xA1, 0x80));
        assert!(first_odd_pair(0xA2, 0x80));
        assert!(!first_odd_pair(0xA2, 0x80));
        assert!(first_odd_pair(0xA1, 0x23));
        assert!(!first_odd_pair(0xA1, 0x23));

        // Claim whatever is left, then one more: a full table reports nothing
        // instead of forgetting a pair it has already reported.
        for i in 0..ODD_PAIRS as u8 {
            first_odd_pair(0xB0 | i, 0x80);
        }
        assert!(!first_odd_pair(0xCC, 0x83), "a full table reports nothing");
        assert!(!first_odd_pair(0xA1, 0x80), "and still remembers what it holds");
        assert!(ODD_LOGGED.iter().all(|w| w.load(Ordering::Relaxed) != 0));
    }

    #[test]
    fn every_class_byte_lands_in_the_bitmap() {
        // 256 values over four 64-bit words, with no gap and no overlap.
        for c in 0u8..=255 {
            assert!(UNKNOWN_LOGGED.get(usize::from(c >> 6)).is_some(), "0x{c:02X}");
        }
    }
}
