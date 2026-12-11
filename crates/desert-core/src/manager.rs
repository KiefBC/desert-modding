//! The static-info record manager: the offsets every parsed game table is
//! reached through, the pointer check in front of every use of one, and the
//! walk over its record entries.
//!
//! ```text
//! Manager (mgr), build 26949954
//!   +0x08  ptr   file context (its +0x28 is the per-file handle array the
//!                accessor indexes with entry+0x18)
//!   +0x10  ptr   handed to the accessor's file-load call as rdx
//!   +0x18  ptr   entries: record_count entries of 48 bytes
//!   +0x20  u32   record_count
//!   +0x28        name hash map
//!   +0x48        key -> index map
//!   +0x68  u16   eviction phase (which 60th of the entries the sweep visits)
//!
//! Entry (entries + idx * 48)
//!   +0x00  u32   record key (0 = no record at this index)
//!   +0x08  ptr   name string object ([obj] = char*)
//!   +0x10  u32   file offset of the record in the table body
//!   +0x14  u32   record size in bytes
//!   +0x18  u8    file index
//!   +0x20  ptr   the parsed record object (null = not loaded)
//!   +0x28  u64   expiry time, ms
//! ```
//!
//! Read off the `gimmickinfo` getter `+0x3EAD20` (`cmp edx,[rcx+0x20]`, the
//! entry `[rcx+0x18] + idx*48` built by `lea rdi,[rbp*2]; add rdi,rbp; shl
//! rdi,4`, `cmp qword [rdi+0x20],0`, `mov [rdi+0x28],now+0x7530`), its accessor
//! `+0x3ECFF0` (`cmp dword [entry],0`, `mov eax,[r10+0x10]` / `[r10+0x14]` for
//! the file-load call's offset and size, `movzx edx,byte [r10+0x18]`) and the
//! header parser `+0x1A50800` that fills the entries.
//!
//! **Records are loaded lazily and evicted on 26949954**, as read off the
//! code below; the two launches of 2026-11-29 showed that is not the whole
//! of it. At boot the game still parses `gimmickinfo`, `FactionNode` and
//! `dropsetinfo` whole, record by record through the same record loaders,
//! out of one stream over the table body (14218, 1120 and 15420 loader
//! calls 10 to 15 s in), and in the ~6 minutes of play that followed no
//! further loader call was seen for any of the three, on either launch; on
//! the second, all 294 remembered `gimmickinfo` objects were still in place
//! 94 s after boot. Whether those boot-parsed
//! objects are ever evicted, and how often the one-record path below runs
//! for them, is not yet observed. The getter parses a
//! record on first access and stamps it to expire 30 s later; every access
//! restamps it. A sweep (`+0x1A50FB0`) visits every 60th entry per tick and
//! destroys an expired object, nulling `+0x20`. So a [`Slot::Loaded`] pointer
//! read here is valid only for as long as the game keeps using that record,
//! and the same index can hold a different object address after the next
//! access. What does not move is the entry itself: [`key`], [`file_offset`]
//! and [`record_size`] are there whether or not the record is loaded, which is
//! why a key-to-index map is built from them rather than from parsed objects.
//!
//! **History.** On 26636972 the entries were 24 bytes at `+0x20`, the count a
//! `u32` at `+0x28`, the file offset at `entry+4` and the object at `entry+8`,
//! and a table was parsed once and kept for the session. Through 26480954 the
//! count was a `u32` at `+0x08`, the file offsets a separate table at `+0x28`
//! (8-byte entries, the offset at `+4`), and the objects a dense pointer array
//! at `+0x58`. Every caller goes through [`view_of`] / [`slot`] / [`record`] /
//! [`key`] / [`file_offset`] / [`record_size`], so no caller computes an entry
//! address itself and each move is one file.
//!
//! Every static-info table the game parses - `gimmickinfo`, `iteminfo`,
//! `characterinfo`, `FactionNode`, `dropsetinfo` and the rest - is reached
//! through this one layout (one table, `AIEventTableInfo`, indexes 56-byte
//! entries and is refused by the resolvers), and three subsystems walk it:
//! `desert_harvest::gatherer::hook` (the record loader's guard and `reapply`),
//! the looter's table reads, and `desert_dispatch` (its two loader hooks'
//! guards and its live path).
//! What each subsystem *does* with a record stays in that subsystem - this is
//! plumbing only, and nothing here knows what a record means.
//!
//! [`plausible`] and [`entry_at`] are pure and always compiled, so they are
//! unit tested natively on Linux. The reads are `#[cfg(windows)]` because they
//! need a live process, and every one of them goes through [`crate::safe`], so
//! an unmapped page is a `None` rather than a fault.
//!
//! One function here writes: [`pin`], which stamps the expiry of entries a
//! plugin thread is about to write into the parsed objects of, so the
//! game's sweep cannot free them mid-write. Its doc says why that write is
//! safe and what it costs.

/// Pointer to the entries array, at `manager+0x18`.
pub const MGR_ENTRIES: usize = 0x18;
/// `u32` record count, at `manager+0x20`.
pub const MGR_COUNT: usize = 0x20;
/// Bytes per entry.
pub const ENTRY_STRIDE: usize = 48;
/// `u32` record key, at `entry+0x00`; 0 means the index holds no record.
pub const ENTRY_KEY: usize = 0x00;
/// Pointer to the record's name string object, at `entry+0x08`.
pub const ENTRY_NAME: usize = 0x08;
/// `u32` file offset of the record in the table body, at `entry+0x10`.
pub const ENTRY_FILE_OFFSET: usize = 0x10;
/// `u32` size of the record in bytes, at `entry+0x14`: what the lazy
/// accessor's file-load call reads into the loader's one-record stream, and
/// the record's length at [`ENTRY_FILE_OFFSET`] inside a whole-table one.
pub const ENTRY_SIZE: usize = 0x14;
/// The parsed record object, at `entry+0x20`; null = not loaded (yet, or any
/// more).
pub const ENTRY_OBJECT: usize = 0x20;
/// `u64` expiry time in ms, at `entry+0x28`: the getter sets it to now + 30 s
/// on every access, the sweep destroys the object once it has passed.
pub const ENTRY_EXPIRY: usize = 0x28;

/// Is `p` an address that could be a live heap or image pointer?
///
/// Non-null, inside user address space, and far enough below the top of it that
/// adding a struct offset cannot wrap a `usize`. Everything read out of the
/// game and then used as a **base** goes through this first: a `safe` read of a
/// wild value is harmless but slow, and a value this rejects is never a pointer
/// the game wrote.
pub fn plausible(p: usize) -> bool {
    (0x10000..0x7FFF_FFFF_0000).contains(&p)
}

/// Address of entry `idx` of the entries array at `entries`, or `None` if
/// computing it would wrap. `entries + idx * ENTRY_STRIDE`, with `checked_*`
/// rather than `+`, which no caller could promise for itself.
pub fn entry_at(entries: usize, idx: usize) -> Option<usize> {
    idx.checked_mul(ENTRY_STRIDE).and_then(|off| entries.checked_add(off))
}

/// One manager entry's fixed fields, decoded from its bytes. Pure, so the
/// field offsets are tested natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub key: u32,
    pub file_offset: u32,
    pub size: u32,
    /// The parsed object pointer, raw: 0 when not loaded, not checked for
    /// [`plausible`].
    pub object: usize,
}

impl Entry {
    /// Decode the first [`ENTRY_OBJECT`] + 8 bytes of an entry; `None` when
    /// `b` is shorter.
    pub fn decode(b: &[u8]) -> Option<Self> {
        let u32_at = |o: usize| -> Option<u32> { b.get(o..o + 4)?.try_into().ok().map(u32::from_le_bytes) };
        let u64_at = |o: usize| -> Option<u64> { b.get(o..o + 8)?.try_into().ok().map(u64::from_le_bytes) };
        Some(Self {
            key: u32_at(ENTRY_KEY)?,
            file_offset: u32_at(ENTRY_FILE_OFFSET)?,
            size: u32_at(ENTRY_SIZE)?,
            object: usize::try_from(u64_at(ENTRY_OBJECT)?).ok()?,
        })
    }
}

/// `(record count, entries array)` of the manager pointed to by `slot`, or
/// `None` while the table is not there yet.
///
/// `slot` is the image address that holds the manager pointer, so this is the
/// reading that starts from a static-info slot rather than from a manager
/// already in hand. The manager pointer and the entries array both have to be
/// [`plausible`]; the count is handed back raw, because what a caller may cap
/// it at is the caller's policy and not this module's.
#[cfg(windows)]
pub fn view(slot: usize) -> Option<(u32, usize)> {
    view_of(crate::safe::read_ptr(slot).filter(|m| plausible(*m))?)
}

/// The same pair, read out of a manager address the caller already holds.
///
/// Read **together and on every pass**, never cached: the count published when
/// a table first appears is not the count for the rest of the session - records
/// get registered later - and a cached array pointer beside a fresh count is
/// the worst of both.
#[cfg(windows)]
pub fn view_of(mgr: usize) -> Option<(u32, usize)> {
    let count = count(mgr)?;
    let entries = crate::safe::read_ptr(mgr.checked_add(MGR_ENTRIES)?).filter(|r| plausible(*r))?;
    Some((count, entries))
}

/// The record count alone, for the one caller (the record loader's hook) that
/// must read it before anything else.
#[cfg(windows)]
pub fn count(mgr: usize) -> Option<u32> {
    crate::safe::read::<u32>(mgr.checked_add(MGR_COUNT)?)
}

/// The three readings of one record entry's object pointer, kept apart
/// because every caller counts them differently.
///
/// A null pointer is the **normal** reading for a record the game has not
/// parsed yet, or has parsed and evicted again (every table is lazy on
/// 26949954), so flattening it into the same answer as a failed read would
/// turn an ordinary state into a reported fault.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// The pointer would not read, or it holds something that is not a
    /// pointer the game wrote ([`plausible`] said no). Callers charge both to
    /// the same counter: either way the array is not what this build thinks
    /// it is.
    Unreadable,
    /// The pointer is null: nothing is parsed into it right now.
    Empty,
    /// A record object, safe to use as a base for field reads - for as long
    /// as the game keeps it (see the module docs on eviction).
    Loaded(usize),
}

/// Read record `idx`'s object pointer out of the entries array at `entries`.
///
/// The order of the three checks is read, then null, then [`plausible`]. An
/// entry address that would wrap answers [`Slot::Unreadable`] instead of
/// wrapping to some other address and reading that.
#[cfg(windows)]
pub fn slot(entries: usize, idx: usize) -> Slot {
    let Some(at) = entry_at(entries, idx).and_then(|e| e.checked_add(ENTRY_OBJECT)) else {
        return Slot::Unreadable;
    };
    match crate::safe::read::<usize>(at) {
        None => Slot::Unreadable,
        Some(0) => Slot::Empty,
        Some(p) if plausible(p) => Slot::Loaded(p),
        Some(_) => Slot::Unreadable,
    }
}

/// Is there an object in record entry `idx`? `Some(pointer)` when it holds a
/// non-null one, `None` when it is empty or would not read.
///
/// **This does not apply [`plausible`]**, and that is the difference from
/// [`slot`]: it exists for the cheap "has the table finished loading" counters,
/// which read one pointer per entry, compare it against zero and never use it
/// as a base. A caller that is going to read fields through the pointer wants
/// [`slot`] instead.
#[cfg(windows)]
pub fn record(entries: usize, idx: usize) -> Option<usize> {
    let at = entry_at(entries, idx)?.checked_add(ENTRY_OBJECT)?;
    crate::safe::read::<usize>(at).filter(|&p| p != 0)
}

/// Record `idx`'s key, read off the entry, loaded or not. `Some(0)` is an
/// index the table holds no record at.
#[cfg(windows)]
pub fn key(entries: usize, idx: usize) -> Option<u32> {
    crate::safe::read::<u32>(entry_at(entries, idx)?.checked_add(ENTRY_KEY)?)
}

/// Record `idx`'s file offset in the table body.
#[cfg(windows)]
pub fn file_offset(entries: usize, idx: usize) -> Option<u32> {
    crate::safe::read::<u32>(entry_at(entries, idx)?.checked_add(ENTRY_FILE_OFFSET)?)
}

/// Record `idx`'s size in bytes: on 26949954 also the size of the one-record
/// stream the lazy accessor hands the loader for it (a boot whole-table
/// stream is the table body's size instead).
#[cfg(windows)]
pub fn record_size(entries: usize, idx: usize) -> Option<u32> {
    crate::safe::read::<u32>(entry_at(entries, idx)?.checked_add(ENTRY_SIZE)?)
}

/// Longest record name [`name`] reads.
pub const NAME_MAX: usize = 128;

/// Record `idx`'s name, read off its entry, loaded or not: the entry's name
/// object at `+0x08`, whose first qword is the string's address
/// (`[[entry+8]]`). Since 26949954 the parsed record no longer carries its
/// name (the `stringKey` field is gone from every `*Info` class), so this is
/// the only place a running game holds it. **Unverified in game**: that the
/// string is NUL-terminated (the table header stores it length-prefixed), so
/// anything that is not a plain identifier is refused rather than trusted.
#[cfg(windows)]
pub fn name(entries: usize, idx: usize) -> Option<String> {
    let obj = crate::safe::read_ptr(entry_at(entries, idx)?.checked_add(ENTRY_NAME)?).filter(|p| plausible(*p))?;
    let chars = crate::safe::read_ptr(obj).filter(|p| plausible(*p))?;
    crate::safe::read_cstr(chars, NAME_MAX).filter(|s| crate::gimmick::is_identifier(s))
}

/// Record `idx`'s whole entry in one guarded read.
#[cfg(windows)]
pub fn entry(entries: usize, idx: usize) -> Option<Entry> {
    let mut b = [0u8; ENTRY_OBJECT + 8];
    crate::safe::read_into(entry_at(entries, idx)?, &mut b).then_some(())?;
    Entry::decode(&b)
}

/// The expiry [`pin`] stamps: later than any clock the game will reach, so
/// the sweep never finds the object expired.
pub const PINNED: u64 = 0x7FFF_FFFF_FFFF_FFFF;

/// How long [`pin`] waits between stamping and re-reading: long enough for a
/// sweep that read the old expiry just before the stamp to have finished
/// destroying the object (the sweep visits a sixtieth of the entries per
/// tick and destroys inline).
pub const PIN_SETTLE_MS: u64 = 50;

/// Keep the parsed objects of `candidates` (`(index, object)` pairs, as just
/// read through [`slot`]) alive for a write from another thread, and return
/// the ones that are still there.
///
/// **Why.** On 26949954 the game's sweep destroys a parsed object once its
/// expiry (`entry+0x28`, ms) is at or before its clock, and nulls the entry.
/// A plugin thread that read an object pointer and then writes into the
/// object races that sweep: if the record expires in between, the write lands
/// in freed memory. So, before any such write:
///
/// 1. write [`PINNED`] into each candidate's expiry. The entry array is
///    permanent (built from the table header at load, never freed), so the
///    stamp itself is a write into memory that cannot go away; the game puts
///    `now + 30 s` back there on the record's next access, so the only side
///    effect is that a record nothing touches again stays loaded;
/// 2. wait [`PIN_SETTLE_MS`], so a sweep that read the old expiry before the
///    stamp has finished with the entry;
/// 3. re-read each object pointer and keep only the candidates whose entry
///    still holds the same non-null pointer.
///
/// This is a best-effort guard against eviction, not a game-side lock.
/// Callers must recheck the slot, stamp and key immediately before writing.
/// A normal access may replace the stamp, in which case we skip this pass.
///
/// Blocks the calling thread for [`PIN_SETTLE_MS`] when there is anything to
/// pin, so it is for the plugin's own threads, never a game thread.
///
/// # Safety
/// The caller must supply a live permanent entry array and indices checked
/// against its count. The game must permit updating these expiry fields.
#[cfg(windows)]
pub unsafe fn pin(entries: usize, candidates: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut stamped: Vec<_> = candidates.iter().copied().filter(|&(idx, obj)| {
        let Some(at) = entry_at(entries, idx).and_then(|e| e.checked_add(ENTRY_EXPIRY)) else { return false };
        if !plausible(obj) || record(entries, idx) != Some(obj) { return false; }
        // SAFETY: callers pass indices bounded by the table count. This is
        // the expiry field of the permanent entry, not of the evictable object.
        unsafe { crate::safe::write(at, PINNED) }
    }).collect();
    if !stamped.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(PIN_SETTLE_MS));
        stamped.retain(|&(idx, obj)| still_pinned(entries, idx, obj));
    }
    stamped
}

#[cfg(windows)]
pub fn still_pinned(entries: usize, idx: usize, obj: usize) -> bool {
    entry_at(entries, idx).and_then(|e| e.checked_add(ENTRY_EXPIRY))
        .and_then(crate::safe::read::<u64>) == Some(PINNED)
        && record(entries, idx) == Some(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn pin_requires_a_live_entry_and_the_same_stamp_and_object() {
        let mut entry = [0usize; ENTRY_STRIDE / 8];
        let obj = entry.as_ptr() as usize;
        entry[ENTRY_OBJECT / 8] = obj;
        let base = entry.as_mut_ptr() as usize;
        // SAFETY: this test owns the one-entry array and only passes index 0.
        assert!(unsafe { pin(base, &[(0, obj + 1)]) }.is_empty());
        assert_eq!(entry[ENTRY_EXPIRY / 8], 0);
        // SAFETY: same single-entry test allocation.
        assert_eq!(unsafe { pin(base, &[(0, obj)]) }, vec![(0, obj)]);
        entry[ENTRY_EXPIRY / 8] = 0;
        assert!(!still_pinned(base, 0, obj));
        entry[ENTRY_EXPIRY / 8] = PINNED as usize;
        entry[ENTRY_OBJECT / 8] = obj + 1;
        assert!(!still_pinned(base, 0, obj));
        std::hint::black_box(entry);
    }

    /// The band, at both ends. A null is not a pointer, the kernel half is not
    /// ours, and the top of the range is low enough that adding a struct offset
    /// to an accepted value cannot wrap.
    #[test]
    fn plausible_rejects_null_and_the_kernel_half() {
        assert!(!plausible(0));
        assert!(!plausible(0xFFFF), "below the lowest mappable page");
        assert!(plausible(0x10000), "the first accepted address");
        assert!(plausible(0x1_4000_0000), "the image");
        assert!(plausible(0x0020_0000_0000), "the heap");
        assert!(!plausible(0x7FFF_FFFF_0000), "the first rejected address");
        assert!(!plausible(usize::MAX));
    }

    /// Adding any offset a record walk can produce to an accepted pointer stays
    /// inside `usize`. This is why the predicate's ceiling is where it is.
    #[test]
    fn an_accepted_pointer_plus_a_record_offset_cannot_wrap() {
        for p in [0x10000usize, 0x1_4000_0000, 0x7FFF_FFFE_FFFF] {
            assert!(plausible(p));
            // The widest index any caller walks is a `u32` count, so the widest
            // byte offset is `u32::MAX * ENTRY_STRIDE`, plus the widest field.
            let widest = (u64::from(u32::MAX) * ENTRY_STRIDE as u64) as usize + 0x1000;
            assert!(p.checked_add(widest).is_some(), "0x{p:X} + 0x{widest:X} wrapped");
            assert!(entry_at(p, u32::MAX as usize).is_some());
        }
    }

    /// The stride and the fields, which the getter's `lea rdi,[rbp*2]; add
    /// rdi,rbp; shl rdi,4; add rdi,[rsi+0x18]` and `cmp qword [rdi+0x20],0`
    /// and the accessor's `mov eax,[r10+0x10]` / `[r10+0x14]` pin.
    #[test]
    fn entries_are_48_bytes_with_the_object_at_0x20() {
        assert_eq!(entry_at(0x1000, 0), Some(0x1000));
        assert_eq!(entry_at(0x1000, 1), Some(0x1030));
        assert_eq!(entry_at(0x1000, 0x2A), Some(0x1000 + 0x2A * 48));
        assert_eq!(
            (ENTRY_KEY, ENTRY_NAME, ENTRY_FILE_OFFSET, ENTRY_SIZE, ENTRY_OBJECT, ENTRY_EXPIRY),
            (0x00, 0x08, 0x10, 0x14, 0x20, 0x28)
        );
        assert_eq!(entry_at(usize::MAX - 8, 1), None);
        assert_eq!(entry_at(0x1000, usize::MAX), None);
    }

    /// An entry as the header parser `+0x1A50800` writes it: the key, the
    /// name object, offset and size, the file index, the object, the expiry.
    #[test]
    fn an_entry_decodes_field_by_field() {
        let mut b = [0u8; ENTRY_STRIDE];
        b[0..4].copy_from_slice(&1_001_081u32.to_le_bytes());
        b[8..16].copy_from_slice(&0x2_0000_1000u64.to_le_bytes());
        b[0x10..0x14].copy_from_slice(&0x0012_3400u32.to_le_bytes());
        b[0x14..0x18].copy_from_slice(&0x2F5u32.to_le_bytes());
        b[0x18] = 3;
        b[0x20..0x28].copy_from_slice(&0x2_0000_8000u64.to_le_bytes());
        b[0x28..0x30].copy_from_slice(&123_456u64.to_le_bytes());
        assert_eq!(
            Entry::decode(&b),
            Some(Entry { key: 1_001_081, file_offset: 0x0012_3400, size: 0x2F5, object: 0x2_0000_8000 })
        );
        assert_eq!(Entry::decode(&b[..ENTRY_OBJECT + 7]), None, "too short is no entry, not a panic");
        assert_eq!(Entry::decode(&[]), None);
    }

    /// The manager offsets, as the getter (`cmp edx,[rcx+0x20]`, `add
    /// rdi,[rsi+0x18]`) reads them on 26949954. A typo in either is a table
    /// walked at the wrong place.
    #[test]
    fn the_manager_offsets_are_the_26949954_ones() {
        assert_eq!(MGR_ENTRIES, 0x18);
        assert_eq!(MGR_COUNT, 0x20);
    }
}
