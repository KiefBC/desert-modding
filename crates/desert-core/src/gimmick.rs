//! Pure byte logic for the `gimmickinfo` table: record headers, resource-output
//! lists, yield multiplication, and finding the game's record loader and the
//! global slots its data-table managers live in.
//!
//! The gatherer subsystem of `DesertTooling.asi` hooks the loader and rewrites
//! the raw table bytes in memory just before the game parses each record, which
//! is what made it a drop-in replacement for the on-disk offset-patch packs
//! it superseded: the same edits, but computed from the bytes instead of from a
//! build-specific offset list.
//!
//! Everything here is a pure function over a byte slice, so it compiles and is
//! unit tested natively on Linux (see the cfg-gating note in README.md). It must
//! never panic on arbitrary input: the game calls it with whatever the loader
//! hands us.
//!
//! # Format (verified in Ghidra against Steam build 25116796, and unchanged
//! through 25246367)
//!
//! The table body is a flat sequence of records with no header at all. Each
//! record starts `u32 key`, `u32 name_len`, `name_len` ASCII bytes, `0x00`,
//! then its fields. **On 26361232 the header changed shape**: `u32 name_len`,
//! the name with no terminator, `u32 key`, `0x00`, `u32 path_len`, a prefab
//! path, a `u8` flag; see [`HeaderShape`]. **On 26949954 it changed again**:
//! `u32 key`, `u32` the record's own index, `0x00`, the path and the flag, the
//! name moved into the table header (`u16 count`, then per record `u32 key,
//! u32 name_len, name, u32 offset, u32 size`). Everything after the header
//! (the output lists and their blocks) is found by signature, which carried
//! every build until 26949954 made the blocks variable-length (below). The
//! body in the game's archive (`gamedata/binarystaticinfo__/bin/gimmickinfo.staticinfobody`,
//! which `crates/tools` reads) is byte-identical to what the game loads into
//! memory.
//!
//! Inside a gather record, resource outputs are stored as one or more lists: a
//! `u32 count` followed by `count` blocks (`DropInfoData` on disk). **Since
//! 26949954 a block has no fixed length**: its three condition fields
//! (`ownerCondition`, `playerCondition`, `gimmickCachedTargetCondition`)
//! went from `u16` row indices to serialised objects, one byte `0` when
//! absent and a variable-length structure after a `1` when present. So a
//! block is a fixed head, a variable middle and a fixed tail, and the tail is
//! found by searching forward for it ([`block_at`]):
//!
//! ```text
//! head (BLOCK_HEAD bytes)
//!   +0   u8   1           the list entry is present
//!   +1   u32  item        keyRaw, low dword: the item key
//!   +5   u32  0           keyRaw, high dword; zero on gather blocks
//!   +9   u8   kind        dropResultType; 0 = item
//! middle (BLOCK_MIN_MIDDLE bytes and up)
//!        3 x condition    0, or 1 and the condition's own bytes
//!        u32  tag         dropTagNameHash
//!        u64  percent     \ 0 on gather blocks
//!        u64  subPercent  /
//! tail (BLOCK_TAIL bytes), offsets from the tail's start
//!   +0   u64  min         \ vanilla 1..=8
//!   +8   u64  max         /
//!   +16  u16  0xFFFF      enchantLevel
//!   +18  u32  item        the kind-0 value: the same item key again
//!   +22  u32  0           the list entry's own key; zero on gather blocks
//! ```
//!
//! On 26949954 the well's block is the shortest shape, 59 bytes (all three
//! conditions absent); `Dulse_01`'s are 76 (one present, 17 bytes).
//!
//! Through 26636972 the block was fixed-length, [`BLOCK_26636972`] bytes:
//!
//! ```text
//! +0    u8   flag       always 1
//! +1    u32  item       item id
//! +5    u32  0          padding, zero on all 896 blocks
//! +42   u64  min        \ vanilla 1..=8
//! +50   u64  max        /
//! +58   u16  0xFFFF     literal FF FF (enchantLevel)
//! +60   u8   0          new on 26636972, unnamed; 0 on all 904 blocks
//! +61   u32  item       the same item id again          (+60 through 26480954)
//! +65   u32  0          padding, zero on all 904 blocks (+64 through 26480954)
//! ```
//!
//! **26636972 inserted one byte** into every on-disk `DropInfoData`, right
//! after the `FF FF`, so the block is 69 bytes and the second item copy and
//! its pad moved by one; everything at or before `+58` did not move. With the
//! old 68/60 the detector finds 0 lists in the 26636972 body; with 69/61 it
//! finds 581 lists / 904 blocks, the old population. The parsed block object
//! is unchanged (min `+0x20`, max `+0x28`, the new byte at `+0x61`). The
//! offsets in the 2026-09-12 note below are the 68-byte ones of that day.
//!
//! **Corrected 2026-09-12.** This diagram, [`ITEM_AT`] and the tail item offset all
//! had the item id 4 bytes too high (at `+5` and `+64`, which are the two zero
//! pads), and so did the block builders in this file's own tests and in
//! `crates/desert-core/tests/props.rs`, which is why nothing caught it. Confirmed over
//! **all 896** output blocks of build 25246367's clean table: `u32@+1 != 0`
//! 896/896, `u32@+1 == u32@+60` 896/896, `u32@+5 == 0` 896/896, `u32@+64 == 0`
//! 896/896. The min, the max, the block length and the `FF FF` were unaffected, so
//! [`multiply`], which writes only the two scalars, was never wrong; what was
//! wrong is [`OutputBlock::item`], always read as 0, and so every item id
//! `desert_harvest::gatherer::remember` stored and `hook::reapply` cross-checks
//! against. See `docs/findings/2026-09-12-water-wells.md` section 5.
//!
//! That signature (count 1..=64, every block valid, `1 <= min <= max <=`
//! [`MAX_QTY`]) was cross-checked offline against the whole table: inside the
//! 275 gather records the old offset pack edited it found exactly the 587
//! blocks the pack touched, and nothing else: no false positives. On
//! 26361232 `multiply` doubles every block of every `collect` row and nothing
//! else (`tests/gimmick_real.rs`, against the archive's table).
//!
//! # The loader
//!
//! The record loader is RVA `0x3E7730` on build 26949954 (`0x3DC7F0` on
//! 26636972, `0x3D9280` on 26480954, `0x3d89a0` on 26345091, `FUN_14038ba40`
//! on 25477059). Its prologue is shared by other static-info tables' copies of
//! the loader template, so it cannot be signature-scanned directly.
//! [`resolve_record_loader_for`] instead goes through its caller, the table's
//! **accessor function**, one of 139 lazy-load copies of another template; the
//! copy for `gimmickinfo` is the one whose `lea r8,[rip+disp]` points at the C
//! string `"gimmickinfo\0"` (that string occurs exactly once in the exe).
//!
//! # Getters, accessors and slots (build 26949954)
//!
//! 26949954 rewrote the static-info system: a table can be loaded **lazily,
//! one record at a time, and evicted** 30 s after its last access (see
//! [`crate::manager`]). That is the path this section describes and the scan
//! walks; it is not the only one. On both launches of 2026-11-29 the game
//! parsed `gimmickinfo`, `FactionNode` and `dropsetinfo` whole at boot,
//! through the same record loaders, from one stream over the table body
//! with the cursor at each record's file offset, and the lazy path was not
//! seen to run for them afterwards. Each table has one **getter** (manager and index in,
//! parsed object out), which bounds-checks the index, parses the record on a
//! miss by calling the table's **accessor function**, and restamps the
//! record's expiry. The accessor names the table, reads that one record's
//! bytes out of the table file and calls the record loader on them. The
//! addresses are `gimmickinfo`'s, to be read beside a disassembly and never
//! relied on:
//!
//! ```text
//! caller (1259 of the 1417 `E8` calls to gimmickinfo's getter)
//!   48 8B 0D rel32        mov  rcx,[rip+slot]     <- the manager slot (+73F2200)
//!   E8 rel32              call +3ead20            ; the getter
//!
//! getter +3ead20  (mgr = rcx, idx = edx)
//!   48 89 5C 24 08 48 89 6C 24 18 48 89 74 24 20 57 48 83 EC 30
//!   8B EA 48 8B F1        mov ebp,edx; mov rsi,rcx
//!   3B 51 20              cmp edx,[rcx+0x20]      ; record count, manager+0x20
//!   ...  lea rdi,[rbp*2]; add rdi,rbp; shl rdi,4; add rdi,[rsi+0x18]
//!   ...  cmp qword [rdi+0x20],0                   ; entries at +0x18, 48 bytes, object at +0x20
//!   +cb  E8 rel32         call +3ecff0            ; the accessor function, on a miss
//!
//! accessor function +3ecff0  (mgr = rcx, status* = rdx, idx = r8w)
//!   +00  48 89 5C 24 10 55 56 57 ... mov rbp,rsp; sub rsp,0x70
//!        movzx r15d,r8w; mov rsi,rdx; mov r14,rcx; entry = [rcx+0x18] + idx*48
//!        cmp [entry],0 (no record)  [rsp+0x20] = entry.size  [rsp+0x28] = entry.offset
//!   +69  4D 8B 09         mov  r9,[r9]            <- the head
//!        4C 8D 05 rel32   lea  r8,[rip+name]      ; -> "gimmickinfo"
//!        49 8B 56 10      mov  rdx,[r14+0x10]     ; end of the head
//!        48 8D 4D 50      lea  rcx,[rbp+0x50]     <- the tail
//!        E8 rel32         call file-load          ; reads entry.size bytes at entry.offset
//!   ...  the stream fill, rbp-relative (see "The stream layout")
//!        4C 8D 4D D0      lea  r9,[rbp-0x30]      <- the loader call
//!        45 0F B7 C7      movzx r8d,r15w
//!        48 8B D6         mov  rdx,rsi
//!        49 8B CE         mov  rcx,r14
//!        E8 rel32         call +3e7730            ; the loader
//! ```
//!
//! [`AccessorSites::scan`] walks the image **once** for two patterns at the
//! same time ([`crate::pattern::find_all_multi`]): the getter's prologue and
//! bounds check ([`GETTER_PATTERN`], [`CENSUS_GETTERS`] = 139 hits, every one
//! a getter) and the caller's `mov rcx,[rip+slot]; call rel32`
//! ([`CALL_PATTERN`], about 25,500 hits, almost none of them a getter call).
//! Each getter is followed to the first `call` within [`CALL_WINDOW`] whose
//! target has an accessor head in its first [`HEAD_WINDOW`] bytes (`+0xC0` to
//! `+0xCB` in, and the head `+0x66` to `+0x71` into the accessor, measured),
//! and each getter's **slot** is the vote of the call-pattern hits whose call
//! lands on it: they must all load one slot and there must be at least
//! [`MIN_SLOT_VOTES`] of them. `gimmickinfo` has 1259 such votes, 136 of the
//! 139 getters have at least one, and every vote cast is unanimous; the five
//! with fewer than two (`gamebalanceinfo`, `sheetmusicinfo`, `KeyMap` with
//! none, `ValidScheduleAction`, `materialrelationinfo` with one) are
//! unreachable by slot, their tables reachable only by loader.
//!
//! The head comes in two encodings ([`ACCESSORS`]), with [`CENSUS_SITES`]
//! copies each: `lea r8,[rip+name]` names the table directly (122), `mov
//! r8,[rip+cell]` through a pointer **cell** holding the name's **virtual
//! address** (17), which is the only reason [`resolve_manager_slot_based`]
//! needs an `image_base` at all. A second accessor shape, with `mov
//! rdx,[rsi+0x10]` and the tail `lea rcx,[rbp+0x67]`, loads a whole table at
//! once for the 140 tables that are also (or only) read eagerly; it has no
//! getter and the scan never reaches it. It is presumably what fills the
//! whole-table streams the loader hooks saw at boot (above); that link has
//! not been checked in the disassembly.
//!
//! **History.** On 26636972 the slot was loaded *inside* the getter (`mov
//! rcx,[rip+slot]; cmp r8d,[rcx+0x28]`, 159 getters, one to four per
//! accessor), the head was `xor r9d,r9d; lea|mov r8,name; mov rdx,[rcx+0x8]`
//! 0x30 or 0x31 bytes in with the tail `lea rcx,[rbp+0x40]`, 151 accessors
//! (131 `lea`, 20 `mov`), and a table was parsed once, whole, out of one
//! stream holding its whole body. Through 26480954 there were no getters:
//! each accessor was a run inside a larger function, with its slot load (`mov
//! rbx,[rip+slot]; cmp r32,[rbx+0x8]`) within 0x60 bytes *before* an inline
//! head in four encodings (`45 33 C9` and `45 31 C9`, each with `lea` or
//! `mov`), a tail `lea rcx,[r11+0x10]` (`lea rcx,[rsp+0x70]` through
//! 25477059), an rsp-relative stream fill and a 12-byte loader prologue
//! ending `push rbp; push rsi`. That was 154 copies on 26345091 through
//! 26480954 and 149 through 25477059.
//!
//! # The loader call
//!
//! The call to the loader is read by [`parse_loader_call`] over a small
//! grammar rather than matched as one pattern, because its run-up is where
//! instruction scheduling moves things:
//!
//! ```text
//!   4C 8D 4D d8                                lea   r9,[rbp+d8]   the stream object
//!   [44|45 0F B7 C0+r | 44|45 8B C0+r | 44|45 0F B6 C0+r]   index into r8d (optional)
//!   48|49 8B D0+r                              mov   rdx,r64       the status pointer
//!   48|49 8B C8+r                              mov   rcx,r64       the manager
//!   E8 rel32                                   call  the loader
//! ```
//!
//! It is searched forward from the accessor's own file-load `call`, at most
//! [`B_WINDOW`] bytes and never past the next accessor head, and its target
//! must open with [`LOADER_PREFIX`]. On 26949954 all 139 have one, 138 of
//! them 0x88 bytes past the file-load call and one 0x95; two (as on every
//! build since 26361232) land on a `jmp` thunk rather than a loader, so 137
//! resolve. A table whose call is missing is an error for that table only,
//! and for `gimmickinfo` the gatherer treats it as fatal.
//!
//! # The stream layout
//!
//! The loader's fourth argument is a stream object the accessor builds on its
//! own frame at `[rbp+d8]` (the `lea r9` above) just before the call, and the
//! gatherer reads three of its fields: the buffer's address, its size and the
//! cursor. Through 25477059 they were at `+0x10`/`+0x18`/`+0x1c`; since
//! 26361232 the object has two more zeroed qwords and they are at
//! `+0x20`/`+0x28`/`+0x2c`, which read the hook a zero buffer and a zero size
//! for a whole dry run before anyone noticed. So the offsets are read off the
//! accessor's fill sequence ([`parse_stream_fill`], [`AccessorSites::stream_fill`])
//! rather than assumed. On 26949954 the offsets are still
//! [`StreamLayout::NEW`], but what they hold changed: the buffer holds **one
//! record** (the file-load call read `entry.size` bytes at `entry.offset`), the
//! size is that record's size, and the cursor is stored as a register holding
//! zero ([`CursorFill::Register`]) where through 26636972 it was loaded from the
//! entry's file offset ([`CursorFill::FileOffset`]).
//!
//! # The manager slot
//!
//! [`resolve_manager_slot`] returns the **RVA** of the slot a named table's
//! callers load, so the looter carries no addresses as constants. It scans
//! without an image base, so it reaches only the `lea` accessors;
//! [`resolve_manager_slot_based`] is handed one and reaches both encodings,
//! `FactionNode` and `Skill` included. [`resolve_manager_slot`] is deliberately
//! left without one rather than being made a wrapper with an extra argument:
//! the looter calls it on every startup and has no image base to hand at that
//! point, and the tables it asks about are all `lea` copies.

use crate::pattern::Pattern;

/// Bytes per resource-output block through 26636972 (68 through 26480954;
/// see the module docs). History only: blocks have no fixed length since
/// 26949954.
pub const BLOCK_26636972: usize = 69;
/// Bytes of a block's fixed head: the present flag, `keyRaw` and the kind.
pub const BLOCK_HEAD: usize = 10;
/// Offset of the `u32` item id inside a block, `keyRaw`'s low dword.
/// Immediately after the flag byte, and followed by four bytes of zero
/// padding at [`PAD_AT`], which is where this constant wrongly pointed until
/// 2026-09-12 (see the module docs).
pub const ITEM_AT: usize = 1;
/// The four bytes after the item id, `keyRaw`'s high dword. Zero on every
/// gather block; the signature only requires it to agree with
/// [`TAIL_PAD_AT`].
pub const PAD_AT: usize = ITEM_AT + 4;
/// Offset of the block's kind byte, `dropResultType` (0 = an item).
pub const KIND_AT: usize = 9;
/// Fewest bytes between the head and the tail: three absent conditions, the
/// tag hash, `percent` and `subPercent`.
pub const BLOCK_MIN_MIDDLE: usize = 3 + 4 + 8 + 8;
/// Bytes of a block's fixed tail: min, max, `FF FF`, the item again, the
/// entry key.
pub const BLOCK_TAIL: usize = 26;
/// Offset of the `u64` minimum from the tail's start.
pub const TAIL_MIN_AT: usize = 0;
/// Offset of the `u64` maximum from the tail's start.
pub const TAIL_MAX_AT: usize = 8;
/// Offset of the `FF FF` (`enchantLevel`) from the tail's start.
pub const TAIL_ENCHANT_AT: usize = 16;
/// Offset of the block's second copy of the item id from the tail's start.
/// The signature demands the two copies agree, which is what makes either of
/// them usable as an identity check against a parsed block object later (the
/// parsed block carries the item id at `block+0x80` since 26949954,
/// `block+0x68` before; the parsed list entry's `entry+0x08` is *not* a
/// second copy of it: that field is the raw block's [`TAIL_PAD_AT`], which
/// reads zero on every gather block). On the fixed blocks through 26636972
/// this copy was at block `+61` (`+60` through 26480954).
pub const TAIL_ITEM_AT: usize = 18;
/// The second of the two pads, from the tail's start. See [`PAD_AT`].
pub const TAIL_PAD_AT: usize = TAIL_ITEM_AT + 4;
/// The shortest block: [`BLOCK_HEAD`] + [`BLOCK_MIN_MIDDLE`] + [`BLOCK_TAIL`].
pub const BLOCK_MIN: usize = BLOCK_HEAD + BLOCK_MIN_MIDDLE + BLOCK_TAIL;
/// The longest block the tail search looks across. The longest gather block
/// on 26949954 is far shorter; the bound is what keeps a false head from
/// costing more than this.
pub const BLOCK_MAX: usize = 0x400;

/// Largest plausible block count in one output list. Vanilla lists are far
/// smaller; the bound is what keeps the scanner from walking off a random `u32`.
pub const MAX_COUNT: u32 = 64;
/// Largest plausible yield. Vanilla min/max are 1..=8.
pub const MAX_QTY: u64 = 100_000;


/// Bytes [`crate::hook`] steals from the `gimmickinfo` loader's prologue:
/// `mov [rsp+0x10],rbx; mov [rsp+0x18],rbp; push rsi; push rdi`, four whole
/// position-independent instructions, no RIP-relative operand, no branch, and
/// exactly [`crate::trampoline::MIN_STOLEN`]. 15 on 26636972 (`mov
/// [rsp+0x20],rbx; mov [rsp+0x10],rdx; mov [rsp+0x8],rcx`), 12 through
/// 26480954 (`...; push rbp; push rsi`).
pub const LOADER_STOLEN: usize = 12;
/// The bytes those 12 must be, checked before patching (a wrong patch is a
/// crash to desktop; a refusal is just a degraded plugin). Four of the 137
/// loaders open this way on 26949954, `gimmickinfo`'s among them.
pub const LOADER_PROLOGUE: [u8; LOADER_STOLEN] =
    [0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x6C, 0x24, 0x18, 0x56, 0x57];
/// What every loader of the template opens with, `mov [rsp+0x10],rbx`: the
/// check that a loader call's target **is** a loader. 137 of the 139 targets
/// on 26949954 (the other two are `jmp` thunks); the next instruction already
/// differs between them (`mov [rsp+0x20],r9` in 129, `mov [rsp+0x18],rbp` in
/// 7, `mov [rsp+0x18],r8d` in 1). It was the 10 bytes `mov [rsp+0x20],rbx;
/// mov [rsp+0x10],rdx` on 26636972. [`LOADER_PROLOGUE`] is the stricter check
/// a hook makes before patching one.
pub const LOADER_PREFIX: [u8; 5] = [0x48, 0x89, 0x5C, 0x24, 0x10];

/// One encoding of the accessor function's head: `mov r9,[r9]`, the table
/// name into `r8`, `mov rdx,[r14+0x10]`. What follows is the tail, which
/// [`parse_accessor_tail`] reads.
struct Accessor {
    /// Short name for the two bytes that vary, used in the error messages.
    label: &'static str,
    /// The head bytes, [`A_HEAD_LEN`] of them, from the `mov r9,[r9]` through
    /// the `mov rdx,[r14+0x10]`.
    head: &'static str,
    /// `true` when the RIP target is a pointer **cell** holding the name's
    /// virtual address (`mov r8,[rip+cell]`), `false` when the target is the
    /// name string itself (`lea r8,[rip+name]`).
    indirect: bool,
}

/// The lazy accessor head in both encodings the compiler emits on 26949954,
/// with each one's copy count beside it ([`CENSUS_SITES`]).
///
/// [`A_DISP_AT`] and [`A_RIP_AT`] hold for both: they differ only in the
/// opcode byte that chooses `lea` over `mov`.
const ACCESSORS: [Accessor; 2] = [
    Accessor { label: "lea r8", head: "4D 8B 09 4C 8D 05 ?? ?? ?? ?? 49 8B 56 10", indirect: false }, // 122
    Accessor { label: "mov r8", head: "4D 8B 09 4C 8B 05 ?? ?? ?? ?? 49 8B 56 10", indirect: true },  // 17
];
/// The labels of [`ACCESSORS`], in order, for a census printed by a caller.
pub const ACCESSOR_LABELS: [&str; 2] = [ACCESSORS[0].label, ACCESSORS[1].label];
/// Length of every accessor head; the tail starts here.
pub const A_HEAD_LEN: usize = 14;
/// Offset of the disp32 within an accessor hit, and the length of the
/// name-loading instruction from the hit (RIP is the address of the *next*
/// instruction).
const A_DISP_AT: usize = 6;
const A_RIP_AT: usize = 10;
/// How far into an accessor function its head may start. 0x68 to 0xA6 on
/// 27311695. Whole-table copies start at 0xD4 or later.
pub const HEAD_WINDOW: usize = 0xB0;

/// The getter's prologue and bounds check: `mov [rsp+8],rbx; mov
/// [rsp+0x18],rbp; mov [rsp+0x20],rsi; push rdi; sub rsp,0x30; mov ebp,edx;
/// mov rsi,rcx; cmp edx,[rcx+0x20]`, the two register moves wildcarded. The
/// compare is the record count at [`crate::manager::MGR_COUNT`]. Exactly
/// [`CENSUS_GETTERS`] hits on 26949954, every one a getter.
pub const GETTER_PATTERN: &str =
    "48 89 5C 24 08 48 89 6C 24 18 48 89 74 24 20 57 48 83 EC 30 8B ?? 48 8B ?? 3B 51 20";
/// Length of [`GETTER_PATTERN`]; the entry-layout code and the `call` are
/// searched for after it.
const GETTER_LEN: usize = 28;
/// How far past the start of a getter its `call` to the accessor may sit.
/// 0xC0 to 0xCB on 26949954 (0xCB in 113 of the 139). Every `E8` in the
/// window is tried in order and the first that lands on an accessor head is
/// taken: the getter makes three other calls before it.
pub const CALL_WINDOW: usize = 0x100;

/// A caller handing a getter its manager: `mov rcx,[rip+slot]; call rel32`.
/// The second pattern of the scan's one walk; each hit whose call lands on a
/// getter is one vote for that getter's slot.
pub const CALL_PATTERN: &str = "48 8B 0D ?? ?? ?? ?? E8 ?? ?? ?? ??";
/// Offset of the slot load's disp32 and of the next instruction (its RIP),
/// and of the call's rel32 and the end of the pair.
const CALL_SLOT_DISP_AT: usize = 3;
const CALL_SLOT_RIP_AT: usize = 7;
const CALL_REL_AT: usize = 8;
const CALL_LEN: usize = 12;
/// Fewest unanimous votes a slot is accepted on. On 26949954 three getters
/// have no caller of that shape and two have one (`ValidScheduleAction`,
/// `materialrelationinfo`), so 134 of the 139 settle; every vote cast is
/// unanimous, and the tables the plugin reads have over a hundred each.
pub const MIN_SLOT_VOTES: usize = 2;

/// Getters on 27311695: one per [`GETTER_PATTERN`] hit, one per lazy accessor.
pub const CENSUS_GETTERS: usize = 141;
/// Lazy accessor functions on 27311695, per [`ACCESSORS`] encoding: 123
/// `lea`, 18 `mov`, 141 tables in all, each passing a different name.
pub const CENSUS_SITES: [usize; 2] = [123, 18];
/// [`CALL_PATTERN`] hits on 27311695 (`retarget census` prints the live
/// count); the cost of the vote, kept in memory for one scan.
pub const CENSUS_CALLS: usize = 25_507;

/// Cap on the hits collected per pattern. The real counts are 141 and about
/// 25,500; a scan that hits this cap has stopped being a census and the error
/// messages say so by printing the counts.
const MAX_SITES: usize = 1 << 20;

/// How an accessor's file-load call gets its first argument, the instruction
/// right after the head. The disp8 is carried but never constrained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessorTail {
    /// `48 8D 4D d8`: `lea rcx,[rbp+d8]`, every lazy copy on 26949954 (`d8`
    /// is `0x50`; `0x40` on 26636972). It was `lea rcx,[r11+0x10]` on
    /// 26345091 through 26480954 and `lea rcx,[rsp+0x70]` before that.
    RbpDisp8(u8),
}

/// Read the tail of an accessor: `b` starts right after the head. Returns the
/// shape and the offset of the file-load call's `E8` within `b`, or `None`
/// when `b` is not that shape (or too short to say).
pub fn parse_accessor_tail(b: &[u8]) -> Option<(AccessorTail, usize)> {
    match b {
        [0x48, 0x8D, 0x4D, d, 0xE8, ..] => Some((AccessorTail::RbpDisp8(*d), 4)),
        _ => None,
    }
}

/// One accessor function: where it starts, where its head is, which tail it
/// has and where the `E8` of its file-load call sits. All image offsets (RVAs
/// for an image laid out by RVA).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessorSite {
    /// Offset of the head, the `mov r9,[r9]`.
    pub at: usize,
    /// Offset of the accessor function, the target of its getter's `call`.
    pub func: usize,
    /// The tail [`parse_accessor_tail`] read.
    pub tail: AccessorTail,
    /// Offset of the file-load call's `E8`, where the search for the loader
    /// call starts.
    pub call_at: usize,
}

/// One getter: where it starts, the accessor function it calls, the entry
/// layout it indexes and the votes its callers cast for its slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Getter {
    /// Offset of the getter function, the [`GETTER_PATTERN`] hit.
    pub at: usize,
    /// Offset of the accessor function its `call` reaches.
    pub accessor: usize,
    /// The manager entry layout the getter's own lookup encodes
    /// ([`parse_getter_entries`]), `None` when it does not parse.
    pub entries: Option<EntryLayout>,
    /// `(slot RVA, callers loading it)` over every [`CALL_PATTERN`] hit
    /// whose call lands on this getter, most votes first.
    pub votes: Vec<(usize, usize)>,
}

impl Getter {
    /// The slot this getter's callers agree on: unanimous, with at least
    /// [`MIN_SLOT_VOTES`] votes.
    pub fn slot(&self) -> Result<usize, String> {
        match self.votes.as_slice() {
            [(slot, n)] if *n >= MIN_SLOT_VOTES => Ok(*slot),
            [(slot, n)] => Err(format!(
                "the getter at +0x{:X} has {n} caller(s) loading slot +0x{slot:X}, fewer than {MIN_SLOT_VOTES}",
                self.at
            )),
            [] => Err(format!(
                "no `mov rcx,[rip+slot]; call` caller reaches the getter at +0x{:X}",
                self.at
            )),
            many => Err(format!(
                "the callers of the getter at +0x{:X} load {} different slots: {:x?}",
                self.at,
                many.len(),
                many.iter().take(4).collect::<Vec<_>>()
            )),
        }
    }

    /// Total votes cast.
    pub fn vote_count(&self) -> usize {
        self.votes.iter().map(|&(_, n)| n).sum()
    }
}

/// How a manager lays out its entries, as a getter indexes them: where the
/// entries pointer sits in the manager, bytes per entry and where the parsed
/// object pointer sits in one.
///
/// 138 of the 139 getters on 26949954 read [`EntryLayout::MANAGER`] (entries
/// at `+0x18`, 48 bytes, object at `+0x20`: `lea r,[x*2]; add r,x; shl r,4;
/// add r,[m+0x18]` ... `cmp qword [r+0x20],0`); one, `AIEventTableInfo`'s,
/// reads 56 bytes with the object at `+0x28` (`imul r,x,0x38`).
/// [`crate::manager`] reads only the first layout, so the resolvers refuse a
/// table whose getter encodes any other. On 26636972 it was 155 getters at
/// 24 bytes (object `+8`) and 4 at 32 (object `+0x10`), entries at `+0x20`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryLayout {
    /// Offset of the entries pointer inside the manager.
    pub entries: usize,
    /// Bytes per entry.
    pub stride: usize,
    /// Offset of the parsed object pointer inside an entry.
    pub object: usize,
}

impl EntryLayout {
    /// The layout [`crate::manager`] reads.
    pub const MANAGER: Self = Self {
        entries: crate::manager::MGR_ENTRIES,
        stride: crate::manager::ENTRY_STRIDE,
        object: crate::manager::ENTRY_OBJECT,
    };
}

/// The full register number of ModRM's r/m field under `rex`.
fn modrm_rm(rex: u8, m: u8) -> u8 {
    ((rex & 1) << 3) | (m & 7)
}

/// The full register number of ModRM's reg field under `rex`.
fn modrm_reg(rex: u8, m: u8) -> u8 {
    (((rex >> 2) & 1) << 3) | ((m >> 3) & 7)
}

/// The manager entry layout a getter's lookup encodes, read off `code`, the
/// bytes from the end of its bounds check to its `call` to the accessor.
///
/// The entries offset is the disp8 of the first `add r64,[b+d8]` (`REX.W 03
/// /r`, mod 01, no SIB); `r` is the entry register from there on. The object
/// offset is the disp8 of the first `cmp qword [r+d8],0` after it. The stride
/// is the `imm8` of an `imul r,x,imm8` before the `add`, or 48 for a `shl r,4`
/// before it that a `lea` scaling by 2 (`[x*2]` or `[x+x*2]`) precedes.
/// Anything else is `None`. Never panics.
pub fn parse_getter_entries(code: &[u8]) -> Option<EntryLayout> {
    let tail = |i: usize| code.get(i..).unwrap_or_default();
    let (at, reg, entries) = (0..code.len()).find_map(|i| match tail(i) {
        [rex @ 0x48..=0x4F, 0x03, m, d, ..] if m >> 6 == 1 && m & 7 != 4 => {
            Some((i, modrm_reg(*rex, *m), usize::from(*d)))
        }
        _ => None,
    })?;
    let before = code.get(..at)?;
    let at_before = |i: usize| before.get(i..).unwrap_or_default();
    let imul = (0..before.len()).find_map(|i| match at_before(i) {
        [rex @ 0x48..=0x4F, 0x6B, m, imm, ..] if m >> 6 == 3 && modrm_reg(*rex, *m) == reg => {
            Some(usize::from(*imm))
        }
        _ => None,
    });
    let shl4 = (0..before.len()).find(|&i| {
        matches!(at_before(i), [rex @ 0x48..=0x4F, 0xC1, m, 0x04, ..]
            if m >> 6 == 3 && (m >> 3) & 7 == 4 && modrm_rm(*rex, *m) == reg)
    });
    let lea2 = |end: usize| {
        (0..end).any(|i| {
            matches!(at_before(i), [rex @ 0x48..=0x4F, 0x8D, m, sib, ..]
                if m & 7 == 4 && m >> 6 == 0 && sib >> 6 == 1 && modrm_reg(*rex, *m) == reg)
        })
    };
    let stride = match (imul, shl4) {
        (Some(s), None) => s,
        (None, Some(s)) if lea2(s) => 48,
        _ => return None,
    };
    let after = code.get(at..)?;
    let object = (0..after.len()).find_map(|i| match after.get(i..).unwrap_or_default() {
        [rex @ 0x48..=0x4F, 0x83, m, d, 0x00, ..]
            if m >> 6 == 1 && (m >> 3) & 7 == 7 && m & 7 != 4 && modrm_rm(*rex, *m) == reg =>
        {
            Some(usize::from(*d))
        }
        _ => None,
    })?;
    Some(EntryLayout { entries, stride, object })
}

/// How the index reaches `r8d` inside a loader call, when it is set there at
/// all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexLoad {
    /// Nothing between `lea r9` and `mov rdx`.
    None,
    /// `44|45 0F B7 C0+r`: `movzx r8d,r16`, 113 of the 137 resolved loader
    /// calls on 26949954.
    Movzx,
    /// `44|45 0F B6 C0+r`: `movzx r8d,r8b`, 1 copy.
    MovzxByte,
    /// `44|45 8B C0+r`: `mov r8d,r32`, the tables indexed by a full `u32`, 23
    /// copies on 26949954.
    Mov,
}

/// One loader call as [`parse_loader_call`] read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoaderCall {
    /// What sits between the `lea r9` and the `mov rdx`.
    pub index: IndexLoad,
    /// The disp8 of `lea r9,[rbp+d8]`: where the stream object starts in the
    /// accessor's frame (`-0x30` on every copy on 26949954 and 26636972).
    pub r9_disp: i8,
    /// Offset of the call's `E8` from the start of the parsed bytes; the
    /// rel32 follows it.
    pub call_at: usize,
}

/// Read a call to the record loader at the start of `b`:
///
/// ```text
/// 4C 8D 4D d8                                   lea r9,[rbp+d8]
/// [44|45 0F B7 C0+r | 44|45 0F B6 C0+r | 44|45 8B C0+r]   optional index load into r8d
/// 48|49 8B D0+r                                 mov rdx,r64
/// 48|49 8B C8+r                                 mov rcx,r64
/// E8                                            call
/// ```
///
/// `None` for anything else. Never reads past `b`.
pub fn parse_loader_call(b: &[u8]) -> Option<LoaderCall> {
    let (r9_disp, rest) = match b {
        [0x4C, 0x8D, 0x4D, d, rest @ ..] => (*d as i8, rest),
        _ => return None,
    };
    let (index, rest) = match rest {
        [0x44 | 0x45, 0x0F, 0xB7, m, tail @ ..] if m & 0xF8 == 0xC0 => (IndexLoad::Movzx, tail),
        [0x44 | 0x45, 0x0F, 0xB6, m, tail @ ..] if m & 0xF8 == 0xC0 => (IndexLoad::MovzxByte, tail),
        [0x44 | 0x45, 0x8B, m, tail @ ..] if m & 0xF8 == 0xC0 => (IndexLoad::Mov, tail),
        _ => (IndexLoad::None, rest),
    };
    let rest = match rest {
        [0x48 | 0x49, 0x8B, m, tail @ ..] if m & 0xF8 == 0xD0 => tail,
        _ => return None,
    };
    let rest = match rest {
        [0x48 | 0x49, 0x8B, m, tail @ ..] if m & 0xF8 == 0xC8 => tail,
        _ => return None,
    };
    if rest.first() != Some(&0xE8) {
        return None;
    }
    Some(LoaderCall { index, r9_disp, call_at: b.len() - rest.len() })
}

/// How far past the accessor's file-load `E8` a loader call may **start**.
/// Measured on 26949954 over all 139 accessors: 0x88 (138) or 0x95 (1). It
/// was 0x7A or 0x7B on 26636972 and 0x74..0x7E on 26345091 through 26480954.
pub const B_WINDOW: usize = 0xC0;

/// Where the loader's fourth argument, the stream object, keeps the three
/// fields the gatherer reads: the buffer's address, its size and the cursor.
/// Offsets within the stream object, which lives in the accessor's frame at
/// `[rbp+r9_disp]` (`[rsp+r9_disp]` through 26480954).
///
/// `(0x10, 0x18, 0x1c)` through 25477059 (and, unmeasured, 26345091 and
/// 26356046); `(0x20, 0x28, 0x2c)` since 26361232, where the object grew by
/// 0x10 in front of the buffer pointer (two new zeroed qwords at
/// `+0x10`/`+0x18`). That move left the gatherer silently inert for one build,
/// which is why the layout is read off the accessor's own fill sequence
/// ([`parse_stream_fill`]) rather than assumed.
///
/// Through 26636972 the buffer was the whole table body and the cursor the
/// record's file offset. On 26949954 the lazy accessor's fill makes the
/// buffer the one record being loaded, the size its size and the cursor 0
/// ([`CursorFill`]), but the loader is also reached at boot with the old
/// whole-table shape at these same offsets (seen in game 2026-11-29), so a
/// hook has to read both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamLayout {
    /// `ptr`, the buffer.
    pub buf: u32,
    /// `u32`, the buffer's size.
    pub size: u32,
    /// `u32`, the read cursor at hook time.
    pub cursor: u32,
}

impl StreamLayout {
    /// The layout through build 25477059.
    pub const OLD: Self = Self { buf: 0x10, size: 0x18, cursor: 0x1C };
    /// The layout since build 26361232, unchanged on 26636972 and 26949954.
    pub const NEW: Self = Self { buf: 0x20, size: 0x28, cursor: 0x2C };
    /// Every layout seen so far, newest first: what a runtime probe tries when
    /// the fill sequence does not parse.
    pub const KNOWN: [Self; 2] = [Self::NEW, Self::OLD];
}

/// Where the stream's cursor comes from, as the fill sequence stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorFill {
    /// A dword load and store, `mov eax,[entry+d8]; mov [rbp+d8],eax`: the
    /// record's file offset in a whole-table buffer. Through 26636972 at
    /// every site the scan walks; on 26949954 at none of them, though a
    /// stream of this shape still reaches the loader at boot from a path the
    /// scan does not walk.
    FileOffset,
    /// A plain register store, `mov [rbp+d8],r32`, of a register the
    /// accessor zeroed: the cursor starts at 0 in a one-record buffer. On
    /// 26949954 (`mov [rbp-0x4],edi`, `edi` from `xor edi,edi`). The register
    /// being zero is not provable from the fill alone; the hook checks the
    /// live cursor is 0 (or, for a whole-table stream, the entry's offset).
    /// This says what *this accessor* fills, not what every call of the
    /// loader is handed.
    Register,
}

/// What [`parse_stream_fill`] read: the offsets, and what the cursor holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamFill {
    pub layout: StreamLayout,
    pub cursor: CursorFill,
}

/// `mov rax,[base]` with no displacement: an optional REX (`48`, or `49` for
/// `r8`..`r15`), `8B`, ModRM mod 00 reg `rax`. Returns `(base register as REX.B
/// and r/m, length)`. `rsp`/`rbp` r/m values (SIB, RIP) are not a holder.
fn holder_load(b: &[u8]) -> Option<((u8, u8), usize)> {
    match b {
        [rex @ (0x48 | 0x49), 0x8B, m, ..] if m & 0xF8 == 0x00 && !matches!(m & 7, 4 | 5) => {
            Some(((rex & 1, m & 7), 3))
        }
        _ => None,
    }
}

/// `mov eax,[base+d8]` or `mov eax,[base+index+d8]`: an optional REX without W
/// (`40`..`47`), `8B`, ModRM mod 01 reg `eax`, a SIB when r/m is 100, then the
/// disp8. Returns `(base as REX.B and r/m, disp8, length)`.
fn dword_load(b: &[u8]) -> Option<((u8, u8), u8, usize)> {
    let (rex, rest) = match b {
        [r @ 0x40..=0x47, rest @ ..] => (*r, rest),
        _ => (0, b),
    };
    let pre = b.len() - rest.len();
    match rest {
        [0x8B, 0x44, sib, d, ..] => Some(((rex & 1, sib & 7), *d, pre + 4)),
        [0x8B, m, d, ..] if m & 0xC0 == 0x40 && m & 0x38 == 0 && m & 7 != 4 => {
            Some(((rex & 1, m & 7), *d, pre + 3))
        }
        _ => None,
    }
}

/// `mov [rbp+d8],rax` (`48 89 45 d8`) when `wide`, else `mov [rbp+d8],eax`
/// (`89 45 d8`), at the start of `b`: its signed disp8.
fn rbp_store(b: &[u8], wide: bool) -> Option<i8> {
    match (wide, b) {
        (true, [0x48, 0x89, 0x45, d, ..]) | (false, [0x89, 0x45, d, ..]) => Some(*d as i8),
        _ => None,
    }
}

/// `mov [rbp+d8],r32` for any register (`[40..47] 89 /r`, mod 01, r/m 101):
/// `(disp8, length)`. A REX.W store is a qword and not this.
fn rbp_dword_store(b: &[u8]) -> Option<(i8, usize)> {
    match b {
        [0x40..=0x47, 0x89, m, d, ..] if m & 0xC7 == 0x45 => Some((*d as i8, 4)),
        [0x89, m, d, ..] if m & 0xC7 == 0x45 => Some((*d as i8, 3)),
        _ => None,
    }
}

/// Read the stream layout off the instructions that fill the stream object,
/// as the accessor emits them between its file-load call and the loader call.
/// The tail of the `gimmickinfo` copy on 26949954:
///
/// ```text
/// 48 8B 5D 40     mov rbx,[rbp+0x40]       ; the holder
/// 48 8B 03        mov rax,[rbx]            ; holder -> buffer
/// 48 89 45 F0     mov [rbp-0x10],rax       ; buf = d8 - r9_disp
/// 8B 43 0C        mov eax,[rbx+0xc]        ; same holder
/// 89 45 F8        mov [rbp-0x8],eax        ; size
/// 89 7D FC        mov [rbp-0x4],edi        ; cursor = edi, zeroed at entry
/// ```
///
/// and on 26636972, the same up to the cursor, which was zeroed and then
/// loaded from the entry: `44 89 6D FC  mov [rbp-0x4],r13d; 8B 42 04  mov
/// eax,[rdx+0x4]; 89 45 FC  mov [rbp-0x4],eax`.
///
/// The loads are register-allocated per copy, so the holder may be any base
/// register without a SIB or RIP operand. The buffer is the one holder load
/// followed by a qword store; the size the one `mov eax,[holder+0xC]; mov
/// [rbp+d8],eax` pair. The cursor is the one other dword field of the object
/// stored into (`mov [rbp+d8],r32`): [`CursorFill::FileOffset`] when one of
/// its stores is a `mov eax,[r+d8]` load-and-store pair, else
/// [`CursorFill::Register`]. Through 26480954 the stores were rsp-relative
/// (`mov [rsp+d8],rax`, `48 89 44 24 d8`); that form is no longer read.
///
/// `code` is the bytes from the end of the accessor's file-load call to the
/// start of the loader call; `r9_disp` is the disp8 of the loader call's
/// `lea r9,[rbp+d8]`, where the stream object starts. Each field must be found
/// exactly once, and each store must land at or past `r9_disp`. `None` for
/// anything else. Never panics.
pub fn parse_stream_fill(code: &[u8], r9_disp: i8) -> Option<StreamFill> {
    let field = |d: i8| -> Option<u32> { u32::try_from(i32::from(d) - i32::from(r9_disp)).ok() };
    let tail = |i: usize| code.get(i..).unwrap_or_default();

    // The buffer: the one holder load followed by a qword store.
    let mut buf = None;
    for i in 0..code.len() {
        if let Some((reg, n)) = holder_load(tail(i)) {
            if let Some(d) = rbp_store(tail(i + n), true) {
                if buf.is_some() {
                    return None;
                }
                buf = Some((reg, d));
            }
        }
    }
    let (holder, buf_d) = buf?;
    let buf_f = field(buf_d)?;

    // Every dword load-and-store pair, identified by where its store sits: a
    // disp8 of 0x40..0x47 just before a load also reads as a REX prefix, and
    // that is the same pair decoded twice, not a second one. The later start
    // (the decode without the phantom prefix) wins, since a real REX would
    // have to sit right after the previous instruction's last byte anyway.
    let mut pairs: Vec<(usize, (u8, u8), u8, i8)> = Vec::new();
    for i in 0..code.len() {
        let Some((reg, disp, n)) = dword_load(tail(i)) else { continue };
        let Some(d) = rbp_store(tail(i + n), false) else { continue };
        match pairs.last_mut() {
            Some(last) if last.0 == i + n => *last = (i + n, reg, disp, d),
            _ => pairs.push((i + n, reg, disp, d)),
        }
    }
    // The size off the same holder at +0xC, exactly once.
    let sizes: Vec<i8> =
        pairs.iter().filter(|&&(_, reg, disp, _)| reg == holder && disp == 0x0C).map(|p| p.3).collect();
    let [size_d] = sizes.as_slice() else { return None };
    let size_f = field(*size_d)?;

    // Every other dword store into the object: the cursor's field must be
    // the one left, however many times it is stored.
    let mut others: Vec<u32> = Vec::new();
    for i in 0..code.len() {
        // `89 /r` right after a REX.W byte is the tail of a qword store
        // (`mov [rbp-0x18],rdi`, `48 89 7D E8`), not a dword store of its own.
        if i > 0 && matches!(code.get(i - 1), Some(0x48..=0x4F)) && code.get(i) == Some(&0x89) {
            continue;
        }
        let Some((d, _)) = rbp_dword_store(tail(i)) else { continue };
        let Some(f) = field(d) else { continue };
        if f == size_f || (buf_f..buf_f + 8).contains(&f) || others.contains(&f) {
            continue;
        }
        others.push(f);
    }
    let [cursor_f] = others.as_slice() else { return None };
    let loaded = pairs.iter().any(|&(_, reg, disp, d)| field(d) == Some(*cursor_f) && !(reg == holder && disp == 0x0C));
    Some(StreamFill {
        layout: StreamLayout { buf: buf_f, size: size_f, cursor: *cursor_f },
        cursor: if loaded { CursorFill::FileOffset } else { CursorFill::Register },
    })
}

/// What one candidate [`StreamLayout`] reads out of a live stream object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamReading {
    pub layout: StreamLayout,
    /// The buffer pointer, `None` when the read failed.
    pub buf: Option<usize>,
    pub size: Option<u32>,
    pub cursor: Option<u32>,
}

/// Pick the one candidate layout a live one-record stream validates, for
/// when [`parse_stream_fill`] did not parse: its buffer pointer is non-null,
/// its size equals `expected_size` (the record's manager entry,
/// `entry[idx].size`) and its cursor is 0. Returns the winner and why it won,
/// or why none did. Two candidates validating is an ambiguity, not a choice.
///
/// Known gap since the first 26949954 launch: the first call there is a boot
/// whole-table stream (size the table body's, cursor the record's offset),
/// which this rule validates for no layout. It only matters if the fill
/// parse fails, which it has not on this build.
///
/// Through 26636972 the rule was a size in `1..=cap` and a cursor equal to
/// `entry[idx].file_offset`: the buffer was the whole table body then.
pub fn choose_layout(candidates: &[StreamReading], expected_size: u32) -> Result<(StreamLayout, String), String> {
    let mut why_not = Vec::new();
    let mut winners = Vec::new();
    for r in candidates {
        let l = r.layout;
        let verdict = match (r.buf, r.size, r.cursor) {
            (Some(0) | None, _, _) => Err("buffer pointer null or unreadable".to_string()),
            (_, None, _) | (_, _, None) => Err("size or cursor unreadable".to_string()),
            (Some(_), Some(s), _) if s == 0 || s != expected_size => {
                Err(format!("size 0x{s:X} != entry[idx].size 0x{expected_size:X}"))
            }
            (Some(_), Some(_), Some(c)) if c != 0 => Err(format!("cursor 0x{c:X} is not 0")),
            (Some(b), Some(s), Some(_)) => {
                Ok(format!("buffer 0x{b:X} non-null, size 0x{s:X} matches entry[idx].size, cursor 0"))
            }
        };
        match verdict {
            Ok(why) => winners.push((l, why)),
            Err(e) => why_not.push(format!("buffer +0x{:X}: {e}", l.buf)),
        }
    }
    match winners.as_slice() {
        [(l, why)] => Ok((*l, why.clone())),
        [] => Err(why_not.join("; ")),
        many => Err(format!(
            "{} layouts validate ({}), refusing to guess",
            many.len(),
            many.iter().map(|(l, _)| format!("buffer +0x{:X}", l.buf)).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The name the `gimmickinfo` accessor passes: the record loader the
/// gatherer half of `desert-harvest` hooks is the one reached through this string.
pub const GIMMICK_TABLE: &[u8] = b"gimmickinfo";
/// The name the `iteminfo` accessor passes.
pub const ITEM_TABLE: &[u8] = b"iteminfo";
/// The name the `FactionNode` accessor passes. Reachable only through the
/// indirect (`mov r8`) encoding, so only [`resolve_manager_slot_based`] finds
/// it. Its records carry the dispatch-mission ("faction operation")
/// sub-records `desert-dispatch` reads. Slot `0x73F3BF8` on 26949954
/// (`0x7248518` on 26636972).
pub const FACTION_NODE_TABLE: &[u8] = b"FactionNode";
/// The name the `dropsetinfo` accessor passes: the dispatch-mission reward
/// table. A `lea` copy on 26949954 (slot `0x73F6468`; `0x724AD60` on
/// 26636972); it was a `45 31 C9` + `lea` copy on 25477059, invisible to this
/// module until the scan covered every encoding.
pub const DROPSET_TABLE: &[u8] = b"dropsetinfo";
/// The name the `buffinfo` accessor passes: the game's buff table, whose
/// records carry the `BuffData` objects that move a drop rate. A `lea` copy;
/// slot `0x73FA5F0` on 26949954 (`0x724E130` on 26636972). Walked **read-only** by the dispatch
/// subsystem's buff census (`DumpBuffs`), which writes nothing and installs
/// nothing.
pub const BUFF_TABLE: &[u8] = b"buffinfo";
/// The name the `statusinfo` accessor passes: the stat table the buffs above
/// name by row index, and where `AddMoneyDropRate` is a record rather than an
/// enum value. Also a `lea` copy; slot `0x73F2228` on 26949954 (`0x72463C8` on 26636972). Same census,
/// same read-only pass.
pub const STATUS_TABLE: &[u8] = b"statusinfo";
/// The name the `characterinfo` accessor passes: the species table, indexed by
/// the `u16` row a creature's `ClientStatusActorComponent+0x30` holds. A `lea`
/// copy, so the base-less scan reaches it; slot `0x73F2178` on 26949954
/// (on 26636972 two getters called its accessor, both loading `0x7246310`). Its accessor body was obfuscated
/// code on 26345091 and 26356046; only the slot is used here. Read-only, by
/// `desert-harvest`'s species set.
pub const CHARACTER_TABLE: &[u8] = b"characterinfo";

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o.checked_add(4)?)?.try_into().ok().map(u32::from_le_bytes)
}

fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o.checked_add(8)?)?.try_into().ok().map(u64::from_le_bytes)
}

/// Which of the three record-header layouts a table uses.
///
/// ```text
/// KeyFirst   u32 key, u32 name_len, name, 0x00                     through 25477059
/// NameFirst  u32 name_len, name, u32 key, 0x00, u32 path_len, path, 26361232 through 26636972
///            u8 flag (0 or 1)
/// KeyOnly    u32 key, u32 index, 0x00, u32 path_len, path,         26949954
///            u8 flag (0 or 1)
/// ```
///
/// 26949954 moved the name out of the record and into the table's header file
/// (`key, u32 name_len, name, u32 offset, u32 size` per record) and put the
/// record's own index in the table after the key; every static-info table
/// read on that build opens its records `key, u32 index, 0x00`. A `KeyOnly`
/// [`RecordHeader::name`] is empty.
///
/// On 26361232 every record of the 14210 in the table body is `NameFirst`:
/// the name has no terminator, the key follows it, and a prefab path (all but
/// one start `/object`, `gimmick_item_flowers_01` starts `/character`) and a
/// flag byte (0 on 11511 records, 1 on 2699) close the header. The keys are
/// the same ids as before, so `collect`'s tables stay valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderShape {
    KeyFirst,
    NameFirst,
    KeyOnly,
}

/// The fixed part at the front of every record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordHeader {
    pub key: u32,
    /// Empty on `KeyOnly`: the record no longer carries its name.
    pub name: String,
    /// The prefab path, `NameFirst` and `KeyOnly`.
    pub path: Option<String>,
    pub shape: HeaderShape,
    /// Offset of the first byte past the whole header (the NUL on
    /// `KeyFirst`, the flag byte on `NameFirst` and `KeyOnly`): where the
    /// fields start.
    pub body: usize,
}

/// `len` printable ASCII bytes at `at`, as a string.
fn printable(rec: &[u8], at: usize, len: usize) -> Option<String> {
    let s = rec.get(at..at.checked_add(len)?)?;
    s.iter().all(|&b| (0x20..=0x7E).contains(&b)).then(|| String::from_utf8_lossy(s).into_owned())
}

/// Parse the start of `rec` as a header of exactly `shape`, strictly.
///
/// `KeyFirst`: the name length is 1..=255, every name byte is printable and
/// the NUL is there. `NameFirst`: the same for the name, then the key, a zero
/// byte, a path of 1..=255 printable bytes starting `/`, and a flag of 0 or 1.
/// Every check is what makes a parse usable as a record *detector*. Never
/// reads past `rec`.
pub fn parse_header_as(rec: &[u8], shape: HeaderShape) -> Option<RecordHeader> {
    match shape {
        HeaderShape::KeyFirst => {
            let key = u32_at(rec, 0)?;
            let len = u32_at(rec, 4)? as usize;
            if !(1..=255).contains(&len) {
                return None;
            }
            let name = printable(rec, 8, len)?;
            let nul = 8 + len;
            if *rec.get(nul)? != 0 {
                return None;
            }
            Some(RecordHeader { key, name, path: None, shape, body: nul + 1 })
        }
        HeaderShape::NameFirst => {
            let len = u32_at(rec, 0)? as usize;
            if !(1..=255).contains(&len) {
                return None;
            }
            let name = printable(rec, 4, len)?;
            let k = 4 + len;
            let key = u32_at(rec, k)?;
            if *rec.get(k + 4)? != 0 {
                return None;
            }
            let plen = u32_at(rec, k + 5)? as usize;
            if !(1..=255).contains(&plen) {
                return None;
            }
            let path = printable(rec, k + 9, plen)?;
            if !path.starts_with('/') {
                return None;
            }
            let flag = k + 9 + plen;
            if *rec.get(flag)? > 1 {
                return None;
            }
            Some(RecordHeader { key, name, path: Some(path), shape, body: flag + 1 })
        }
        HeaderShape::KeyOnly => {
            let key = u32_at(rec, 0)?;
            // `+4` is the record's own index in the table; it is not checked
            // here because a record is parsed without knowing where it sits.
            if *rec.get(8)? != 0 {
                return None;
            }
            let plen = u32_at(rec, 9)? as usize;
            if !(1..=255).contains(&plen) {
                return None;
            }
            let path = printable(rec, 13, plen)?;
            if !path.starts_with('/') {
                return None;
            }
            let flag = 13 + plen;
            if *rec.get(flag)? > 1 {
                return None;
            }
            Some(RecordHeader { key, name: String::new(), path: Some(path), shape, body: flag + 1 })
        }
    }
}

/// The one shape the start of `rec` validates as, `None` when none does or
/// when more than one does (a `KeyFirst` key below 256 can read as a
/// `NameFirst` name length; the full validation is what settles it, and a tie
/// is not guessed). `KeyOnly` cannot tie with either: where `KeyFirst` wants
/// a printable name it has a zero byte and a path length, and a `NameFirst`
/// name would have to run through its index.
pub fn detect_header_shape(rec: &[u8]) -> Option<HeaderShape> {
    let mut found = None;
    for shape in [HeaderShape::KeyFirst, HeaderShape::NameFirst, HeaderShape::KeyOnly] {
        if parse_header_as(rec, shape).is_some() {
            if found.is_some() {
                return None;
            }
            found = Some(shape);
        }
    }
    found
}

/// Parse a record header from the start of `rec`, in whichever shape it
/// validates as ([`detect_header_shape`]). A caller that already knows the
/// table's shape should use [`parse_header_as`]: it is stricter, and it is
/// what the gatherer latches after the first record.
pub fn parse_header(rec: &[u8]) -> Option<RecordHeader> {
    parse_header_as(rec, detect_header_shape(rec)?)
}

/// Where one block sits in a record: its first byte, the start of its tail
/// and one past its last byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: usize,
    tail: usize,
    end: usize,
}

/// Is there a well-formed output block at `at`, and where does it end?
///
/// The head must be the present flag `1`; the tail is the first position at
/// least [`BLOCK_MIN_MIDDLE`] bytes past the head, at most [`BLOCK_MAX`] from
/// the start, where `FF FF` is followed by the head's item id and by a pad
/// equal to the head's. That tail's min and max must then satisfy `1 <= min
/// <= max <=` [`MAX_QTY`], or there is no block here at all (the search does
/// not go on past a tail that matched on identity).
///
/// Until 2026-09-12 the item check compared the two pads instead, believing
/// them to be the item id, so what it really tested was that two runs of
/// zeroes matched. The pad check is kept as well and is not cosmetic: on the
/// 22 MB clean body of 25246367, dropping it grew the detector's population
/// from 573 lists / 896 blocks to 589 / 1038, all 16 extra lists being chests,
/// dig sites and dungeon loot whose every block carries a **nonzero** entry
/// key at the tail pad (`Temple_Chest_01`, `dff_chest_24`,
/// `gimmick_item_dropset_treasurebox_01`, `clawmachine_capsule_01`,
/// `Action_dig_01`, `gimmick_Dig_land_0001`, the `gimmick_abyssone_bridge_gate_*`
/// set and `gimmick_marni_teleportation_*`; `docs/findings/2026-09-12-water-wells.md`
/// section 7). Whether those are gatherable outputs this mod ought to multiply
/// is deliberately not answered here: this clause is what keeps the
/// population what it has always been.
fn block_at(rec: &[u8], at: usize) -> Option<Span> {
    if rec.get(at) != Some(&1) {
        return None;
    }
    let item = u32_at(rec, at.checked_add(ITEM_AT)?)?;
    let pad = u32_at(rec, at.checked_add(PAD_AT)?)?;
    let first = at.checked_add(BLOCK_HEAD + BLOCK_MIN_MIDDLE)?;
    let last = at.checked_add(BLOCK_MAX - BLOCK_TAIL)?.min(rec.len().checked_sub(BLOCK_TAIL)?);
    let tail = (first..=last).find(|&t| {
        rec.get(t + TAIL_ENCHANT_AT..t + TAIL_ENCHANT_AT + 2) == Some(&[0xFF, 0xFF][..])
            && u32_at(rec, t + TAIL_ITEM_AT) == Some(item)
            && u32_at(rec, t + TAIL_PAD_AT) == Some(pad)
    })?;
    let (min, max) = (u64_at(rec, tail + TAIL_MIN_AT)?, u64_at(rec, tail + TAIL_MAX_AT)?);
    (min >= 1 && min <= max && max <= MAX_QTY).then_some(Span { start: at, tail, end: tail + BLOCK_TAIL })
}

/// The blocks of a well-formed output list (a `u32 count` then `count`
/// blocks, each starting where the last one ended) at `at`.
fn list_blocks(rec: &[u8], at: usize) -> Option<Vec<Span>> {
    let count = u32_at(rec, at)?;
    if count == 0 || count > MAX_COUNT {
        return None;
    }
    let mut pos = at.checked_add(4)?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let s = block_at(rec, pos)?;
        pos = s.end;
        out.push(s);
    }
    Some(out)
}

/// Every valid output list in `rec`, in order, with its blocks.
///
/// Scans byte by byte (the lists are not at a fixed place in a record and the
/// record's other fields are not parsed) and skips past a whole list once one
/// matches, so lists never overlap.
fn lists(rec: &[u8]) -> Vec<(usize, Vec<Span>)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 4 <= rec.len() {
        match list_blocks(rec, i) {
            Some(blocks) => {
                let end = blocks.last().map_or(i + 1, |b| b.end);
                out.push((i, blocks));
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

/// `(offset of the u32 count, count)` for every valid output list in `rec`, in
/// order. See [`block_at`] for what a valid block is.
pub fn output_lists(rec: &[u8]) -> Vec<(usize, u32)> {
    lists(rec).into_iter().map(|(at, b)| (at, b.len() as u32)).collect()
}

/// One resource-output block, read out rather than rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputBlock {
    /// Offset of the block's first byte inside the record slice this was read
    /// from.
    pub offset: usize,
    /// Offset of the block's `u64` minimum; the maximum follows it. These are
    /// the two scalars [`multiply`] would edit.
    pub min_at: usize,
    /// The block's item id, taken from the tail's copy. The signature has
    /// already proved it equal to the copy at [`ITEM_AT`].
    pub item: u32,
    /// The vanilla minimum, exactly as the table holds it.
    pub min: u64,
    /// The vanilla maximum.
    pub max: u64,
}

/// Every block of every output list [`output_lists`] finds, in list order and
/// then block order.
///
/// This is the read-only twin of [`multiply`]: same blocks, same order, but it
/// reports what is there instead of what to write. The gatherer uses it to
/// remember a record's vanilla yields at load time, because once the game has
/// parsed a multiplied record the original numbers are gone: the parsed
/// object holds the product, and dividing it back out is not the same thing
/// (`multiply` saturates, and a later multiplier must scale the vanilla value,
/// not the current one).
pub fn output_blocks(rec: &[u8]) -> Vec<OutputBlock> {
    let mut out = Vec::new();
    for (_, blocks) in lists(rec) {
        for s in blocks {
            // `block_at` read all three already; the `else` is what keeps
            // that from being an assumption.
            let (Some(item), Some(min), Some(max)) = (
                u32_at(rec, s.tail + TAIL_ITEM_AT),
                u64_at(rec, s.tail + TAIL_MIN_AT),
                u64_at(rec, s.tail + TAIL_MAX_AT),
            ) else {
                continue;
            };
            out.push(OutputBlock { offset: s.start, min_at: s.tail + TAIL_MIN_AT, item, min, max });
        }
    }
    out
}

/// One `u64` to rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    /// Offset of the `u64` inside the record slice this was computed from.
    pub offset: usize,
    pub old: u64,
    pub new: u64,
}

/// Both the min and the max of every block of every output list in `rec`,
/// multiplied by `mult` (saturating).
///
/// `mult` of 1 or 0 yields an empty `Vec`: 1 is a no-op and 0 would zero the
/// yields, which is never what a gathering multiplier wants.
pub fn multiply(rec: &[u8], mult: u32) -> Vec<Edit> {
    if mult <= 1 { return Vec::new(); }
    edits_for_blocks(&output_blocks(rec), mult)
}

pub fn edits_for_blocks(blocks: &[OutputBlock], mult: u32) -> Vec<Edit> {
    let mut edits = Vec::new();
    if mult <= 1 { return edits; }
    for b in blocks {
        let Some(max_at) = b.min_at.checked_add(TAIL_MAX_AT - TAIL_MIN_AT) else { continue };
        for (offset, old) in [(b.min_at, b.min), (max_at, b.max)] {
            edits.push(Edit { offset, old, new: old.saturating_mul(u64::from(mult)) });
        }
    }
    edits
}

/// Widen before narrowing. A refused write stops the pair immediately.
/// Returns the actual number written, including a possible partial update.
pub fn write_range(min: Edit, max: Edit, mut put: impl FnMut(Edit) -> bool) -> usize {
    if min.old > max.old || min.new > max.new { return 0; }
    let ordered = if min.new > max.old { [max, min] } else { [min, max] };
    ordered.into_iter().take_while(|&e| put(e)).count()
}

/// Write `edits` into `rec`, bounds-checked. Edits whose `u64` does not fit are
/// skipped rather than panicking. Returns the number applied; anything skipped
/// is the difference from `edits.len()`.
///
/// The `old` field is not re-verified here ([`multiply`] read it from these
/// same bytes), so an edit list must not be applied twice.
pub fn apply(rec: &mut [u8], edits: &[Edit]) -> usize {
    let mut applied = 0usize;
    for e in edits {
        let end = match e.offset.checked_add(8) {
            Some(end) => end,
            None => continue,
        };
        if let Some(dst) = rec.get_mut(e.offset..end) {
            dst.copy_from_slice(&e.new.to_le_bytes());
            applied += 1;
        }
    }
    applied
}

/// Read a NUL-terminated string at `rva` and compare it to `want`.
fn c_str_is(img: &[u8], rva: usize, want: &[u8]) -> bool {
    let end = match rva.checked_add(want.len()) {
        Some(e) => e,
        None => return false,
    };
    img.get(rva..end) == Some(want) && img.get(end) == Some(&0)
}

/// Signed RIP-relative helper: `base + disp32`, `None` if it leaves `usize`.
fn rip_target(base: usize, disp: i32) -> Option<usize> {
    if disp >= 0 {
        base.checked_add(disp as usize)
    } else {
        base.checked_sub(disp.unsigned_abs() as usize)
    }
}

fn disp32_at(img: &[u8], o: usize) -> Option<i32> {
    u32_at(img, o).map(|v| v as i32)
}

/// The **RVA** of the name string an accessor site names, however it names it.
///
/// For a `lea` encoding that is the RIP target itself. For a `mov` encoding the
/// RIP target is a pointer cell: the cell holds a *virtual address* (at runtime
/// the loader has relocated it against the real module base, and in a
/// file-backed image it still carries the preferred base), so the name's RVA is
/// that value minus the base the image is laid out for. `image_base` of `None`
/// means the caller has no base to hand, and every `mov` encoding is then
/// unreadable and reports `None`.
fn accessor_name_rva(
    img: &[u8],
    a: usize,
    t: &Accessor,
    image_base: Option<usize>,
) -> Option<usize> {
    let disp = disp32_at(img, a.checked_add(A_DISP_AT)?)?;
    let target = rip_target(a.checked_add(A_RIP_AT)?, disp)?;
    if !t.indirect {
        return Some(target);
    }
    let va = u64_at(img, target)?;
    let rva = usize::try_from(va).ok()?.checked_sub(image_base?)?;
    (rva < img.len()).then_some(rva)
}

/// Log `msg` once per process under `flag`. Native builds never log from
/// here: the unit tests drive these paths on purpose and must not leave a log
/// file beside the test binary.
#[cfg(windows)]
fn log_once(flag: &core::sync::atomic::AtomicBool, msg: impl FnOnce() -> String) {
    if !flag.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::log!("{}", msg());
    }
}
#[cfg(not(windows))]
fn log_once(_flag: &core::sync::atomic::AtomicBool, _msg: impl FnOnce() -> String) {}

static LOGGED_REJECTED_TAIL: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
static LOGGED_ORPHANS: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Every getter and accessor function in one image, and the votes for every
/// getter's slot.
///
/// Finding them depends on the image and **nothing else**: the table name is
/// consulted only afterwards, to pick which accessor is the one wanted. So the
/// walk that finds them is the same walk whatever table is being resolved,
/// and a caller wanting more than one used to pay for it more than once:
/// `desert-dispatch` resolves several tables and scanned the image **eight**
/// times at startup, 0.88 to 1.81 s of its boot measured over six launches on
/// build 25246367.
///
/// Scan once, resolve as often as wanted. The walk carries both patterns, the
/// getters' and the callers' ([`GETTER_PATTERN`], [`CALL_PATTERN`]), so the
/// slot vote costs no second pass: its ~25,500 hits are reduced to the votes
/// that land on one of the 139 getters during the scan and the rest dropped.
///
/// The image base is part of the **scan**, not of each lookup: without one
/// the `mov r8` encoding is unreadable (its name is only reachable through a
/// VA), so its accessors are not kept and never appear in a census or an
/// error. The looter resolves `iteminfo`, `gimmickinfo` and `characterinfo`
/// without a base and declines it for exactly that reason. The walk itself
/// is the same either way.
pub struct AccessorSites {
    /// The image these came from, as `(pointer, length)`. Checked on every
    /// lookup: a site is an offset into one particular image and means nothing
    /// in another, and answering confidently with the wrong address is the one
    /// failure this module exists to prevent.
    origin: (usize, usize),
    /// The base this was scanned for. `None` means the indirect encoding was
    /// never kept, so this cannot answer for a table only it names.
    image_base: Option<usize>,
    /// Sites per entry of [`ACCESSORS`], in that order, ascending. The
    /// indirect encoding's list is empty when [`Self::image_base`] is `None`,
    /// and empty is also what a genuinely absent encoding looks like, which is
    /// why the census is filtered by the same flag rather than by emptiness.
    sites: [Vec<AccessorSite>; 2],
    /// Every getter whose call reached an accessor head, kept or not,
    /// ascending by offset.
    getters: Vec<Getter>,
    /// Getters (their offsets) whose calls reached no accessor head,
    /// ascending.
    orphans: Vec<usize>,
    /// Every head kept, recognised tail or not, ascending: where one
    /// accessor's loader-call search must stop.
    heads: Vec<usize>,
    /// Heads whose tail [`parse_accessor_tail`] did not recognise, ascending.
    rejected: Vec<usize>,
    /// [`CALL_PATTERN`] hits the walk found, voting or not.
    calls: usize,
}

/// One accessor site with everything the resolvers derive from it, for a
/// census ([`AccessorSites::census`]). Each derivation is independent: a site
/// whose slot is in doubt still reports its loader call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteReport {
    /// Index into [`ACCESSOR_LABELS`].
    pub encoding: usize,
    pub site: AccessorSite,
    /// RVA of the name the accessor passes, when it could be read.
    pub name_rva: Option<usize>,
    /// `(offset of the getter, RVA of the slot its callers load)`.
    pub slot: Result<(usize, usize), String>,
    /// How many getters call this accessor (one on 26949954).
    pub getters: usize,
    /// Votes cast for the slot, across those getters.
    pub votes: usize,
    /// The entry layout those getters agree on, `None` if one does not parse
    /// or they disagree.
    pub entries: Option<EntryLayout>,
    /// `(offset of the loader call, its shape, RVA of its target)`. The target
    /// is known to open with [`LOADER_PREFIX`].
    pub loader: Result<(usize, LoaderCall, usize), String>,
    /// What the fill sequence before that loader call encodes
    /// ([`parse_stream_fill`]); `None` without a loader call or a fill that
    /// parses.
    pub stream: Option<StreamFill>,
}

/// The one accessor head within the first [`HEAD_WINDOW`] bytes of `func`,
/// as `(index into ACCESSORS, head offset)`. `None` when there is none, or
/// more than one (which is not an accessor function this module knows).
fn head_in(img: &[u8], func: usize, pats: &[Pattern; 2]) -> Option<(usize, usize)> {
    let end = func.checked_add(HEAD_WINDOW + A_HEAD_LEN - 1)?.min(img.len());
    let window = img.get(func..end)?;
    let mut found = None;
    for (enc, p) in pats.iter().enumerate() {
        for h in p.find_all(window, 2) {
            if found.is_some() {
                return None;
            }
            found = Some((enc, func + h));
        }
    }
    found
}

/// The accessor function the getter at `at` calls: the first `E8` within
/// [`CALL_WINDOW`] of its start whose target has an accessor head, as
/// `(function, encoding, head, entry layout)`.
fn follow_getter(
    img: &[u8],
    at: usize,
    pats: &[Pattern; 2],
) -> Option<(usize, usize, usize, Option<EntryLayout>)> {
    let end = at.checked_add(CALL_WINDOW)?.min(img.len());
    for o in at.checked_add(GETTER_LEN)?..end {
        if img.get(o) != Some(&0xE8) {
            continue;
        }
        let Some(target) = disp32_at(img, o + 1)
            .and_then(|rel| rip_target(o + 5, rel))
            .filter(|&t| t < img.len())
        else {
            continue;
        };
        if let Some((enc, head)) = head_in(img, target, pats) {
            let entries = img.get(at + GETTER_LEN..o).and_then(parse_getter_entries);
            return Some((target, enc, head, entries));
        }
    }
    None
}

impl AccessorSites {
    /// Find every getter in `img` and every caller handing one its manager, in
    /// **one** walk of it; follow each getter to its accessor function, count
    /// its callers' votes for its slot, and keep one site per function: both
    /// encodings with a base, the `lea` one without. A head whose tail is not
    /// a known shape is kept out of the sites, counted in [`Self::rejected`]
    /// and logged once; a getter that reaches no head is counted in
    /// [`Self::orphans`] and logged once.
    ///
    /// The only error is a malformed pattern constant, which is a bug in this
    /// file rather than anything about the image.
    pub fn scan(img: &[u8], image_base: Option<usize>) -> Result<Self, String> {
        let getter = Pattern::parse(GETTER_PATTERN).ok_or("the getter pattern is malformed")?;
        let call = Pattern::parse(CALL_PATTERN).ok_or("the caller pattern is malformed")?;
        let parse = |t: &Accessor| {
            Pattern::parse(t.head).ok_or_else(|| format!("the accessor head \"{}\" is malformed", t.label))
        };
        let pats = [parse(&ACCESSORS[0])?, parse(&ACCESSORS[1])?];

        let mut walk = crate::pattern::find_all_multi(&[getter, call], img, MAX_SITES).into_iter();
        let getter_hits = walk.next().unwrap_or_default();
        let call_hits = walk.next().unwrap_or_default();

        let mut getters = Vec::new();
        let mut orphans = Vec::new();
        // function -> (encoding, head), one entry per accessor however many
        // getters reach it.
        let mut funcs: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
        for &at in &getter_hits {
            match follow_getter(img, at, &pats) {
                Some((func, enc, head, entries)) => {
                    getters.push(Getter { at, accessor: func, entries, votes: Vec::new() });
                    funcs.insert(func, (enc, head));
                }
                None => orphans.push(at),
            }
        }

        // The vote: every caller pair whose call lands on a getter.
        let index: std::collections::HashMap<usize, usize> =
            getters.iter().enumerate().map(|(i, g)| (g.at, i)).collect();
        let mut tally: Vec<std::collections::BTreeMap<usize, usize>> = vec![Default::default(); getters.len()];
        for &c in &call_hits {
            let target = disp32_at(img, c + CALL_REL_AT).and_then(|rel| rip_target(c + CALL_LEN, rel));
            let Some(&gi) = target.and_then(|t| index.get(&t)) else { continue };
            let slot = disp32_at(img, c + CALL_SLOT_DISP_AT)
                .and_then(|d| rip_target(c + CALL_SLOT_RIP_AT, d))
                .filter(|&s| s < img.len());
            if let (Some(slot), Some(t)) = (slot, tally.get_mut(gi)) {
                *t.entry(slot).or_insert(0) += 1;
            }
        }
        for (g, t) in getters.iter_mut().zip(tally) {
            g.votes = t.into_iter().collect();
            g.votes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        }

        let mut sites: [Vec<AccessorSite>; 2] = Default::default();
        let mut heads = Vec::new();
        let mut rejected = Vec::new();
        for (&func, &(enc, at)) in &funcs {
            let Some(t) = ACCESSORS.get(enc) else { continue };
            // Not kept without a base: a site of the indirect encoding could
            // never be matched to a name.
            if t.indirect && image_base.is_none() {
                continue;
            }
            let Some(out) = sites.get_mut(enc) else { continue };
            heads.push(at);
            let tail_at = at.saturating_add(A_HEAD_LEN);
            match img.get(tail_at..).and_then(parse_accessor_tail) {
                Some((tail, e8)) => out.push(AccessorSite { at, func, tail, call_at: tail_at + e8 }),
                None => rejected.push(at),
            }
        }
        for list in &mut sites {
            list.sort_unstable_by_key(|s| s.at);
        }
        heads.sort_unstable();
        rejected.sort_unstable();
        if let Some(&first) = rejected.first() {
            log_once(&LOGGED_REJECTED_TAIL, || {
                let bytes = img.get(first + A_HEAD_LEN..).unwrap_or_default();
                format!(
                    "[gimmick] {} accessor heads have a tail that is not lea rcx,[rbp+d8]; first \
                     at +0x{first:X}, tail {:02X?}. The template's codegen changed: those tables \
                     are unreachable until gimmick.rs learns it",
                    rejected.len(),
                    bytes.get(..8).unwrap_or(bytes)
                )
            });
        }
        if let Some(&first) = orphans.first() {
            log_once(&LOGGED_ORPHANS, || {
                format!(
                    "[gimmick] {} of {} getters reach no accessor head; first at +0x{first:X}. \
                     Their tables are unreachable until gimmick.rs learns the new shape",
                    orphans.len(),
                    orphans.len() + getters.len()
                )
            });
        }
        Ok(Self {
            origin: (img.as_ptr() as usize, img.len()),
            image_base,
            sites,
            getters,
            orphans,
            heads,
            rejected,
            calls: call_hits.len(),
        })
    }

    /// Refuse to answer about an image these sites were not scanned from.
    ///
    /// Cheap, and the alternative is a plausible-looking RVA read out of the
    /// wrong bytes. Callers hold an `AccessorSites` across several lookups by
    /// design, so handing one the wrong slice is a mistake worth catching.
    fn check(&self, img: &[u8]) -> Result<(), String> {
        if self.origin == (img.as_ptr() as usize, img.len()) {
            return Ok(());
        }
        Err(format!(
            "these accessor sites were scanned from a different image ({} bytes at 0x{:X}, asked \
             about {} bytes at 0x{:X})",
            self.origin.1,
            self.origin.0,
            img.len(),
            img.as_ptr() as usize
        ))
    }

    /// How many sites each encoding has, in [`ACCESSOR_LABELS`] order. The
    /// indirect encoding, without a base, is 0. [`CENSUS_SITES`] on 26949954.
    pub fn counts(&self) -> [usize; 2] {
        let mut out = [0; 2];
        for (o, s) in out.iter_mut().zip(self.sites.iter()) {
            *o = s.len();
        }
        out
    }

    /// Every getter whose call reached an accessor head, whichever encoding,
    /// ascending. [`CENSUS_GETTERS`] of them on 26949954.
    pub fn getters(&self) -> &[Getter] {
        &self.getters
    }

    /// Getters (their offsets) that reached no accessor head. Zero on
    /// 26949954; anything else is the next codegen change arriving.
    pub fn orphans(&self) -> &[usize] {
        &self.orphans
    }

    /// Heads whose tail is not the known shape. Zero on 26949954.
    pub fn rejected(&self) -> &[usize] {
        &self.rejected
    }

    /// [`CALL_PATTERN`] hits the one walk found, about [`CENSUS_CALLS`].
    pub fn call_hits(&self) -> usize {
        self.calls
    }

    /// Every site with its slot, its name and its loader call, ascending by
    /// encoding then address. This is what a census test asserts over; the
    /// resolvers below answer one table at a time from the same derivations.
    pub fn census(&self, img: &[u8]) -> Result<Vec<SiteReport>, String> {
        self.check(img)?;
        let mut out = Vec::new();
        for (encoding, (t, list)) in ACCESSORS.iter().zip(self.sites.iter()).enumerate() {
            for site in list {
                let loader = self.loader_call(img, site);
                let stream = loader.as_ref().ok().and_then(|&(b, _, _)| stream_fill_at(img, site, b));
                let mine = self.getters.iter().filter(|g| g.accessor == site.func);
                out.push(SiteReport {
                    encoding,
                    site: *site,
                    name_rva: accessor_name_rva(img, site.at, t, self.image_base),
                    slot: self.slot_of(site.func),
                    getters: mine.clone().count(),
                    votes: mine.map(Getter::vote_count).sum(),
                    entries: self.entries_of(site.func),
                    loader,
                    stream,
                });
            }
        }
        Ok(out)
    }

    /// [`resolve_manager_slot_based`] against sites already found, and
    /// [`resolve_manager_slot`] when these were scanned without a base.
    ///
    /// Refuses a table whose getter does not encode [`EntryLayout::MANAGER`]:
    /// a slot handed out here is read through [`crate::manager`], and a
    /// 56-byte-entry manager read at 48 would be every record but the first
    /// read from the wrong place.
    pub fn manager_slot(&self, img: &[u8], table: &[u8]) -> Result<usize, String> {
        let func = named_accessor(self, img, table)?.func;
        let (_, slot) = self.slot_of(func)?;
        match self.entries_of(func) {
            Some(EntryLayout::MANAGER) => Ok(slot),
            Some(l) => Err(format!(
                "the getter of \"{}\" indexes {}-byte entries at +0x{:X} with the object at +0x{:X}, \
                 which desert_core::manager does not read",
                String::from_utf8_lossy(table),
                l.stride,
                l.entries,
                l.object
            )),
            None => Err(format!(
                "the getters of \"{}\" do not agree on an entry layout that parses",
                String::from_utf8_lossy(table)
            )),
        }
    }

    /// Every slot whose getters all encode [`EntryLayout::MANAGER`] and whose
    /// vote is settled, ascending and without repeats: the managers
    /// [`crate::manager`] may walk. For a caller that reaches managers some
    /// other way than by table name (the looter's RTTI census) and must not
    /// read a 56-byte one at 48.
    pub fn readable_slots(&self) -> Vec<usize> {
        let slotted: Vec<(usize, &Getter)> =
            self.getters.iter().filter_map(|g| g.slot().ok().map(|s| (s, g))).collect();
        let mut slots: Vec<usize> = slotted.iter().map(|&(s, _)| s).collect();
        slots.sort_unstable();
        slots.dedup();
        slots.retain(|&s| {
            slotted.iter().filter(|&&(x, _)| x == s).all(|(_, g)| g.entries == Some(EntryLayout::MANAGER))
        });
        slots
    }

    /// The entry layout every getter of the accessor function at `func`
    /// encodes, `None` when one does not parse or they disagree.
    fn entries_of(&self, func: usize) -> Option<EntryLayout> {
        let mut layouts = self.getters.iter().filter(|g| g.accessor == func).map(|g| g.entries);
        let first = layouts.next()??;
        layouts.all(|l| l == Some(first)).then_some(first)
    }

    /// The slot the getters of the accessor function at `func` are handed,
    /// as `(first getter's offset, slot RVA)`. An error when no getter calls
    /// it, when a getter's vote is not settled or when two getters disagree.
    fn slot_of(&self, func: usize) -> Result<(usize, usize), String> {
        let mine: Vec<&Getter> = self.getters.iter().filter(|g| g.accessor == func).collect();
        let Some(first) = mine.first() else {
            return Err(format!("no getter calls the accessor function at +0x{func:X}"));
        };
        let mut slots = Vec::new();
        for g in &mine {
            slots.push((g.at, g.slot()?));
        }
        let s0 = first.slot()?;
        if slots.iter().all(|&(_, s)| s == s0) {
            Ok((first.at, s0))
        } else {
            Err(format!(
                "the {} getters of the accessor function at +0x{func:X} are handed different slots: {slots:x?}",
                mine.len()
            ))
        }
    }

    /// The loader call inside `site`: searched forward from the site's own
    /// file-load `E8`, starting at most [`B_WINDOW`] bytes past it and never
    /// at or past the next accessor head, and accepted only if its target
    /// opens with [`LOADER_PREFIX`]. Returns `(call offset, shape, target)`.
    fn loader_call(
        &self,
        img: &[u8],
        site: &AccessorSite,
    ) -> Result<(usize, LoaderCall, usize), String> {
        let a = site.at;
        let start = site.call_at;
        let next = self.heads.get(self.heads.partition_point(|&h| h <= a)).copied();
        let limit = start.saturating_add(B_WINDOW).min(next.unwrap_or(usize::MAX)).min(img.len());
        let mut hits: Vec<(usize, LoaderCall)> = Vec::new();
        for o in start..limit {
            if img.get(o) != Some(&0x4C) {
                continue;
            }
            if let Some(c) = img.get(o..).and_then(parse_loader_call) {
                hits.push((o, c));
            }
        }
        let (b, call) = match hits.as_slice() {
            [one] => *one,
            [] => {
                return Err(format!(
                    "no loader call within 0x{B_WINDOW:X} bytes of the accessor at +0x{a:X} \
                     (searched +0x{start:X}..+0x{limit:X})"
                ))
            }
            many => {
                return Err(format!(
                    "{} loader calls within 0x{B_WINDOW:X} bytes of the accessor at +0x{a:X}: \
                     {:x?}",
                    many.len(),
                    many.iter().map(|&(h, _)| h).collect::<Vec<_>>()
                ))
            }
        };
        // The rel32 follows the E8 and counts from its own end.
        let rel_at = b + call.call_at + 1;
        let rel = disp32_at(img, rel_at)
            .ok_or_else(|| format!("loader call at +0x{b:X} has no rel32 inside the image"))?;
        let rva = rip_target(rel_at + 4, rel)
            .filter(|&t| t < img.len())
            .ok_or_else(|| format!("loader call at +0x{b:X} targets +0x{rel:X} outside the image"))?;
        if img.get(rva..rva + LOADER_PREFIX.len()) != Some(&LOADER_PREFIX[..]) {
            return Err(format!(
                "loader call at +0x{b:X} targets +0x{rva:X}, which does not open with \
                 LOADER_PREFIX"
            ));
        }
        Ok((b, call, rva))
    }
}

/// Every accessor site, across every encoding kept, whose name resolves to
/// the C string `table`, in ascending address order.
///
/// With `image_base` of `None` the indirect encoding was never kept: its name
/// is only reachable through a VA, and a caller without a base cannot turn one
/// back into an RVA. Most sites name some other table and are simply not
/// collected, and so is one whose cell holds something that is not a VA inside
/// this image at all. Nothing here is an error, because the caller's "exactly
/// one match" is the real check.
fn accessors_naming(
    sites: &AccessorSites,
    img: &[u8],
    table: &[u8],
) -> Result<Vec<AccessorSite>, String> {
    sites.check(img)?;
    let mut named = Vec::new();
    for (t, hits) in ACCESSORS.iter().zip(sites.sites.iter()) {
        for s in hits {
            if accessor_name_rva(img, s.at, t, sites.image_base)
                .is_some_and(|rva| c_str_is(img, rva, table))
            {
                named.push(*s);
            }
        }
    }
    named.sort_unstable_by_key(|s| s.at);
    named.dedup_by_key(|s| s.at);
    Ok(named)
}

/// How many accessors of each encoding are in `img`, as `"lea r8=122, ..."`,
/// for the resolvers' error messages, plus the getter count, the caller-hit
/// count and the rejected-tail and orphan-getter counts when there are any. A
/// count that has drifted from [`CENSUS_SITES`] / [`CENSUS_GETTERS`] is the
/// first thing to look at after a game update.
fn accessor_census(sites: &AccessorSites) -> String {
    let mut s = ACCESSORS
        .iter()
        .zip(sites.sites.iter())
        .filter(|(t, _)| !t.indirect || sites.image_base.is_some())
        .map(|(t, hits)| format!("{}={}", t.label, hits.len()))
        .collect::<Vec<_>>()
        .join(", ");
    s.push_str(&format!(", getters={}, callers={}", sites.getters.len(), sites.calls));
    if !sites.rejected.is_empty() {
        s.push_str(&format!(", unknown tail={}", sites.rejected.len()));
    }
    if !sites.orphans.is_empty() {
        s.push_str(&format!(", orphan getters={}", sites.orphans.len()));
    }
    s
}

/// The one accessor site that names `table`.
///
/// Every table-specific resolver in this module starts here: the accessor is
/// what ties a table's name to its code and its data. Without a base only the
/// `lea` encoding is in scope; see [`accessors_naming`].
fn named_accessor(
    sites: &AccessorSites,
    img: &[u8],
    table: &[u8],
) -> Result<AccessorSite, String> {
    let named = accessors_naming(sites, img, table)?;
    // Which half of the census was in scope, so an error says what was and was
    // not searched rather than only how much of it there was.
    let scope = if sites.image_base.is_some() { "any encoding" } else { "the lea encoding" };
    match named.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!(
            "no accessor of {scope} names \"{}\"; scanned: {}",
            String::from_utf8_lossy(table),
            accessor_census(sites)
        )),
        many => Err(format!(
            "{} accessors of {scope} name \"{}\", expected exactly one: {:x?}",
            many.len(),
            String::from_utf8_lossy(table),
            many.iter().map(|s| s.at).collect::<Vec<_>>()
        )),
    }
}

/// Resolve the **RVA** of the global pointer slot holding the manager object
/// for the table named `table` (e.g. [`ITEM_TABLE`], [`GIMMICK_TABLE`]).
///
/// `img` is the image laid out by RVA (`MainModule::bytes()` in the game, or
/// [`crate::pe::file_to_image`] on the exe file). The result is an RVA, not a
/// virtual address: callers add the module base themselves. On build 26949954
/// this answers `0x73F21D8` for `iteminfo` and `0x73F2200` for `gimmickinfo`
/// (`0x7246370` and `0x7246398` on 26636972).
///
/// The slot is the one the callers of the named accessor's getter load (see
/// the module docs). Scans the image on every call. A caller resolving more
/// than one table should hold an [`AccessorSites`] and call
/// [`AccessorSites::manager_slot`] instead.
pub fn resolve_manager_slot(img: &[u8], table: &[u8]) -> Result<usize, String> {
    AccessorSites::scan(img, None)?.manager_slot(img, table)
}

/// The **RVA** of the global pointer slot holding the manager object for the
/// table named `table`, resolved through **either** accessor encoding.
///
/// Same answer as [`resolve_manager_slot`] for every table a `lea` encoding
/// names, and the only way to reach the tables named through a pointer cell,
/// `FactionNode` and `Skill` among them. `image_base` is needed solely
/// because of that indirection: the cell's `u64` is the name string's **virtual
/// address**, so the base the image is laid out for is what turns it back into
/// an RVA. Pass the running module's base in the game (`MainModule::base`) and
/// `pe::Headers::image_base` for a file-backed image.
///
/// Scans the image on every call, which is what [`AccessorSites`] exists to
/// stop for a caller with several tables.
pub fn resolve_manager_slot_based(
    img: &[u8],
    image_base: usize,
    table: &[u8],
) -> Result<usize, String> {
    AccessorSites::scan(img, Some(image_base))?.manager_slot(img, table)
}

/// Resolve the `gimmickinfo` record loader in a mapped image.
///
/// `img` is the image laid out by RVA (`MainModule::bytes()` in the game, or
/// [`crate::pe::file_to_image`] on the exe file) and `image_base` is the base
/// it is (or would be) mapped at. Returns `image_base + rva` of the loader,
/// which on build 26949954 is `image_base + 0x3E7730`.
///
/// This is what the gatherer hooks, and the table it wants is the only one
/// it ever wants, so the name stays out of its call. [`resolve_record_loader_for`]
/// is the same thing for any other table.
pub fn resolve_record_loader(img: &[u8], image_base: usize) -> Result<usize, String> {
    resolve_record_loader_for(img, image_base, GIMMICK_TABLE)
}

/// Resolve the record loader for the table named `table`, as `image_base + rva`.
///
/// Every static-info table is loaded by its own copy of one loader template,
/// reached through that table's accessor, so this is [`resolve_record_loader`]
/// with the name spelled out. Whichever it is, it opens with [`LOADER_PREFIX`]:
/// the resolver checks that before answering. A caller about to hook it must
/// still check its own stolen bytes ([`LOADER_PROLOGUE`] for `gimmickinfo`)
/// before patching (the image can change between the two).
///
/// See the module docs for why this goes through the accessor instead of
/// signature-scanning the loader directly.
pub fn resolve_record_loader_for(
    img: &[u8],
    image_base: usize,
    table: &[u8],
) -> Result<usize, String> {
    AccessorSites::scan(img, Some(image_base))?.record_loader(img, image_base, table)
}

impl AccessorSites {
    /// [`resolve_record_loader_for`] against sites already found.
    /// `image_base` here is the base the returned **address** is built against,
    /// and is deliberately separate from the one [`Self::scan`] was given.
    ///
    /// The two are the same number in practice and not the same job. The scan's
    /// base decides which encodings can be matched to a name at all; this one
    /// is only the addend. Keeping them apart is what lets a caller that knows
    /// its table is named by a `lea` encoding scan without a base and still be
    /// handed an address, which is `desert_harvest::gatherer`'s whole startup.
    pub fn record_loader(
        &self,
        img: &[u8],
        image_base: usize,
        table: &[u8],
    ) -> Result<usize, String> {
        let site = named_accessor(self, img, table)?;
        let (_, _, rva) = self.loader_call(img, &site)?;
        image_base
            .checked_add(rva)
            .ok_or_else(|| format!("image base 0x{image_base:X} + rva 0x{rva:X} overflows"))
    }

    /// What the accessor naming `table` fills into the stream before its
    /// loader call, read by [`parse_stream_fill`]. The gatherer asks for
    /// `gimmickinfo`'s at install time, before the hook goes in, so the hook
    /// reads the stream at the offsets this build actually uses and knows
    /// whether it holds one record.
    pub fn stream_fill(&self, img: &[u8], table: &[u8]) -> Result<StreamFill, String> {
        let site = named_accessor(self, img, table)?;
        let (b, _, _) = self.loader_call(img, &site)?;
        stream_fill_at(img, &site, b).ok_or_else(|| {
            format!(
                "the stream fill between the accessor's call at +0x{:X} and the loader call at \
                 +0x{b:X} does not parse",
                site.call_at
            )
        })
    }

    /// [`Self::stream_fill`]'s offsets alone.
    pub fn stream_layout(&self, img: &[u8], table: &[u8]) -> Result<StreamLayout, String> {
        self.stream_fill(img, table).map(|f| f.layout)
    }
}

/// [`parse_stream_fill`] over the bytes between `site`'s file-load call (its
/// `E8` and rel32) and the loader call at `b`, with the disp8 of the loader
/// call's own `lea r9,[rbp+d8]` (`4C 8D 4D d8`, the byte at `b + 3`).
fn stream_fill_at(img: &[u8], site: &AccessorSite, b: usize) -> Option<StreamFill> {
    let r9_disp = *img.get(b.checked_add(3)?)? as i8;
    let code = img.get(site.call_at.checked_add(5)?..b)?;
    parse_stream_fill(code, r9_disp)
}

/// [`AccessorSites::stream_layout`] for `gimmickinfo`, scanning first.
pub fn resolve_stream_layout(img: &[u8], image_base: usize) -> Result<StreamLayout, String> {
    AccessorSites::scan(img, Some(image_base))?.stream_layout(img, GIMMICK_TABLE)
}

// ---------------------------------------------------------------------------
// The parsed record layout, probed
// ---------------------------------------------------------------------------

/// Where the yields live in a *parsed* `gimmickinfo` record object, as the
/// gatherer's live re-apply path reads it: the key, the output list (a
/// pointer and a `u32` count), the list entry stride and its key field, and
/// the item id and the `u64` min/max inside each block object. All offsets.
///
/// [`ParsedLayout::OLD`] was read off the deserializer on build 25116796
/// (`docs/reference-internals.md` section 16) and held through 25477059. On
/// 26361232 the key is no longer at `+0x08` on any of the 279 remembered
/// records, so the layout is probed at runtime ([`probe_parsed_layout`]) from
/// what the load path already remembered, the way the stream layout and the
/// header shape are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedLayout {
    /// `u32` record key.
    pub key: usize,
    /// Where the list header is: `None` when it is inline in the record
    /// object (through 25477059), `Some(h)` when the object holds a pointer
    /// to it at `+h` (26361232). [`Self::list`] and [`Self::count`] are
    /// offsets into whichever it is.
    pub head: Option<usize>,
    /// Pointer to the list's entries, in the list header.
    pub list: usize,
    /// `u32` entry count, in the list header.
    pub count: usize,
    /// Bytes per list entry; the block pointer is at `entry+0`.
    pub entry: usize,
    /// The entry's own `u32` key field, zero on every gather record, when the
    /// layout has one (`entry+8` with 16-byte entries).
    pub entry_item: Option<usize>,
    /// `u32` item id in the block.
    pub block_item: usize,
    /// `u64` minimum in the block.
    pub block_min: usize,
    /// `u64` maximum in the block.
    pub block_max: usize,
}

impl ParsedLayout {
    /// Build 25116796 through 25477059.
    pub const OLD: Self = Self {
        key: 0x08,
        head: None,
        list: 0x278,
        count: 0x280,
        entry: 16,
        entry_item: Some(8),
        block_item: 0x68,
        block_min: 0x20,
        block_max: 0x28,
    };

    /// Build 26361232, read off three `Debug=1` launches (2026-11-01) with
    /// [`find_item_paths`] on the well (key 1001081) and `mine_rock_09`
    /// (1001482): the key at `+0x10` (a copy at `+0x44`), and at `+0x128` a
    /// pointer to the output list's header, `{u64 entries, u32 size, u32 cap}`
    /// (mine rock: `{0x39EBAD09FC0, 3, 3}`). The entries are 16 bytes as
    /// before, the block pointer at `+0` and the zero key field at `+8`, and
    /// the block is unchanged: item at `+0x68`, min/max at `+0x20`/`+0x28`
    /// (the well's read 22008 and 10/10 at Foraging=2, the mine rock's
    /// 1000689 and 1/1). The header is no longer inline: the record object
    /// shrank, and the `+0x70`/`+0x78`/`+0x80` pointers beside it lead to the
    /// neighbouring headers of the record's other lists.
    pub const NEW: Self = Self { key: 0x10, head: Some(0x128), list: 0x0, count: 0x8, ..Self::OLD };

    /// Build 26949954, derived offline and **confirmed in game 2026-11-29**
    /// (`[live] parsed layout: key +0x8, list +0x128 -> +0x0, count +0x128 ->
    /// +0x8, entry 16, block item +0x80, min +0x38, max +0x40 (probed against
    /// 294 remembered records)`, then three re-apply passes with `0 skipped`;
    /// the line says `probed` for a known layout too, since
    /// [`probe_parsed_layout`] tries [`Self::KNOWN`] first and the caller logs
    /// its answer in one format). Every
    /// `*Info` record lost its 8-byte string key, so the deserializer
    /// `+0x17EFF90` now stores the record's leading `u32` key at `+0x08` (its
    /// first `mov [rdi+0x8],eax`), `staticInfoIndex` at `+0x0C` and
    /// `isBlocked` at `+0x10`; `dropInfoDataList` is still at `+0x128`. The
    /// `DropInfoData` block grew 0x18 bytes in front of its scalars (its three
    /// condition fields became 8 bytes each, `analysis/field-offsets-26949954`):
    /// `minValue` `+0x20` -> `+0x38`, `maxValue` `+0x28` -> `+0x40`, and the
    /// item key (`keyRaw`, read into `[rsi+0x80]` by the block reader at
    /// `+0x1D5B2A0`) `+0x68` -> `+0x80`.
    pub const LAZY: Self = Self { key: 0x08, block_item: 0x80, block_min: 0x38, block_max: 0x40, ..Self::NEW };

    /// The layouts tried before the general probe, in order. The probe itself
    /// only searches inline headers (`head: None`).
    pub const KNOWN: [Self; 3] = [Self::OLD, Self::NEW, Self::LAZY];

    /// `key +0x8, list +0x278, count +0x280, ...` for an inline header, `key
    /// +0x10, list +0x128 -> +0x0, count +0x128 -> +0x8, ...` for one behind a
    /// pointer, the way the log names a layout.
    pub fn describe(&self) -> String {
        let via = self.head.map(|h| format!("+0x{h:x} -> ")).unwrap_or_default();
        format!(
            "key +0x{:x}, list {via}+0x{:x}, count {via}+0x{:x}, entry {}, block item +0x{:x}, min +0x{:x}, max +0x{:x}",
            self.key, self.list, self.count, self.entry, self.block_item, self.block_min, self.block_max
        )
    }
}

/// One remembered record to probe against: its key, the address of its
/// parsed object, and its vanilla output blocks `(item, min, max)` in list
/// order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSample {
    pub key: u32,
    pub obj: usize,
    pub blocks: Vec<(u32, u64, u64)>,
}

/// How much of a parsed record object the probe reads.
pub const PARSED_WINDOW: usize = 0x400;
/// How much of a block object the probe reads.
pub const BLOCK_WINDOW: usize = 0x100;
/// The largest multiplier a record can have been loaded at. Current values
/// are `vanilla * k` for the multiplier in force when the record loaded, which
/// is not remembered, so min/max offsets are matched by "the same whole
/// factor `k` in `1..=MAX_LOAD_MULT` for both halves of a block".
pub const MAX_LOAD_MULT: u64 = 1000;
/// Entry strides tried, in order: the old one first.
const ENTRY_STRIDES: [usize; 3] = [16, 8, 24];

/// Read up to `max` bytes at `addr`, shrinking by halves when the full window
/// will not read (an object near the end of a mapping, or a short list).
/// `None` below 0x10.
fn read_window<R: Fn(usize, usize) -> Option<Vec<u8>>>(read: &R, addr: usize, max: usize) -> Option<Vec<u8>> {
    let mut n = max;
    while n >= 0x10 {
        if let Some(b) = read(addr, n) {
            return Some(b);
        }
        n /= 2;
    }
    None
}

fn usize_at(b: &[u8], o: usize) -> Option<usize> {
    u64_at(b, o).and_then(|v| usize::try_from(v).ok())
}

/// The factor `k` with `cur == vanilla * k`, `1 <= k <= MAX_LOAD_MULT`.
fn load_factor(cur: u64, vanilla: u64) -> Option<u64> {
    if vanilla == 0 || !cur.is_multiple_of(vanilla) {
        return None;
    }
    let k = cur / vanilla;
    (1..=MAX_LOAD_MULT).contains(&k).then_some(k)
}

/// The factor `k` with `cur_min == min * k` and `cur_max == max * k`,
/// `1 <= k <= MAX_LOAD_MULT`: what a block whose yields are vanilla times one
/// whole multiplier reads. `None` for anything else, which is a field that is
/// not this block's min/max, or a value something other than this plugin
/// wrote.
pub fn vanilla_factor(cur_min: u64, cur_max: u64, min: u64, max: u64) -> Option<u64> {
    let k = load_factor(cur_min, min)?;
    (load_factor(cur_max, max)? == k).then_some(k)
}

/// Do the block bytes `b` hold `(item, min, max)` at `l`'s offsets?
fn block_fits(b: &[u8], l: &ParsedLayout, (item, min, max): (u32, u64, u64)) -> bool {
    let (Some(i), Some(lo), Some(hi)) = (u32_at(b, l.block_item), u64_at(b, l.block_min), u64_at(b, l.block_max)) else {
        return false;
    };
    i == item && matches!((load_factor(lo, min), load_factor(hi, max)), (Some(a), Some(c)) if a == c)
}

/// One block as the probe holds it: its bytes, its list entry's bytes, and
/// the remembered `(item, min, max)`.
type ProbedBlock = (Vec<u8>, Vec<u8>, (u32, u64, u64));

/// Every block of every sample under `l`'s list offsets, as `(block bytes,
/// entry bytes, remembered block)`; `None` as soon as one does not read.
/// The list header's bytes for the record object at `obj` (window `w`): `w`
/// itself for an inline header, else `span` bytes at the pointer the object
/// holds at `head`. That pointer is read straight from `obj + head` when the
/// window came back too short to hold it.
fn list_header<'w, R: Fn(usize, usize) -> Option<Vec<u8>>>(
    w: &'w [u8],
    obj: usize,
    head: Option<usize>,
    span: usize,
    read: &R,
) -> Option<std::borrow::Cow<'w, [u8]>> {
    match head {
        None => Some(std::borrow::Cow::Borrowed(w)),
        Some(h) => {
            let at = usize_at(w, h)
                .or_else(|| usize_at(&read(obj.checked_add(h)?, 8)?, 0))
                .filter(|&p| crate::manager::plausible(p))?;
            Some(std::borrow::Cow::Owned(read(at, span)?))
        }
    }
}

fn blocks_under<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    samples: &[(ParsedSample, Vec<u8>)],
    head: Option<usize>,
    list: usize,
    entry: usize,
    read: &R,
) -> Option<Vec<ProbedBlock>> {
    let mut out = Vec::new();
    for (s, w) in samples {
        let header = list_header(w, s.obj, head, list + 8, read)?;
        let data = usize_at(&header, list)?;
        if !crate::manager::plausible(data) {
            return None;
        }
        let n = s.blocks.len();
        let entries = read(data, n.checked_mul(entry)?)?;
        for (i, &rb) in s.blocks.iter().enumerate() {
            let e = entries.get(i * entry..(i + 1) * entry)?.to_vec();
            let block = usize_at(&e, 0)?;
            if !crate::manager::plausible(block) {
                return None;
            }
            out.push((read_window(read, block, BLOCK_WINDOW)?, e, rb));
        }
    }
    Some(out)
}

/// Does `l` describe every sample: the key, the count, a readable list of
/// readable blocks, each with the remembered item and a whole multiple of the
/// remembered min and max?
fn layout_fits<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    samples: &[(ParsedSample, Vec<u8>)],
    l: &ParsedLayout,
    read: &R,
) -> bool {
    let span = (l.list + 8).max(l.count + 4);
    let heads_ok = samples.iter().all(|(s, w)| {
        u32_at(w, l.key) == Some(s.key)
            && list_header(w, s.obj, l.head, span, read)
                .and_then(|h| u32_at(&h, l.count))
                .map(|c| c as usize)
                == Some(s.blocks.len())
    });
    if !heads_ok {
        return false;
    }
    let Some(blocks) = blocks_under(samples, l.head, l.list, l.entry, read) else { return false };
    blocks.iter().all(|(b, e, rb)| {
        block_fits(b, l, *rb) && l.entry_item.is_none_or(|o| u32_at(e, o) == Some(0))
    })
}

/// The offsets `step`-aligned in `0..len` for which `pred(sample index,
/// offset)` holds on every sample.
fn common_offsets(len: usize, step: usize, n: usize, pred: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    (0..len).step_by(step).filter(|&o| (0..n).all(|i| pred(i, o))).collect()
}

/// Derive the parsed record layout from remembered records.
///
/// `read(addr, len)` is a guarded read of `len` bytes (in the game,
/// `safe::read_into`); everything else here is pure. The old layout is
/// tried first and wins if it fits every sample, so a build where nothing
/// moved costs one check. Otherwise, each step narrows a candidate set by
/// what holds on **every** sample:
///
/// 1. the key: aligned `u32`s in the first [`PARSED_WINDOW`] bytes equal to
///    the record's key; every offset that remains is carried forward;
/// 2. the list: an aligned pointer and an aligned `u32` equal to the block
///    count, under each entry stride in turn (16, then 8, then 24), whose
///    entries' first `u64` is a readable block pointer;
/// 3. the block: the one `u32` offset holding the item id, and the one pair of
///    `u64` offsets holding the same whole multiple of the remembered min and
///    max, consistent across every block of every sample.
///
/// The known layouts ([`ParsedLayout::KNOWN`]) are tried before any of this.
/// Every full layout that fits every record is collected and handed to
/// [`choose_parsed`], which collapses redundant copies (two key offsets, a
/// vector's size and capacity, two item offsets) and refuses two different
/// structures.
/// The error names the step that failed and how many candidates it had.
pub fn probe_parsed_layout<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    samples: &[ParsedSample],
    read: R,
) -> Result<ParsedLayout, String> {
    let usable: Vec<(ParsedSample, Vec<u8>)> = samples
        .iter()
        .filter(|s| !s.blocks.is_empty())
        .filter_map(|s| Some((s.clone(), read_window(&read, s.obj, PARSED_WINDOW)?)))
        .collect();
    if usable.is_empty() {
        return Err(format!("none of {} remembered records' objects would read", samples.len()));
    }
    for known in ParsedLayout::KNOWN {
        if layout_fits(&usable, &known, &read) {
            return Ok(known);
        }
    }
    let len = usable.iter().map(|(_, w)| w.len()).min().unwrap_or(0);
    let at = |i: usize| usable.get(i);

    // Every offset that holds the key on every record is carried forward: on
    // 26361232 the key sits at +0x10 and again at +0x44, and either copy
    // identifies the record equally well.
    let keys = common_offsets(len, 4, usable.len(), |i, o| {
        at(i).is_some_and(|(s, w)| u32_at(w, o) == Some(s.key))
    });
    if keys.is_empty() {
        return Err(format!("key: 0 candidate offsets across {} records", usable.len()));
    }
    let counts = common_offsets(len, 4, usable.len(), |i, o| {
        !keys.contains(&o) && at(i).is_some_and(|(s, w)| u32_at(w, o).map(|c| c as usize) == Some(s.blocks.len()))
    });
    let lists = common_offsets(len, 8, usable.len(), |i, o| {
        at(i).is_some_and(|(_, w)| usize_at(w, o).is_some_and(crate::manager::plausible))
    });
    if counts.is_empty() || lists.is_empty() {
        // The near miss: the offset holding the block count on the most
        // records, which says whether the count moved or is not stored as a
        // plain `u32` at all.
        let best = (0..len)
            .step_by(4)
            .filter(|o| !keys.contains(o))
            .map(|o| {
                let n = usable
                    .iter()
                    .filter(|(s, w)| u32_at(w, o).map(|c| c as usize) == Some(s.blocks.len()))
                    .count();
                (n, o)
            })
            .max_by_key(|&(n, o)| (n, usize::MAX - o));
        return Err(format!(
            "list: {} count candidates and {} pointer candidates across {} records ({} key candidates{})",
            counts.len(),
            lists.len(),
            usable.len(),
            keys.len(),
            best.map(|(n, o)| format!("; best count offset +0x{o:x} on {n} of {}", usable.len())).unwrap_or_default()
        ));
    }

    let mut block_why: Option<String> = None;
    for entry in ENTRY_STRIDES {
        let mut found: Vec<ParsedLayout> = Vec::new();
        for &list in &lists {
            // The pointer's eight bytes and the count's four must not overlap.
            let pairs: Vec<usize> = counts.iter().copied().filter(|&c| c + 4 <= list || c >= list + 8).collect();
            if pairs.is_empty() {
                continue;
            }
            let Some(blocks) = blocks_under(&usable, None, list, entry, &read) else { continue };
            match block_offsets(&blocks) {
                Ok((items, minmax)) => {
                    let entry_item = (entry >= 16)
                        .then_some(8)
                        .filter(|&o| blocks.iter().all(|(_, e, _)| u32_at(e, o) == Some(0)));
                    for &key in &keys {
                        for &count in &pairs {
                            for &block_item in &items {
                                for &(block_min, block_max) in &minmax {
                                    let l = ParsedLayout {
                                        key,
                                        head: None,
                                        list,
                                        count,
                                        entry,
                                        entry_item,
                                        block_item,
                                        block_min,
                                        block_max,
                                    };
                                    if layout_fits(&usable, &l, &read) {
                                        found.push(l);
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    block_why.get_or_insert(format!("entry {entry}, list +0x{list:x}: {e}"));
                }
            }
        }
        if found.is_empty() {
            continue;
        }
        return choose_parsed(&found).map_err(|e| format!("{e} with entry {entry} ({} key candidates)", keys.len()));
    }
    Err(format!(
        "list/block: no pointer/count pair among {} pointers and {} counts led to blocks holding the \
         remembered item and yields, under entry strides 16, 8 or 24 ({} key candidates at {:x?}{})",
        lists.len(),
        counts.len(),
        keys.len(),
        keys,
        block_why.map(|w| format!("; first block failure: {w}")).unwrap_or_default()
    ))
}

/// Where a `u32` equal to `item` sits in memory reachable from `start` by
/// following aligned plausible pointers, as offset paths: `[a, b, c]` means
/// `*(*(start + a) + b) + c` holds the item. Breadth first, at most
/// `max_depth` pointers deep, at most `max_nodes` windows read
/// ([`PARSED_WINDOW`] bytes at `start`, [`BLOCK_WINDOW`] beyond), at most
/// `max_hits` paths, each address visited once. `read` is a guarded read.
///
/// The `Debug=1` live path runs this from a remembered record's object to its
/// first block's item id when the parsed-layout probe fails: the path it
/// prints is the record -> list -> entry -> block chain, offsets included.
pub fn find_item_paths<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    start: usize,
    item: u32,
    read: R,
    max_depth: usize,
    max_nodes: usize,
    max_hits: usize,
) -> Vec<Vec<usize>> {
    let mut hits = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::from([(start, Vec::new())]);
    let mut nodes = 0usize;
    while let Some((addr, path)) = queue.pop_front() {
        if nodes >= max_nodes || hits.len() >= max_hits {
            break;
        }
        if !seen.insert(addr) {
            continue;
        }
        nodes += 1;
        let window = if path.is_empty() { PARSED_WINDOW } else { BLOCK_WINDOW };
        let Some(b) = read_window(&read, addr, window) else { continue };
        for o in (0..b.len()).step_by(4) {
            if u32_at(&b, o) == Some(item) && hits.len() < max_hits {
                let mut p: Vec<usize> = path.clone();
                p.push(o);
                hits.push(p);
            }
        }
        if path.len() < max_depth {
            for o in (0..b.len()).step_by(8) {
                if let Some(p) = usize_at(&b, o).filter(|&p| crate::manager::plausible(p)) {
                    let mut next = path.clone();
                    next.push(o);
                    queue.push_back((p, next));
                }
            }
        }
    }
    hits
}

/// One layout out of every one that fit every record.
///
/// Layouts that agree on the structure (the list, the entry stride and key
/// field, and the block's min/max) and differ only in which copy of a
/// redundant field they read are the same answer: the lowest key offset, the
/// count right after its pointer when there is one (a `{ptr, u32 size, u32
/// cap}` vector reads the same number twice while it is full) else the lowest,
/// and the lowest item offset are taken. Two different structures are an
/// ambiguity, and refused.
pub fn choose_parsed(found: &[ParsedLayout]) -> Result<ParsedLayout, String> {
    let shape = |l: &ParsedLayout| (l.head, l.list, l.entry, l.entry_item, l.block_min, l.block_max);
    let mut shapes: Vec<_> = found.iter().map(shape).collect();
    shapes.sort_unstable();
    shapes.dedup();
    let [only] = shapes.as_slice() else {
        return Err(format!(
            "list: {} different layouts fit every record (list, entry, min, max: {:x?})",
            shapes.len(),
            shapes.iter().map(|s| (s.1, s.2, s.4, s.5)).collect::<Vec<_>>()
        ));
    };
    let same: Vec<&ParsedLayout> = found.iter().filter(|l| shape(l) == *only).collect();
    let pick = |f: fn(&ParsedLayout) -> usize| same.iter().map(|l| f(l)).min();
    let (Some(key), Some(block_item)) = (pick(|l| l.key), pick(|l| l.block_item)) else {
        return Err("list: nothing fit".to_string());
    };
    let count = same
        .iter()
        .map(|l| l.count)
        .find(|&c| c == only.1 + 8)
        .or_else(|| pick(|l| l.count))
        .unwrap_or(only.1 + 8);
    Ok(ParsedLayout {
        key,
        head: only.0,
        list: only.1,
        count,
        entry: only.2,
        entry_item: only.3,
        block_item,
        block_min: only.4,
        block_max: only.5,
    })
}

// ---------------------------------------------------------------------------
// Reading a parsed record under a layout, and picking the layout and the name
// offset from the records the manager holds (the looter's side of the
// 26361232 move: it has no remembered samples, only keys and names)
// ---------------------------------------------------------------------------

/// One output block of a parsed record, as [`parsed_outputs`] reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedOutput {
    /// Item id, from the block (`block_item`).
    pub item: u32,
    /// `u64` minimum, already multiplied if the load-time hook patched it.
    pub min: u64,
    /// `u64` maximum, likewise.
    pub max: u64,
}

/// Every output block of the parsed record object at `obj` under `l`, in list
/// order: the list header inline at `obj` (`head: None`) or behind the
/// pointer at `obj + head`, then `count` entries of `entry` bytes from the
/// list pointer, each holding its block pointer at `+0`.
///
/// The item id is the block's own (`block_item`, the low dword of the `u64`
/// at `+0x68` on both known builds). The entry's key field (`entry_item`) is
/// zero on every gather record on both builds and is cross-checked only when
/// it is not: a nonzero value that disagrees with the block refuses the
/// record. Any other surprise (an empty or oversized list, a pointer that is
/// not [`plausible`](crate::manager::plausible), a zero item, `min == 0`,
/// `min > max`, `max > MAX_QTY`) returns `None` for the whole record rather
/// than a half-right list. `read(addr, len)` is a guarded read, all or
/// nothing.
pub fn parsed_outputs<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    obj: usize,
    l: &ParsedLayout,
    read: &R,
) -> Option<Vec<ParsedOutput>> {
    let ptr_at = |addr: usize| -> Option<usize> {
        usize_at(&read(addr, 8)?, 0).filter(|&p| crate::manager::plausible(p))
    };
    if l.entry < 8 {
        return None;
    }
    let base = match l.head {
        None => obj,
        Some(h) => ptr_at(obj.checked_add(h)?)?,
    };
    let data = ptr_at(base.checked_add(l.list)?)?;
    let count = u32_at(&read(base.checked_add(l.count)?, 4)?, 0)?;
    if count == 0 || count > MAX_COUNT {
        return None;
    }
    let n = count as usize;
    let entries = read(data, n.checked_mul(l.entry)?)?;
    let span = (l.block_item + 4).max(l.block_min + 8).max(l.block_max + 8);
    let mut out = Vec::with_capacity(n);
    for e in entries.chunks_exact(l.entry) {
        let block = usize_at(e, 0).filter(|&p| crate::manager::plausible(p))?;
        let b = read(block, span)?;
        let item = u32_at(&b, l.block_item).filter(|&i| i != 0)?;
        if let Some(o) = l.entry_item {
            let echoed = u32_at(e, o)?;
            if echoed != 0 && echoed != item {
                return None;
            }
        }
        let (min, max) = (u64_at(&b, l.block_min)?, u64_at(&b, l.block_max)?);
        if min == 0 || min > max || max > MAX_QTY {
            return None;
        }
        out.push(ParsedOutput { item, min, max });
    }
    Some(out)
}

/// A tally over parsed record objects of which [`ParsedLayout::KNOWN`]
/// layout reads them: a record votes for a layout when the `u32` at its
/// `key` is a known gather key (the caller's `is_known_key`, in the plugin
/// `collect::family_by_key`) **and** its output list reads cleanly
/// ([`parsed_outputs`]). Under the wrong layout the key offset holds a
/// pointer's low half or a neighbouring field, which is not one of 279 gather
/// keys, so a wrong layout collects no votes at all in practice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutVote {
    hits: [usize; ParsedLayout::KNOWN.len()],
}

impl LayoutVote {
    /// Count `obj` toward every known layout that reads it.
    pub fn observe<R: Fn(usize, usize) -> Option<Vec<u8>>>(
        &mut self,
        obj: usize,
        is_known_key: impl Fn(u32) -> bool,
        read: &R,
    ) {
        for (l, h) in ParsedLayout::KNOWN.iter().zip(self.hits.iter_mut()) {
            let key = obj.checked_add(l.key).and_then(|a| read(a, 4)).and_then(|b| u32_at(&b, 0));
            if key.is_some_and(&is_known_key) && parsed_outputs(obj, l, read).is_some() {
                *h += 1;
            }
        }
    }

    /// Votes per layout, in [`ParsedLayout::KNOWN`] order.
    pub fn hits(&self) -> &[usize] {
        &self.hits
    }

    /// The most votes any one layout has.
    pub fn best(&self) -> usize {
        self.hits.iter().copied().max().unwrap_or(0)
    }

    /// The layout with the most votes, when it has at least `min` and no
    /// other layout has as many. A tie is refused rather than guessed.
    pub fn verdict(&self, min: usize) -> Option<ParsedLayout> {
        let best = self.best();
        if best < min.max(1) || self.hits.iter().filter(|&&h| h == best).count() != 1 {
            return None;
        }
        let i = self.hits.iter().position(|&h| h == best)?;
        ParsedLayout::KNOWN.get(i).copied()
    }
}

/// Where a parsed record object keeps its name: a C string reached from the
/// pointer at `obj + offset` through `derefs` pointers (`2` is
/// `**(obj+offset)`, the shape through 25477059 at `+0x10`; `1` is
/// `*(obj+offset)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameAt {
    pub offset: usize,
    pub derefs: u8,
}

impl NameAt {
    /// `**(rec+0x10)`, build 25116796 through 25477059.
    pub const OLD: Self = Self { offset: 0x10, derefs: 2 };

    /// `**(rec+0x10)` / `*(rec+0x10)`, the way the log names it.
    pub fn describe(&self) -> String {
        format!("{}(rec+0x{:x})", "*".repeat(self.derefs as usize), self.offset)
    }
}

/// Name offsets the probe tries: `0..NAME_PROBE_END`, 8-aligned.
pub const NAME_PROBE_END: usize = 0x60;
const NAME_SLOTS: usize = NAME_PROBE_END / 8;
/// The longest record name read, terminator included.
const NAME_MAX: usize = 64;
/// Indirections tried per offset, in order of preference.
const NAME_DEREFS: [u8; 2] = [2, 1];

/// The name at `at` in the parsed record object `obj`: a NUL-terminated run of
/// at least three printable ASCII bytes inside the first [`NAME_MAX`]. `None`
/// for anything else.
pub fn read_name_at<R: Fn(usize, usize) -> Option<Vec<u8>>>(obj: usize, at: NameAt, read: &R) -> Option<String> {
    let mut p = obj.checked_add(at.offset)?;
    for _ in 0..at.derefs {
        p = usize_at(&read(p, 8)?, 0).filter(|&q| crate::manager::plausible(q))?;
    }
    let b = read_window(read, p, NAME_MAX)?;
    let end = b.iter().position(|&c| c == 0)?;
    let s = b.get(..end)?;
    if s.len() < 3 || !s.iter().all(|c| (0x20..0x7F).contains(c)) {
        return None;
    }
    String::from_utf8(s.to_vec()).ok()
}

/// A tally over parsed record objects of which [`NameAt`] holds their known
/// name: for each object whose name is known (in the plugin, the
/// `collect` row for the key the latched layout reads), every candidate in
/// `0..NAME_PROBE_END` under both indirections that reads that exact name,
/// case-insensitively, gets a vote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameVote {
    hits: [[usize; NAME_DEREFS.len()]; NAME_SLOTS],
}

impl NameVote {
    /// Count `obj`, whose name should be `expected`.
    pub fn observe<R: Fn(usize, usize) -> Option<Vec<u8>>>(&mut self, obj: usize, expected: &str, read: &R) {
        for (slot, row) in self.hits.iter_mut().enumerate() {
            for (&derefs, h) in NAME_DEREFS.iter().zip(row.iter_mut()) {
                let at = NameAt { offset: slot * 8, derefs };
                if read_name_at(obj, at, read).is_some_and(|s| s.eq_ignore_ascii_case(expected)) {
                    *h += 1;
                }
            }
        }
    }

    /// The most votes any one candidate has.
    pub fn best(&self) -> usize {
        self.hits.iter().flatten().copied().max().unwrap_or(0)
    }

    /// The first candidate, by offset and then by indirection (`**` before
    /// `*`), with at least `min` votes.
    pub fn verdict(&self, min: usize) -> Option<NameAt> {
        self.hits.iter().enumerate().find_map(|(slot, row)| {
            NAME_DEREFS
                .iter()
                .zip(row.iter())
                .find(|(_, h)| **h >= min.max(1))
                .map(|(&derefs, _)| NameAt { offset: slot * 8, derefs })
        })
    }
}

// ---------------------------------------------------------------------------
// The parsed *item* record layout (`iteminfo`): where the key and the name
// sit, picked from the records the manager holds
// ---------------------------------------------------------------------------
//
// Through 25477059 an item record was `u32 key @0` and its name
// `**(rec+0x08)`. On 26361232 the looter read heap-pointer halves as keys
// there and no name at all, which is the shape of the gimmick record's move
// (key `+0x08` -> `+0x10`, name `**(rec+0x10)` -> `**(rec+0x08)`). Nothing in
// the item table says which offset holds what, so the probe does not assume
// the analogy: the key is the offset where several item ids the gimmick
// records pay out are found, unique across the table, and the name is the
// place most records read a plausible identifier from.

/// Where a parsed item record keeps its key and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemLayout {
    /// Offset of the `u32` item key.
    pub key: usize,
    /// Where the name is.
    pub name: NameAt,
}

impl ItemLayout {
    /// `u32 key @0`, name `**(rec+0x08)`: build 25116796 through 25477059.
    pub const OLD: Self = Self { key: 0, name: NameAt { offset: 0x08, derefs: 2 } };

    /// `key +0x8, name **(rec+0x0)`, the way the log names it.
    pub fn describe(&self) -> String {
        format!("key +0x{:x}, name {}", self.key, self.name.describe())
    }

    /// The key's four bytes do not overlap the name's pointer cell: a key
    /// offset that reads half of the name pointer is not a key.
    pub fn consistent(&self) -> bool {
        let (k, n) = (self.key, self.name.offset);
        k.saturating_add(4) <= n || n.saturating_add(8) <= k
    }
}

/// Key offsets the item probe tries: `0..ITEM_KEY_PROBE_END`, 4-aligned.
pub const ITEM_KEY_PROBE_END: usize = 0x20;
const ITEM_KEY_SLOTS: usize = ITEM_KEY_PROBE_END / 4;
/// Item key 1, which the bag names `Money_Copper`.
pub const MONEY_ITEM_KEY: u32 = 1;
/// The name item key [`MONEY_ITEM_KEY`] has, compared case-insensitively.
pub const MONEY_ITEM_NAME: &str = "Money_Copper";

/// How one key offset fared over the walked item records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemKeyScore {
    /// Distinct known item ids found as a key at this offset.
    pub known: usize,
    /// No two records read the same value here.
    pub unique: bool,
}

/// The `u32` at every candidate key offset of every item record walked, kept
/// in walk order so the record behind a key can be found again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemKeyVote {
    objs: Vec<usize>,
    keys: [Vec<u32>; ITEM_KEY_SLOTS],
}

impl ItemKeyVote {
    /// Read `obj`'s first [`ITEM_KEY_PROBE_END`] bytes. An unreadable record
    /// is skipped and not counted.
    pub fn observe<R: Fn(usize, usize) -> Option<Vec<u8>>>(&mut self, obj: usize, read: &R) {
        let Some(b) = read(obj, ITEM_KEY_PROBE_END) else { return };
        let vals: Option<Vec<u32>> = (0..ITEM_KEY_SLOTS).map(|i| u32_at(&b, i * 4)).collect();
        let Some(vals) = vals else { return };
        self.objs.push(obj);
        for (v, k) in self.keys.iter_mut().zip(vals) {
            v.push(k);
        }
    }

    /// Records read.
    pub fn records(&self) -> usize {
        self.objs.len()
    }

    /// Per candidate offset, in offset order.
    pub fn scores(&self, known: &std::collections::HashSet<u32>) -> [ItemKeyScore; ITEM_KEY_SLOTS] {
        let mut out = [ItemKeyScore::default(); ITEM_KEY_SLOTS];
        for (s, v) in out.iter_mut().zip(&self.keys) {
            let mut sorted = v.clone();
            sorted.sort_unstable();
            let before = sorted.len();
            sorted.dedup();
            s.unique = sorted.len() == before;
            s.known = sorted.iter().filter(|k| known.contains(k)).count();
        }
        out
    }

    /// The key offset: unique over at least `min_records` records and holding
    /// at least `min_known` of the `known` ids, the most of any such offset.
    /// A tie is refused rather than guessed.
    pub fn verdict(&self, known: &std::collections::HashSet<u32>, min_records: usize, min_known: usize) -> Option<usize> {
        if self.records() < min_records.max(1) {
            return None;
        }
        let scores = self.scores(known);
        let ok = |s: &ItemKeyScore| s.unique && s.known >= min_known.max(1);
        let best = scores.iter().filter(|s| ok(s)).map(|s| s.known).max()?;
        let mut at = scores.iter().enumerate().filter(|(_, s)| ok(s) && s.known == best);
        let (i, _) = at.next()?;
        at.next().is_none().then_some(i * 4)
    }

    /// The record whose `u32` at `key_off` is `key`, if one was walked.
    pub fn record_with_key(&self, key_off: usize, key: u32) -> Option<usize> {
        if !key_off.is_multiple_of(4) {
            return None;
        }
        let v = self.keys.get(key_off / 4)?;
        let i = v.iter().position(|&k| k == key)?;
        self.objs.get(i).copied()
    }
}

/// A plausible record identifier: at least three bytes, every one ASCII
/// alphanumeric or `_` (`Money_Copper`, `item_basic_onehand`).
pub fn is_identifier(s: &str) -> bool {
    s.len() >= 3 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// A tally over item records of which [`NameAt`] reads a plausible
/// identifier ([`is_identifier`]), plus which candidates read
/// [`MONEY_ITEM_NAME`] off the money record when that one is walked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemNameVote {
    sampled: usize,
    hits: [[usize; NAME_DEREFS.len()]; NAME_SLOTS],
    money: [[bool; NAME_DEREFS.len()]; NAME_SLOTS],
}

impl ItemNameVote {
    /// Count `obj` toward every candidate that reads an identifier from it.
    pub fn observe<R: Fn(usize, usize) -> Option<Vec<u8>>>(&mut self, obj: usize, read: &R) {
        self.sampled += 1;
        for (slot, row) in self.hits.iter_mut().enumerate() {
            for (&derefs, h) in NAME_DEREFS.iter().zip(row.iter_mut()) {
                let at = NameAt { offset: slot * 8, derefs };
                if read_name_at(obj, at, read).is_some_and(|s| is_identifier(&s)) {
                    *h += 1;
                }
            }
        }
    }

    /// Mark every candidate that reads [`MONEY_ITEM_NAME`] off `obj`, the
    /// record whose key is [`MONEY_ITEM_KEY`].
    pub fn observe_money<R: Fn(usize, usize) -> Option<Vec<u8>>>(&mut self, obj: usize, read: &R) {
        for (slot, row) in self.money.iter_mut().enumerate() {
            for (&derefs, m) in NAME_DEREFS.iter().zip(row.iter_mut()) {
                let at = NameAt { offset: slot * 8, derefs };
                if read_name_at(obj, at, read).is_some_and(|s| s.eq_ignore_ascii_case(MONEY_ITEM_NAME)) {
                    *m = true;
                }
            }
        }
    }

    /// Records sampled.
    pub fn sampled(&self) -> usize {
        self.sampled
    }

    /// The best candidate and its votes, for the log.
    pub fn best(&self) -> Option<(NameAt, usize)> {
        self.candidates().max_by_key(|&(at, h)| (h, std::cmp::Reverse(at.offset)))
    }

    fn candidates(&self) -> impl Iterator<Item = (NameAt, usize)> + '_ {
        self.hits.iter().enumerate().flat_map(|(slot, row)| {
            NAME_DEREFS.iter().zip(row.iter()).map(move |(&derefs, &h)| (NameAt { offset: slot * 8, derefs }, h))
        })
    }

    fn is_money(&self, at: NameAt) -> bool {
        self.money
            .get(at.offset / 8)
            .and_then(|row| NAME_DEREFS.iter().position(|&d| d == at.derefs).and_then(|i| row.get(i)))
            .copied()
            .unwrap_or(false)
    }

    /// Every candidate that read an identifier from more than half the
    /// sampled records and from at least `min`, most votes first, then by
    /// offset and indirection (`**` before `*`).
    pub fn ranked(&self, min: usize) -> Vec<(NameAt, usize)> {
        let mut ok: Vec<(NameAt, usize)> =
            self.candidates().filter(|&(_, h)| h >= min.max(1) && h * 2 > self.sampled).collect();
        // `candidates` yields offset order, `**` first; a stable sort on the
        // votes keeps that order among equals.
        ok.sort_by_key(|&(_, h)| std::cmp::Reverse(h));
        ok
    }

    /// The name's place: a candidate that read an identifier from more than
    /// half the sampled records and from at least `min`. Among several, the
    /// one that read [`MONEY_ITEM_NAME`] off the money record wins, else the
    /// one with the most votes; a tie that the money record does not settle
    /// is refused.
    pub fn verdict(&self, min: usize) -> Option<NameAt> {
        let ok: Vec<(NameAt, usize)> =
            self.candidates().filter(|&(_, h)| h >= min.max(1) && h * 2 > self.sampled).collect();
        let money: Vec<&(NameAt, usize)> = ok.iter().filter(|(at, _)| self.is_money(*at)).collect();
        if let [only] = money.as_slice() {
            return Some(only.0);
        }
        let pool: Vec<(NameAt, usize)> =
            if money.is_empty() { ok } else { money.into_iter().copied().collect() };
        let best = pool.iter().map(|&(_, h)| h).max()?;
        let mut top = pool.iter().filter(|&&(_, h)| h == best);
        let first = top.next()?;
        top.next().is_none().then_some(first.0)
    }
}

/// Records whose names are sampled for [`ItemNameVote`] by [`probe_item_layout`].
pub const ITEM_NAME_SAMPLE: usize = 256;
/// Item records a probe must read before it decides anything.
pub const ITEM_MIN_RECORDS: usize = 32;
/// Known item ids that must be found as keys at the chosen offset.
pub const ITEM_MIN_KNOWN: usize = 3;
/// Records that must read an identifier at the chosen name place.
pub const ITEM_MIN_NAMED: usize = 8;

/// Pick the item record layout from the loaded item record objects `objs`
/// and the item ids `known` to be real (in the plugin, the gimmick records'
/// output items): the key offset by [`ItemKeyVote::verdict`], the name place
/// by [`ItemNameVote::verdict`] over the first [`ITEM_NAME_SAMPLE`] records,
/// cross-checked against the money record's name when the key finds it, and
/// the two must not overlap ([`ItemLayout::consistent`]). `Err` carries the
/// evidence for the log line that says nothing was chosen.
pub fn probe_item_layout<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    objs: &[usize],
    known: &std::collections::HashSet<u32>,
    read: &R,
) -> Result<ItemLayout, String> {
    let mut keys = ItemKeyVote::default();
    let mut names = ItemNameVote::default();
    for (i, &obj) in objs.iter().enumerate() {
        keys.observe(obj, read);
        if i < ITEM_NAME_SAMPLE {
            names.observe(obj, read);
        }
    }
    let key = keys.verdict(known, ITEM_MIN_RECORDS, ITEM_MIN_KNOWN);
    if let Some(money) = key.and_then(|k| keys.record_with_key(k, MONEY_ITEM_KEY)) {
        names.observe_money(money, read);
    }
    let name = names.verdict(ITEM_MIN_NAMED);
    let evidence = || {
        let scores: Vec<String> = keys
            .scores(known)
            .iter()
            .enumerate()
            .map(|(i, s)| format!("+0x{:x}:{}{}", i * 4, s.known, if s.unique { "" } else { "(dup)" }))
            .collect();
        let best = names.best().map(|(at, h)| format!("{} {h}", at.describe())).unwrap_or_else(|| "-".into());
        format!(
            "{} records read, {} known ids; known ids found per key offset [{}]; best name {best} of {} sampled",
            keys.records(),
            known.len(),
            scores.join(" "),
            names.sampled()
        )
    };
    match (key, name) {
        (Some(key), Some(name)) => {
            let l = ItemLayout { key, name };
            if l.consistent() {
                Ok(l)
            } else {
                Err(format!("key +0x{key:x} overlaps the name pointer {}: {}", name.describe(), evidence()))
            }
        }
        (None, _) => Err(format!("no key offset: {}", evidence())),
        (_, None) => Err(format!("no name place: {}", evidence())),
    }
}

/// Where a parsed record keeps its name, for a table with no known name to
/// check against (`characterinfo`): the candidate in `0..NAME_PROBE_END`
/// that reads an identifier ([`is_identifier`]) from the most of the first
/// [`ITEM_NAME_SAMPLE`] records of `objs`, from more than half of them and
/// from at least `min`. A tie goes to the lowest offset (`**` before `*`),
/// the order [`NameVote::verdict`] uses, and the tied places come back beside
/// it so the caller can say so. `Err` carries the evidence for the log.
pub fn probe_record_name<R: Fn(usize, usize) -> Option<Vec<u8>>>(
    objs: &[usize],
    min: usize,
    read: &R,
) -> Result<(NameAt, Vec<NameAt>), String> {
    let mut names = ItemNameVote::default();
    for &obj in objs.iter().take(ITEM_NAME_SAMPLE) {
        names.observe(obj, read);
    }
    let ranked = names.ranked(min);
    let Some(&(first, votes)) = ranked.first() else {
        let best = names.best().map(|(at, h)| format!("{} {h}", at.describe())).unwrap_or_else(|| "-".into());
        return Err(format!(
            "no place reads an identifier from more than half of {} sampled records (best {best}, need {})",
            names.sampled(),
            min.max(1)
        ));
    };
    let tied = ranked.iter().skip(1).filter(|&&(_, h)| h == votes).map(|&(at, _)| at).collect();
    Ok((first, tied))
}

/// Item offset candidates, and `(min, max)` offset pair candidates.
type BlockCandidates = (Vec<usize>, Vec<(usize, usize)>);

/// Every item offset, and every `(min, max)` offset pair, that every block
/// agrees on; an error naming the half with no candidate at all.
fn block_offsets(blocks: &[ProbedBlock]) -> Result<BlockCandidates, String> {
    let len = blocks.iter().map(|(b, _, _)| b.len()).min().unwrap_or(0);
    let n = blocks.len();
    let b = |i: usize| blocks.get(i);
    let items = common_offsets(len, 4, n, |i, o| b(i).is_some_and(|(x, _, (it, _, _))| u32_at(x, o) == Some(*it)));
    let mins = common_offsets(len, 8, n, |i, o| {
        b(i).is_some_and(|(x, _, (_, mn, _))| u64_at(x, o).and_then(|v| load_factor(v, *mn)).is_some())
    });
    let maxs = common_offsets(len, 8, n, |i, o| {
        b(i).is_some_and(|(x, _, (_, _, mx))| u64_at(x, o).and_then(|v| load_factor(v, *mx)).is_some())
    });
    if items.is_empty() {
        return Err("block item: 0 candidates".to_string());
    }
    let mut pairs = Vec::new();
    for &lo in &mins {
        for &hi in &maxs {
            if lo == hi {
                continue;
            }
            let same = (0..n).all(|i| {
                b(i).is_some_and(|(x, _, (_, mn, mx))| {
                    let a = u64_at(x, lo).and_then(|v| load_factor(v, *mn));
                    let c = u64_at(x, hi).and_then(|v| load_factor(v, *mx));
                    a.is_some() && a == c
                })
            });
            if same {
                pairs.push((lo, hi));
            }
        }
    }
    if pairs.is_empty() {
        return Err(format!("block min/max: 0 candidate pairs ({} item candidates)", items.len()));
    }
    Ok((items, pairs))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block whose fields all check out, in the shortest 26949954 shape:
    /// all three conditions absent.
    fn block(item: u32, min: u64, max: u64) -> Vec<u8> {
        block_with(item, min, max, &[0, 0, 0])
    }

    /// A block with `conds` as its three serialised conditions.
    ///
    /// Until 2026-09-12 the block builder wrote the item id at `+5` and `+64`,
    /// the two zero pads, exactly as the constants then said, so every test
    /// below agreed with the code about a layout neither of them shared with
    /// the game. That is why `reads_the_item_id_at_the_offset_the_table_uses`
    /// uses real bytes rather than this.
    fn block_with(item: u32, min: u64, max: u64, conds: &[u8]) -> Vec<u8> {
        let mut b = vec![1u8];
        b.extend_from_slice(&item.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.push(0); // kind: an item
        b.extend_from_slice(conds);
        b.extend_from_slice(&0x5FEA_8821u32.to_le_bytes()); // tag
        b.extend_from_slice(&[0; 16]); // percent, subPercent
        b.extend_from_slice(&min.to_le_bytes());
        b.extend_from_slice(&max.to_le_bytes());
        b.extend_from_slice(&[0xFF, 0xFF]);
        b.extend_from_slice(&item.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }

    /// Where the tail starts in a block built by [`block_with`].
    fn tail_of(conds: usize) -> usize {
        BLOCK_HEAD + conds + 4 + 16
    }

    fn header(key: u32, name: &str) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&key.to_le_bytes());
        r.extend_from_slice(&(name.len() as u32).to_le_bytes());
        r.extend_from_slice(name.as_bytes());
        r.push(0);
        r
    }

    /// Header, a 2-block list (the second with a present condition, so the
    /// two differ in length), some filler, a 1-block list.
    fn record() -> (Vec<u8>, usize, usize) {
        let mut r = header(17030001, "mine_bluestone");
        r.extend_from_slice(&[0xAB; 16]); // fields we do not parse
        let l1 = r.len();
        r.extend_from_slice(&2u32.to_le_bytes());
        r.extend_from_slice(&block(101, 1, 3));
        r.extend_from_slice(&block_with(102, 2, 8, &COND_17));
        r.extend_from_slice(&[0x00; 24]);
        let l2 = r.len();
        r.extend_from_slice(&1u32.to_le_bytes());
        r.extend_from_slice(&block(103, 5, 5));
        r.extend_from_slice(&[0x7F; 8]);
        (r, l1, l2)
    }

    /// `Dulse_01`'s three conditions on 26949954: one present (17 bytes after
    /// its `1`), two absent.
    const COND_17: [u8; 20] =
        [0x01, 0x01, 0x03, 0xBD, 0x00, 0xE5, 0x84, 0xD7, 0xF1, 0x03, 0, 0, 0, 0, 0, 0, 0, 0x01, 0x00, 0x00];

    /// A `KeyOnly` header as 26949954 writes it: key, the record's index, a
    /// zero, the prefab path, the flag.
    fn ko_header(key: u32, index: u32, path: &str, flag: u8) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&key.to_le_bytes());
        r.extend_from_slice(&index.to_le_bytes());
        r.push(0);
        r.extend_from_slice(&(path.len() as u32).to_le_bytes());
        r.extend_from_slice(path.as_bytes());
        r.push(flag);
        r
    }

    #[test]
    fn parses_the_26949954_headers() {
        // Record 0 of the 26949954 table body, byte for byte, plus the first
        // field after the header.
        let mut r0 = vec![0xBF, 0x52, 0x5D, 0x05, 0, 0, 0, 0, 0, 0x2C, 0, 0, 0];
        r0.extend_from_slice(b"/object/cd_gimmick/gimmick_pivotactor.prefab");
        r0.extend_from_slice(&[0x00, 0x01, 0x00, 0x00, 0x00]);
        let h = parse_header(&r0).unwrap();
        assert_eq!((h.key, h.name.as_str(), h.shape), (90002111, "", HeaderShape::KeyOnly));
        assert_eq!(h.path.as_deref(), Some("/object/cd_gimmick/gimmick_pivotactor.prefab"));
        assert_eq!(h.body, r0.len() - 4, "the body starts past the flag byte");
        assert_eq!(detect_header_shape(&r0), Some(HeaderShape::KeyOnly));
        assert_eq!(parse_header_as(&r0, HeaderShape::KeyFirst), None);
        assert_eq!(parse_header_as(&r0, HeaderShape::NameFirst), None);
        // The well, at its 26949954 index, and the one path not under /object.
        let well = ko_header(1001081, 5923, "/object/cd_gimmick/00_common/well/gimmick_well_0001_parts01.prefab", 1);
        assert_eq!(parse_header(&well).map(|h| (h.key, h.body, h.shape)), Some((1001081, well.len(), HeaderShape::KeyOnly)));
        let flowers = ko_header(1012413, 17, "/character/prefab/6_object/tools/cd_gimmick_item_flowers_01.prefab", 0);
        assert_eq!(parse_header(&flowers).map(|h| h.key), Some(1012413));
    }

    #[test]
    fn key_only_edge_cases() {
        let good = ko_header(1001081, 3, "/object/x.prefab", 0);
        assert!(parse_header_as(&good, HeaderShape::KeyOnly).is_some());
        for n in 0..good.len() {
            assert_eq!(parse_header_as(&good[..n], HeaderShape::KeyOnly), None, "cut at {n}");
        }
        // The byte after the index must be zero, the flag 0 or 1, the path
        // rooted, printable and 1..=255 long.
        let mut bad = good.clone();
        bad[8] = 1;
        assert_eq!(parse_header_as(&bad, HeaderShape::KeyOnly), None);
        let mut bad = good.clone();
        *bad.last_mut().unwrap() = 2;
        assert_eq!(parse_header_as(&bad, HeaderShape::KeyOnly), None);
        assert_eq!(parse_header_as(&ko_header(1, 0, "object/x", 0), HeaderShape::KeyOnly), None);
        assert_eq!(parse_header_as(&ko_header(1, 0, "/obj\x01", 0), HeaderShape::KeyOnly), None);
        assert_eq!(parse_header_as(&ko_header(1, 0, "", 0), HeaderShape::KeyOnly), None);
        assert!(parse_header_as(&ko_header(1, 0, &format!("/{}", "a".repeat(254)), 0), HeaderShape::KeyOnly).is_some());
        assert_eq!(parse_header_as(&ko_header(1, 0, &format!("/{}", "a".repeat(255)), 0), HeaderShape::KeyOnly), None);
    }

    /// No real header of one shape validates as another: a `KeyOnly` record
    /// has a zero and a path length where `KeyFirst` wants a printable name,
    /// and `NameFirst` would need its name to run through the index.
    #[test]
    fn key_only_never_ties_with_the_other_shapes() {
        for h in [
            ko_header(1001081, 5923, "/object/cd_gimmick/00_common/well/gimmick_well_0001_parts01.prefab", 1),
            ko_header(5, 0, "/o", 0),
            ko_header(90002111, 0, "/object/cd_gimmick/gimmick_pivotactor.prefab", 1),
        ] {
            assert_eq!(detect_header_shape(&h), Some(HeaderShape::KeyOnly));
            assert_eq!(parse_header_as(&h, HeaderShape::KeyFirst), None);
            assert_eq!(parse_header_as(&h, HeaderShape::NameFirst), None);
        }
        let (kf, _, _) = record();
        assert_eq!(parse_header_as(&kf, HeaderShape::KeyOnly), None);
        let nf = nf_header("gimmick_well_0001_parts01", 1001081, "/object/w.prefab", 1);
        assert_eq!(parse_header_as(&nf, HeaderShape::KeyOnly), None);
    }

    #[test]
    fn parses_a_header() {
        let (r, _, _) = record();
        let h = parse_header(&r).unwrap();
        assert_eq!(h.key, 17030001);
        assert_eq!(h.name, "mine_bluestone");
        assert_eq!(h.body, 8 + 14 + 1);
        assert_eq!(r[h.body - 1], 0);
    }

    /// A `NameFirst` header as 26361232 writes it.
    fn nf_header(name: &str, key: u32, path: &str, flag: u8) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&(name.len() as u32).to_le_bytes());
        r.extend_from_slice(name.as_bytes());
        r.extend_from_slice(&key.to_le_bytes());
        r.push(0);
        r.extend_from_slice(&(path.len() as u32).to_le_bytes());
        r.extend_from_slice(path.as_bytes());
        r.push(flag);
        r
    }

    #[test]
    fn parses_the_26361232_headers() {
        // Record 0 of the 26361232 table body, byte for byte, plus the first
        // field after the header.
        let mut r0 = vec![0x1b, 0, 0, 0];
        r0.extend_from_slice(b"operator_gimmickcomplete_00");
        r0.extend_from_slice(&[0x2b, 0x4e, 0x0f, 0x00, 0x00, 0x3d, 0, 0, 0]);
        r0.extend_from_slice(b"/object/cd_gimmick/gimmick_operator_gimmickcomplete_00.prefab");
        r0.extend_from_slice(&[0x00, 0x02, 0x00, 0x00, 0x00]);
        let h = parse_header(&r0).unwrap();
        assert_eq!((h.key, h.name.as_str(), h.shape), (1003051, "operator_gimmickcomplete_00", HeaderShape::NameFirst));
        assert_eq!(h.path.as_deref(), Some("/object/cd_gimmick/gimmick_operator_gimmickcomplete_00.prefab"));
        assert_eq!(h.body, r0.len() - 4, "the body starts past the flag byte");
        assert_eq!(detect_header_shape(&r0), Some(HeaderShape::NameFirst));
        assert_eq!(parse_header_as(&r0, HeaderShape::KeyFirst), None);

        // The well (key unchanged since 25116796), flag 1, and the one record
        // whose path does not start `/object`.
        let well = nf_header(
            "gimmick_well_0001_parts01",
            1001081,
            "/object/cd_gimmick/00_common/well/gimmick_well_0001_parts01.prefab",
            1,
        );
        assert_eq!(parse_header(&well).map(|h| (h.key, h.body)), Some((1001081, well.len())));
        let flowers = nf_header(
            "gimmick_item_flowers_01",
            1012413,
            "/character/prefab/6_object/tools/cd_gimmick_item_flowers_01.prefab",
            0,
        );
        assert_eq!(parse_header(&flowers).map(|h| h.key), Some(1012413));
    }

    #[test]
    fn name_first_edge_cases() {
        let good = nf_header("abcd", 1001081, "/object/x.prefab", 0);
        assert!(parse_header_as(&good, HeaderShape::NameFirst).is_some());
        // Truncated anywhere: nothing.
        for n in 0..good.len() {
            assert_eq!(parse_header_as(&good[..n], HeaderShape::NameFirst), None, "cut at {n}");
        }
        // The byte after the key must be zero, the flag 0 or 1, the path
        // rooted and printable.
        let k = 4 + 4;
        let mut bad = good.clone();
        bad[k + 4] = 1;
        assert_eq!(parse_header_as(&bad, HeaderShape::NameFirst), None);
        let mut bad = good.clone();
        *bad.last_mut().unwrap() = 2;
        assert_eq!(parse_header_as(&bad, HeaderShape::NameFirst), None);
        assert_eq!(parse_header_as(&nf_header("abcd", 1, "object/x", 0), HeaderShape::NameFirst), None);
        assert_eq!(parse_header_as(&nf_header("abcd", 1, "/obj\x01", 0), HeaderShape::NameFirst), None);
        assert_eq!(parse_header_as(&nf_header("", 1, "/x", 0), HeaderShape::NameFirst), None);
        assert_eq!(parse_header_as(&nf_header("abcd", 1, "", 0), HeaderShape::NameFirst), None);
    }

    #[test]
    fn the_two_shapes_never_both_validate_on_real_headers() {
        let (kf, _, _) = record();
        assert_eq!(detect_header_shape(&kf), Some(HeaderShape::KeyFirst));
        assert_eq!(parse_header(&kf).unwrap().shape, HeaderShape::KeyFirst);
        // A KeyFirst key below 256 reads as a NameFirst name length, and the
        // full NameFirst validation is what rejects it: its "name" would be
        // the KeyFirst length field, which is not printable.
        let small = header(5, "abcde");
        assert_eq!(detect_header_shape(&small), Some(HeaderShape::KeyFirst));
        assert!(parse_header_as(&small, HeaderShape::NameFirst).is_none());
        // Neither shape: nothing.
        assert_eq!(detect_header_shape(&[0xFF; 32]), None);
        assert_eq!(parse_header(&[0xFF; 32]), None);
    }

    #[test]
    fn header_edge_cases() {
        assert!(parse_header(&[]).is_none());
        assert!(parse_header(&[0u8; 7]).is_none(), "too short for the two u32s");
        // zero-length name
        let mut z = header(1, "");
        z.push(0);
        assert!(parse_header(&z).is_none());
        // name longer than 255
        let long = header(1, &"a".repeat(256));
        assert!(parse_header(&long).is_none());
        assert!(parse_header(&header(1, &"a".repeat(255))).is_some());
        // non-printable byte in the name
        let mut np = header(1, "abcd");
        np[9] = 0x01;
        assert!(parse_header(&np).is_none());
        let mut np = header(1, "abcd");
        np[9] = 0x80;
        assert!(parse_header(&np).is_none());
        // NUL terminator missing (truncated right at the end of the name)
        let full = header(1, "abcd");
        assert!(parse_header(&full[..full.len() - 1]).is_none());
        // NUL not a NUL
        let mut bad = header(1, "abcd");
        let n = bad.len() - 1;
        bad[n] = b'x';
        assert!(parse_header(&bad).is_none());
    }

    #[test]
    fn finds_both_lists() {
        let (r, l1, l2) = record();
        assert_eq!(output_lists(&r), vec![(l1, 2), (l2, 1)]);
    }

    #[test]
    fn reads_every_block_of_every_list() {
        let (r, l1, l2) = record();
        let b2 = l1 + 4 + BLOCK_MIN;
        assert_eq!(
            output_blocks(&r),
            vec![
                OutputBlock { offset: l1 + 4, min_at: l1 + 4 + tail_of(3), item: 101, min: 1, max: 3 },
                OutputBlock { offset: b2, min_at: b2 + tail_of(COND_17.len()), item: 102, min: 2, max: 8 },
                OutputBlock { offset: l2 + 4, min_at: l2 + 4 + tail_of(3), item: 103, min: 5, max: 5 },
            ]
        );
        assert!(output_blocks(&[]).is_empty());
        assert!(output_blocks(&[0xAB; 200]).is_empty());
    }

    /// Where the item id and the scalars actually live, on real bytes.
    ///
    /// Every other test here builds its blocks with `block_with`, so they
    /// agree with the constants by construction; before 2026-09-12 that kind
    /// of agreement hid a layout four bytes off from the game's. This one is
    /// `Dulse_01`'s first output block out of the 26949954 archive table, byte
    /// for byte (76 bytes, one condition present), and never names the
    /// constants. `peony_01`'s first block is asserted against the archive
    /// table itself in `crates/desert-core/tests/gimmick_real.rs`.
    #[test]
    fn reads_the_item_id_at_the_offset_the_table_uses() {
        let dulse = "01 c2 44 0f 00 00 00 00 00 00 01 01 03 bd 00 e5 84 d7 f1 03 00 00 00 00 00 00 00 01 00 00 \
            21 88 ea 5f 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 04 00 00 00 00 00 00 00 \
            07 00 00 00 00 00 00 00 ff ff c2 44 0f 00 00 00 00 00";
        let mut raw = 1u32.to_le_bytes().to_vec();
        raw.extend_from_slice(&hex_bytes(dulse));
        assert_eq!(raw.len(), 4 + 76);
        assert_eq!(
            output_blocks(&raw),
            vec![OutputBlock { offset: 4, min_at: 4 + 50, item: 1_000_642, min: 4, max: 7 }],
            "Dulse_01's first block, byte for byte"
        );
        assert_eq!(multiply(&raw, 2).iter().map(|e| (e.offset, e.old, e.new)).collect::<Vec<_>>(), [(54, 4, 8), (62, 7, 14)]);

        // The same bytes with the item id written where the constants said
        // until 2026-09-12 are not a block at all: the copies no longer agree.
        let mut wrong = raw.clone();
        wrong[5..9].copy_from_slice(&0u32.to_le_bytes());
        wrong[9..13].copy_from_slice(&1_000_642u32.to_le_bytes());
        assert!(output_blocks(&wrong).is_empty());
    }

    /// The tail is searched for, so a block's length is whatever its
    /// conditions make it, and the next block starts where it ended.
    #[test]
    fn blocks_of_every_length_chain() {
        for conds in [vec![0, 0, 0], COND_17.to_vec(), vec![1, 0xFF, 0xFF, 1, 2, 3, 4, 0, 0], vec![0x01; 200]] {
            let b = block_with(9, 1, 2, &conds);
            let mut r = 3u32.to_le_bytes().to_vec();
            for _ in 0..3 {
                r.extend_from_slice(&b);
            }
            let got = output_blocks(&r);
            assert_eq!(got.len(), 3, "{} condition bytes", conds.len());
            for (n, ob) in got.iter().enumerate() {
                assert_eq!(ob.offset, 4 + n * b.len());
                assert_eq!(ob.min_at, ob.offset + tail_of(conds.len()));
            }
        }
        // A middle longer than the search reaches is no block.
        let far = block_with(9, 1, 2, &vec![0x01; BLOCK_MAX]);
        let mut r = 1u32.to_le_bytes().to_vec();
        r.extend_from_slice(&far);
        assert!(output_blocks(&r).is_empty());
    }

    /// The blocks and the edits are two views of the same thing, which is what
    /// lets the live path re-derive an edit from a remembered block.
    #[test]
    fn blocks_line_up_with_the_edits() {
        let (r, _, _) = record();
        let blocks = output_blocks(&r);
        let edits = multiply(&r, 7);
        assert_eq!(edits.len(), blocks.len() * 2);
        for (n, b) in blocks.iter().enumerate() {
            let (Some(lo), Some(hi)) = (edits.get(n * 2), edits.get(n * 2 + 1)) else {
                panic!("edit pair {n} missing")
            };
            assert_eq!((lo.offset, lo.old), (b.min_at, b.min));
            assert_eq!((hi.offset, hi.old), (b.min_at + 8, b.max));
            assert_eq!((lo.new, hi.new), (b.min * 7, b.max * 7));
            // Both copies of the item id agree, so either identifies the block.
            assert_eq!(u32_at(&r, b.offset + ITEM_AT), Some(b.item));
            assert_eq!(u32_at(&r, b.min_at - TAIL_MIN_AT + TAIL_ITEM_AT), Some(b.item));
        }
    }

    #[test]
    fn multiply_and_apply_round_trip() {
        let (mut r, l1, l2) = record();
        let edits = multiply(&r, 3);
        assert_eq!(edits.len(), 6, "3 blocks x (min, max)");
        assert_eq!(edits[0], Edit { offset: l1 + 4 + tail_of(3), old: 1, new: 3 });
        assert_eq!(edits[5], Edit { offset: l2 + 4 + tail_of(3) + 8, old: 5, new: 15 });
        assert_eq!(apply(&mut r, &edits), 6);
        // The lists still parse and now read back multiplied.
        assert_eq!(output_lists(&r), vec![(l1, 2), (l2, 1)]);
        let after: Vec<(u64, u64)> = output_blocks(&r).iter().map(|b| (b.min, b.max)).collect();
        assert_eq!(after, vec![(3, 9), (6, 24), (15, 15)]);
    }

    #[test]
    fn multiply_is_a_no_op_for_0_and_1() {
        let (r, _, _) = record();
        assert!(multiply(&r, 0).is_empty());
        assert!(multiply(&r, 1).is_empty());
    }

    #[test]
    fn multiply_saturates() {
        let mut r = 1u32.to_le_bytes().to_vec();
        r.extend_from_slice(&block(7, MAX_QTY, MAX_QTY));
        let edits = multiply(&r, u32::MAX);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].new, MAX_QTY.saturating_mul(u32::MAX as u64));
    }

    #[test]
    fn apply_skips_out_of_range_edits() {
        let mut r = vec![0u8; 16];
        let edits = [
            Edit { offset: 0, old: 0, new: 7 },
            Edit { offset: 12, old: 0, new: 9 }, // only 4 bytes left
            Edit { offset: usize::MAX, old: 0, new: 9 },
        ];
        assert_eq!(apply(&mut r, &edits), 1);
        assert_eq!(u64_at(&r, 0), Some(7));
        assert_eq!(r[12..], [0, 0, 0, 0]);
    }

    /// Each way a block can fail the signature must make the list vanish.
    #[test]
    fn signature_rejects() {
        let good = |blocks: &[Vec<u8>], count: u32| {
            let mut r = count.to_le_bytes().to_vec();
            for b in blocks {
                r.extend_from_slice(b);
            }
            r
        };
        assert_eq!(output_lists(&good(&[block(9, 1, 8)], 1)), vec![(0, 1)]);
        let t = tail_of(3);

        let mut b = block(9, 1, 8);
        b[0] = 0; // flag != 1
        assert!(output_lists(&good(&[b], 1)).is_empty());

        let mut b = block(9, 1, 8);
        b[t + TAIL_ITEM_AT] = 0x0A; // the two copies of the item id disagree
        assert!(output_lists(&good(&[b], 1)).is_empty());

        let mut b = block(9, 1, 8);
        b[ITEM_AT] = 0x0A; // ... either way round
        assert!(output_lists(&good(&[b], 1)).is_empty());

        // The two pads have to agree too. Only this clause excludes the
        // otherwise-identical lists whose tail pad is nonzero, so a block that
        // fails it must not be accepted.
        let mut b = block(9, 1, 8);
        b[t + TAIL_PAD_AT] = 0x0A;
        assert!(output_lists(&good(&[b], 1)).is_empty(), "tail pad set, head pad zero");
        let mut b = block(9, 1, 8);
        b[PAD_AT] = 0x0A;
        assert!(output_lists(&good(&[b], 1)).is_empty(), "head pad set, tail pad zero");
        // Agreeing non-zero pads are not what this clause is about and are
        // accepted, which is the honest statement of what it checks.
        let mut b = block(9, 1, 8);
        b[PAD_AT] = 0x0A;
        b[t + TAIL_PAD_AT] = 0x0A;
        assert_eq!(output_lists(&good(&[b], 1)), vec![(0, 1)]);

        let mut b = block(9, 1, 8);
        b[t + TAIL_ENCHANT_AT] = 0xFE; // missing FF FF
        assert!(output_lists(&good(&[b], 1)).is_empty());
        let mut b = block(9, 1, 8);
        b[t + TAIL_ENCHANT_AT + 1] = 0x00;
        assert!(output_lists(&good(&[b], 1)).is_empty());

        assert!(output_lists(&good(&[block(9, 9, 8)], 1)).is_empty(), "min > max");
        assert!(output_lists(&good(&[block(9, 0, 8)], 1)).is_empty(), "min == 0");
        assert!(
            output_lists(&good(&[block(9, 1, MAX_QTY + 1)], 1)).is_empty(),
            "max over the cap"
        );

        assert!(output_lists(&good(&[block(9, 1, 8)], 0)).is_empty(), "count == 0");
        // A constant item id with no 0x01 byte in it, so that no `u32` inside a
        // block can pass for a count: a 65-block list must find nothing at all,
        // not merely fail to match at offset 0.
        let many: Vec<Vec<u8>> = (0..65).map(|_| block(0xBBBB, 8, 8)).collect();
        assert!(output_lists(&good(&many, 65)).is_empty(), "count > 64");
        assert_eq!(output_lists(&good(&many[..64], 64)), vec![(0, 64)], "count == 64 is fine");

        // A truncated list is not a list.
        let full = good(&[block(9, 1, 8), block(9, 1, 8)], 2);
        assert!(output_lists(&full[..full.len() - 1]).is_empty());
    }

    /// A lagged Fibonacci-ish LCG: no dev-dependency, deterministic.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0 >> 11
        }
        fn fill(&mut self, buf: &mut [u8]) {
            for b in buf.iter_mut() {
                *b = self.next() as u8;
            }
        }
    }

    #[test]
    fn no_panic_on_garbage() {
        let mut rng = Rng(0x5EED_1234);
        let (rec, _, _) = record();
        for round in 0..64u32 {
            let mut buf = vec![0u8; (rng.next() % 600) as usize];
            rng.fill(&mut buf);
            // Bias a few rounds toward near-valid bytes so the scanner actually
            // walks into blocks instead of bailing on the count every time.
            if round % 4 == 0 {
                for chunk in buf.chunks_mut(9) {
                    if let Some(c) = chunk.first_mut() {
                        *c = 1;
                    }
                }
            }
            let _ = parse_header(&buf);
            let _ = output_lists(&buf);
            let _ = output_blocks(&buf);
            let e = multiply(&buf, round.wrapping_add(2));
            let mut copy = buf.clone();
            let _ = apply(&mut copy, &e);
            let _ = apply(&mut copy, &[Edit { offset: usize::MAX - 3, old: 0, new: 1 }]);
        }
        // Every truncation of a real record, both directions.
        for n in 0..rec.len() {
            let _ = parse_header(&rec[..n]);
            let _ = output_lists(&rec[..n]);
            let _ = output_blocks(&rec[..n]);
            let _ = multiply(&rec[..n], 2);
            let _ = parse_header(&rec[n..]);
            let _ = output_lists(&rec[n..]);
            let _ = output_blocks(&rec[n..]);
            let _ = multiply(&rec[n..], 2);
        }
        // And every single-byte corruption of one, at the head.
        for n in 0..64.min(rec.len()) {
            let mut r = rec.clone();
            r[n] ^= 0xFF;
            let _ = parse_header(&r);
            let _ = multiply(&r, 2);
        }
    }

    const SYN_BASE: usize = 0x1_4000_0000;

    fn hex_bytes(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }

    fn put(img: &mut [u8], at: usize, b: &[u8]) {
        img[at..at + b.len()].copy_from_slice(b);
    }

    fn rel32(from_end: usize, to: usize) -> [u8; 4] {
        ((to as i64 - from_end as i64) as i32).to_le_bytes()
    }

    /// The `gimmickinfo` getter on build 26949954 (`+0x3EAD20`) up to and
    /// including its `call` to the accessor, with that call's rel32 zeroed.
    /// Three other calls come before it (to `+0x2930CF0`, `+0x3E88B0` and the
    /// lock's vtable), which the scan must step over.
    const GETTER_26949954: &str = "48 89 5c 24 08 48 89 6c 24 18 48 89 74 24 20 57 48 83 ec 30 8b ea 48 8b f1 3b 51 20 \
        0f 83 0e 01 00 00 48 8b 49 08 e8 a5 5f 54 02 84 c0 0f 84 fd 00 00 00 48 8d 3c 6d 00 00 00 00 48 03 fd \
        48 c1 e7 04 48 03 7e 18 48 8b 46 08 80 78 18 00 0f 84 d6 00 00 00 80 78 20 00 0f 85 cc 00 00 00 80 78 \
        21 00 0f 85 c2 00 00 00 e8 23 db ff ff 48 8b d8 48 89 44 24 20 c6 44 24 28 01 b8 01 00 00 00 f0 0f c1 \
        43 08 ff c0 8b 4b 0c c1 e9 1f 84 c9 75 0f 83 f8 01 0f 94 c2 48 8b 03 48 8b cb ff 50 30 f7 43 0c 00 00 \
        00 40 74 04 f0 ff 43 0c 48 8b 03 33 d2 48 8b cb ff 50 18 90 48 83 7f 20 00 75 1a 44 0f b7 c5 48 8d 54 \
        24 48 48 8b ce e8 00 00 00 00";
    /// Where its `call` to the accessor sits.
    const G_CALL_AT: usize = 0xCB;

    /// `AIEventTableInfo`'s getter on 26949954 (`+0x1A0CE20`), the one
    /// 56-byte-entry table: `imul rdi,rbp,0x38` and the object at `+0x28`.
    const GETTER56_26949954: &str = "48 89 5c 24 08 48 89 6c 24 18 48 89 74 24 20 57 48 83 ec 30 8b ea 48 8b f1 3b 51 20 \
        0f 83 03 01 00 00 48 8b 49 08 e8 a5 3e f2 00 84 c0 0f 84 f2 00 00 00 48 6b fd 38 48 03 7e 18 48 8b 46 08 \
        80 78 18 00 0f 84 d6 00 00 00 80 78 20 00 0f 85 cc 00 00 00 80 78 21 00 0f 85 c2 00 00 00 e8 2e ba 9d fe \
        48 8b d8 48 89 44 24 20 c6 44 24 28 01 b8 01 00 00 00 f0 0f c1 43 08 ff c0 8b 4b 0c c1 e9 1f 84 c9 75 0f \
        83 f8 01 0f 94 c2 48 8b 03 48 8b cb ff 50 30 f7 43 0c 00 00 00 40 74 04 f0 ff 43 0c 48 8b 03 33 d2 48 8b \
        cb ff 50 18 90 48 83 7f 28 00 75 1a 44 0f b7 c5 48 8d 54 24 48 48 8b ce e8 00 00 00 00";
    const G56_CALL_AT: usize = 0xC0;

    fn put_getter_text(img: &mut [u8], at: usize, text: &str, call_at: usize, func: usize) {
        let mut g = hex_bytes(text);
        assert_eq!(g.len(), call_at + 5);
        g[call_at + 1..call_at + 5].copy_from_slice(&rel32(at + call_at + 5, func));
        put(img, at, &g);
    }

    /// A getter at `at` calling the accessor function `func`.
    fn put_getter(img: &mut [u8], at: usize, func: usize) {
        put_getter_text(img, at, GETTER_26949954, G_CALL_AT, func);
    }

    /// `n` callers at `at`, each `mov rcx,[rip+slot]; call getter`.
    fn put_callers(img: &mut [u8], at: usize, n: usize, slot: usize, getter: usize) {
        for i in 0..n {
            let c = at + i * 12;
            let mut b = vec![0x48, 0x8B, 0x0D];
            b.extend_from_slice(&rel32(c + 7, slot));
            b.push(0xE8);
            b.extend_from_slice(&rel32(c + 12, getter));
            put(img, c, &b);
        }
    }

    /// The `gimmickinfo` accessor function's opening on 26949954, the 0x69
    /// bytes before its head.
    const ACC_PROLOGUE_26949954: &str = "48 89 5c 24 10 55 56 57 41 54 41 55 41 56 41 57 48 8b ec 48 83 ec 70 45 0f \
        b7 f8 48 8b f2 4c 8b f1 4f 8d 14 7f 49 c1 e2 04 4c 03 51 18 33 ff 41 39 3a 75 07 89 3a e9 55 01 00 00 48 \
        89 7d 40 41 0f b6 52 18 48 8b 41 08 48 8b 48 28 4c 8b 0c d1 48 8d 45 40 48 89 44 24 30 41 8b 42 10 89 44 \
        24 28 41 8b 42 14 89 44 24 20";
    const HEAD_AT: usize = 0x69;

    /// The same function from the end of its file-load call to its loader
    /// call's `lea r9,[rbp-0x30]` (`+0x3ED070` to `+0x3ED0F3`), byte for byte:
    /// the stream fill [`parse_stream_fill`] reads, at its tail.
    const FILL_26949954: &str = "8b 45 50 85 c0 74 46 89 06 48 8b 5d 40 48 85 db 0f 84 fa 00 00 00 48 8b cb e8 22 25 \
        23 01 e8 bd 21 23 01 41 be 0e 02 00 00 65 48 8b 04 25 58 00 00 00 48 8b 08 41 80 3c 0e 00 48 8b cb 0f 84 \
        c4 00 00 00 e8 98 4d 90 04 e9 bf 00 00 00 4c 8d 2d 4c 38 8e 05 4c 89 6d d0 c6 45 d8 00 48 89 7d e0 48 89 \
        7d e8 4c 8d 25 ad 37 8e 05 4c 89 65 d0 48 8b 5d 40 48 8b 03 48 89 45 f0 8b 43 0c 89 45 f8 89 7d fc";
    /// The 26636972 fill (`+0x3E0D08` to `+0x3E0D7E` on that build), whose
    /// cursor is loaded from the entry: kept so the parser still reads it.
    const FILL_26636972: &str = "8b 45 40 85 c0 74 26 89 07 48 8b 5d 58 48 85 db 0f 84 ea 00 00 00 \
        48 8b cb e8 7a 4d 1b 01 e8 15 4a 1b 01 be fe 01 00 00 e9 ae 00 00 00 4b 8d 0c 76 48 8b 46 20 \
        48 8d 14 c8 4c 8d 25 80 b1 75 05 4c 89 65 d0 c6 45 d8 00 4c 89 6d e0 4c 89 6d e8 4c 8d 3d b9 \
        b0 75 05 4c 89 7d d0 48 8b 5d 58 48 8b 03 48 89 45 f0 8b 43 0c 89 45 f8 44 89 6d fc 8b 42 04 \
        89 45 fc";
    /// Offsets inside a synthetic accessor function: the file-load `E8`, and
    /// the loader call, 0x88 past it as on 26949954.
    const CALL_OFF: usize = HEAD_AT + A_HEAD_LEN + 4;
    const B_OFF: usize = CALL_OFF + 5 + 0x83;
    /// The loader call's length up to its rel32.
    const LCALL: [u8; 15] = [0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x0F, 0xB7, 0xC7, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8];

    /// A lazy accessor head of either encoding naming `rip` (the name for
    /// `lea`, the pointer cell for `mov`), at `h`.
    fn head_bytes(h: usize, indirect: bool, rip: usize) -> Vec<u8> {
        let mut f = vec![0x4D, 0x8B, 0x09, 0x4C, if indirect { 0x8B } else { 0x8D }, 0x05];
        f.extend_from_slice(&rel32(h + A_RIP_AT, rip));
        f.extend_from_slice(&[0x49, 0x8B, 0x56, 0x10]);
        f
    }

    /// A whole accessor function at `func` as 26949954 assembles it: the
    /// prologue, the head, the `lea rcx,[rbp+0x50]` tail and file-load call,
    /// the real fill and a `movzx` loader call to `loader`.
    fn put_accessor_fn(img: &mut [u8], func: usize, indirect: bool, rip: usize, loader: usize) {
        let mut f = hex_bytes(ACC_PROLOGUE_26949954);
        assert_eq!(f.len(), HEAD_AT);
        f.extend_from_slice(&head_bytes(func + HEAD_AT, indirect, rip));
        f.extend_from_slice(&[0x48, 0x8D, 0x4D, 0x50, 0xE8]);
        f.extend_from_slice(&0x0102_0304u32.to_le_bytes());
        f.extend_from_slice(&hex_bytes(FILL_26949954));
        assert_eq!(f.len(), B_OFF);
        f.extend_from_slice(&LCALL);
        f.extend_from_slice(&rel32(func + f.len() + 4, loader));
        put(img, func, &f);
    }

    /// A loader in the common form (`LOADER_PREFIX`, then `mov
    /// [rsp+0x20],r9`), which the resolver accepts and the gatherer's hook
    /// would not.
    fn put_plain_loader(img: &mut [u8], at: usize) {
        put(img, at, &LOADER_PREFIX);
        put(img, at + LOADER_PREFIX.len(), &[0x4C, 0x89, 0x4C, 0x24, 0x20]);
    }

    /// `(table, slot, loader)` for the four tables of [`synthetic_image`], in
    /// the order of [`FUNCS`]: two `lea`, two `mov`.
    const FOUR: [(&[u8], usize, usize); 4] = [
        (GIMMICK_TABLE, 0x7800, 0x5000),
        (DROPSET_TABLE, 0x7808, 0x5040),
        (ITEM_TABLE, 0x7810, 0x5080),
        (FACTION_NODE_TABLE, 0x7818, 0x50C0),
    ];
    /// Where the four accessor functions are, and a fifth, a `mov` decoy
    /// naming a table nobody asks about.
    const FUNCS: [usize; 4] = [0x1000, 0x1200, 0x1400, 0x1600];
    const DECOY_FUNC: usize = 0x1800;
    const DECOY_SLOT: usize = 0x7820;
    /// Where each function's getter is; the decoy's is the last.
    const GETTERS: [usize; 5] = [0x400, 0x500, 0x600, 0x700, 0x800];
    /// Where each getter's callers are, and how many each has.
    const CALLERS: [usize; 5] = [0x3000, 0x3100, 0x3200, 0x3300, 0x3400];
    const VOTES: usize = 3;

    /// Four accessor functions, one getter each with [`VOTES`] callers:
    /// `gimmickinfo` and `dropsetinfo` named with `lea`, `iteminfo` and
    /// `FactionNode` through pointer cells holding the names' VAs, plus a
    /// `mov` decoy naming "decoytable". `gimmickinfo`'s loader opens with
    /// [`LOADER_PROLOGUE`], the others with only [`LOADER_PREFIX`].
    fn synthetic_image() -> Vec<u8> {
        let mut img = vec![0u8; 0x8000];
        put(&mut img, 0x6000, b"gimmickinfo\0");
        put(&mut img, 0x6100, b"dropsetinfo\0");
        put(&mut img, 0x6200, b"iteminfo\0");
        put(&mut img, 0x6300, b"FactionNode\0");
        put(&mut img, 0x6400, b"decoytable\0");
        for (cell, name) in [(0x6900, 0x6200), (0x6908, 0x6300), (0x6910, 0x6400)] {
            put(&mut img, cell, &((SYN_BASE + name) as u64).to_le_bytes());
        }
        // (function, indirect, rip target, slot, loader)
        let fns = [
            (FUNCS[0], false, 0x6000, FOUR[0].1, FOUR[0].2),
            (FUNCS[1], false, 0x6100, FOUR[1].1, FOUR[1].2),
            (FUNCS[2], true, 0x6900, FOUR[2].1, FOUR[2].2),
            (FUNCS[3], true, 0x6908, FOUR[3].1, FOUR[3].2),
            (DECOY_FUNC, true, 0x6910, DECOY_SLOT, 0x5100),
        ];
        for (((func, indirect, rip, slot, loader), g), c) in fns.into_iter().zip(GETTERS).zip(CALLERS) {
            put_accessor_fn(&mut img, func, indirect, rip, loader);
            put_getter(&mut img, g, func);
            put_callers(&mut img, c, VOTES, slot, g);
            put_plain_loader(&mut img, loader);
        }
        put(&mut img, FOUR[0].2, &LOADER_PROLOGUE);
        img
    }

    #[test]
    fn the_fixture_is_what_it_claims() {
        let img = synthetic_image();
        let sites = AccessorSites::scan(&img, Some(SYN_BASE)).unwrap();
        assert_eq!(sites.counts(), [2, 3]);
        assert_eq!(sites.getters().len(), 5);
        assert_eq!(sites.call_hits(), 5 * VOTES);
        assert!(sites.orphans().is_empty());
        assert!(sites.rejected().is_empty());
        let census = sites.census(&img).unwrap();
        assert_eq!(census.len(), 5);
        let g = census.iter().find(|r| r.site.func == FUNCS[0]).unwrap();
        assert_eq!(
            g.site,
            AccessorSite {
                at: FUNCS[0] + HEAD_AT,
                func: FUNCS[0],
                tail: AccessorTail::RbpDisp8(0x50),
                call_at: FUNCS[0] + CALL_OFF,
            }
        );
        assert_eq!(g.encoding, 0);
        assert_eq!(g.name_rva, Some(0x6000));
        assert_eq!(g.slot, Ok((GETTERS[0], FOUR[0].1)));
        assert_eq!((g.getters, g.votes), (1, VOTES));
        assert_eq!(g.entries, Some(EntryLayout::MANAGER));
        assert_eq!(sites.readable_slots(), vec![FOUR[0].1, FOUR[1].1, FOUR[2].1, FOUR[3].1, DECOY_SLOT]);
        let (b, call, target) = g.loader.clone().unwrap();
        assert_eq!(b, FUNCS[0] + B_OFF);
        assert_eq!(b - g.site.call_at, 0x88);
        assert_eq!(call, LoaderCall { index: IndexLoad::Movzx, r9_disp: -0x30, call_at: 14 });
        assert_eq!(target, FOUR[0].2);
        assert_eq!(g.stream, Some(StreamFill { layout: StreamLayout::NEW, cursor: CursorFill::Register }));
    }

    #[test]
    fn getter_entry_layouts_parse_in_both_strides() {
        let code = |t: &str, call: usize| hex_bytes(t)[GETTER_LEN..call].to_vec();
        assert_eq!(parse_getter_entries(&code(GETTER_26949954, G_CALL_AT)), Some(EntryLayout::MANAGER));
        assert_eq!(
            parse_getter_entries(&code(GETTER56_26949954, G56_CALL_AT)),
            Some(EntryLayout { entries: 0x18, stride: 0x38, object: 0x28 })
        );
        // The `lea r,[x+x*2]; shl r,4` form the accessors use.
        let lea3 = hex_bytes("4f 8d 14 7f 49 c1 e2 04 4c 03 51 18 49 83 7a 20 00");
        assert_eq!(parse_getter_entries(&lea3), Some(EntryLayout { entries: 0x18, stride: 48, object: 0x20 }));
        // No compare, no stride evidence, or a shl without the lea is no layout.
        assert_eq!(parse_getter_entries(&[]), None);
        assert_eq!(parse_getter_entries(&hex_bytes("48 03 7e 18 48 83 7f 20 00")), None);
        assert_eq!(parse_getter_entries(&hex_bytes("48 c1 e7 04 48 03 7e 18 48 83 7f 20 00")), None);
        // A compare on some other register is not the entry's.
        assert_eq!(parse_getter_entries(&hex_bytes("48 6b fd 38 48 03 7e 18 48 83 7b 20 00")), None);
        // The 26636972 shape (entries at +0x20, 24 bytes) parses as what it is.
        assert_eq!(
            parse_getter_entries(&hex_bytes("4b 8d 14 40 48 c1 e2 03 48 03 51 20 48 83 7a 08 00")),
            None,
            "a shl by 3 is not a 48-byte stride"
        );
    }

    /// A table whose getter indexes 56-byte entries is never handed out as a
    /// slot `crate::manager` would read at 48, and is not a readable slot.
    #[test]
    fn a_56_byte_entry_table_is_refused() {
        let mut img = synthetic_image();
        put_getter_text(&mut img, GETTERS[1], GETTER56_26949954, G56_CALL_AT, FUNCS[1]);
        let sites = AccessorSites::scan(&img, Some(SYN_BASE)).unwrap();
        let e = sites.manager_slot(&img, DROPSET_TABLE).unwrap_err();
        assert!(e.contains("56-byte entries at +0x18 with the object at +0x28"), "{e}");
        assert!(!sites.readable_slots().contains(&FOUR[1].1));
        assert!(sites.readable_slots().contains(&FOUR[0].1));
        let r = sites.census(&img).unwrap().into_iter().find(|r| r.site.func == FUNCS[1]).unwrap();
        assert_eq!(r.entries, Some(EntryLayout { entries: 0x18, stride: 56, object: 0x28 }));
        // The loader is still reachable: it is the manager read that is refused.
        assert_eq!(sites.record_loader(&img, SYN_BASE, DROPSET_TABLE), Ok(SYN_BASE + FOUR[1].2));
        // And two getters of one accessor disagreeing on the layout is no layout.
        let mut img = synthetic_image();
        put_getter_text(&mut img, 0x900, GETTER56_26949954, G56_CALL_AT, FUNCS[0]);
        put_callers(&mut img, 0x3500, VOTES, FOUR[0].1, 0x900);
        let e = resolve_manager_slot(&img, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("do not agree on an entry layout"), "{e}");
    }

    #[test]
    fn resolves_the_loader_through_the_named_accessor() {
        let img = synthetic_image();
        assert_eq!(resolve_record_loader(&img, SYN_BASE), Ok(SYN_BASE + FOUR[0].2));
        assert_eq!(img.get(FOUR[0].2..FOUR[0].2 + LOADER_STOLEN), Some(&LOADER_PROLOGUE[..]));
        assert_eq!(resolve_stream_layout(&img, SYN_BASE), Ok(StreamLayout::NEW));
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.stream_fill(&img, GIMMICK_TABLE).map(|f| f.cursor), Ok(CursorFill::Register));
    }

    #[test]
    fn every_table_resolves_through_either_encoding() {
        let img = synthetic_image();
        for (table, slot, loader) in FOUR {
            let name = String::from_utf8_lossy(table);
            assert_eq!(resolve_manager_slot_based(&img, SYN_BASE, table), Ok(slot), "slot for {name}");
            assert_eq!(
                resolve_record_loader_for(&img, SYN_BASE, table),
                Ok(SYN_BASE + loader),
                "loader for {name}"
            );
        }
        // The decoy is a working accessor of its own: it resolves when asked
        // for by name and is silently passed over otherwise.
        assert_eq!(resolve_manager_slot_based(&img, SYN_BASE, b"decoytable"), Ok(DECOY_SLOT));
    }

    #[test]
    fn resolve_reports_what_failed() {
        // No accessor names the table at all.
        let mut img = synthetic_image();
        put(&mut img, 0x6000, b"gimmickinfX\0");
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("no accessor"), "{e}");

        // Two accessors name it.
        let mut img = synthetic_image();
        put(&mut img, 0x6100, b"gimmickinfo\0");
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("2 accessors"), "{e}");

        // The accessor is there but the call is not.
        let mut img = synthetic_image();
        img[FUNCS[0] + B_OFF] = 0x00;
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("no loader call"), "{e}");

        // The call targets outside the image.
        let mut img = synthetic_image();
        let rel_at = FUNCS[0] + B_OFF + 15;
        img[rel_at..rel_at + 4].copy_from_slice(&0x7000_0000i32.to_le_bytes());
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("outside the image"), "{e}");

        // Empty and tiny images are errors, not panics.
        assert!(resolve_record_loader(&[], SYN_BASE).is_err());
        assert!(resolve_record_loader(&[0x48, 0x8B, 0x0D], SYN_BASE).is_err());
        assert!(resolve_manager_slot(&[], GIMMICK_TABLE).is_err());
        assert!(resolve_manager_slot_based(&[0x4D, 0x8B, 0x09], usize::MAX, ITEM_TABLE).is_err());
    }

    #[test]
    fn manager_slot_reports_what_failed() {
        // No getter: the accessor is there and named, nothing calls it, so it
        // is never found at all.
        let mut img = synthetic_image();
        img[GETTERS[0]] = 0x00;
        let e = resolve_manager_slot(&img, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("no accessor"), "{e}");
        // ...and one table's getter going missing does not affect another.
        assert_eq!(resolve_manager_slot(&img, DROPSET_TABLE), Ok(FOUR[1].1));

        // The getter's call reaches no head: the getter is an orphan.
        let mut img = synthetic_image();
        let at = GETTERS[0] + G_CALL_AT + 1;
        img[at..at + 4].copy_from_slice(&rel32(GETTERS[0] + G_CALL_AT + 5, 0x7F00));
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.orphans(), &[GETTERS[0]]);
        let e = sites.manager_slot(&img, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("orphan getters=1"), "{e}");
    }

    /// The slot is a vote: no callers, too few, or callers disagreeing are
    /// errors for that table, never a pick.
    #[test]
    fn the_slot_vote_must_be_settled() {
        // No callers at all.
        let mut img = synthetic_image();
        img[CALLERS[0]..CALLERS[0] + 12 * VOTES].fill(0);
        let e = resolve_manager_slot(&img, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("no `mov rcx,[rip+slot]; call` caller"), "{e}");
        assert_eq!(resolve_manager_slot(&img, DROPSET_TABLE), Ok(FOUR[1].1));
        // One caller, below MIN_SLOT_VOTES.
        let mut img = synthetic_image();
        img[CALLERS[0] + 12..CALLERS[0] + 12 * VOTES].fill(0);
        let e = resolve_manager_slot(&img, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("fewer than 2"), "{e}");
        // Exactly MIN_SLOT_VOTES is enough.
        let mut img = synthetic_image();
        img[CALLERS[0] + 12 * MIN_SLOT_VOTES..CALLERS[0] + 12 * VOTES].fill(0);
        assert_eq!(resolve_manager_slot(&img, GIMMICK_TABLE), Ok(FOUR[0].1));
        // One caller loading another slot breaks unanimity.
        let mut img = synthetic_image();
        put_callers(&mut img, 0x3600, 1, 0x7900, GETTERS[0]);
        let e = resolve_manager_slot(&img, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("load 2 different slots"), "{e}");
        assert_eq!(resolve_manager_slot(&img, DROPSET_TABLE), Ok(FOUR[1].1));
        let g = AccessorSites::scan(&img, None).unwrap().getters().iter().find(|g| g.at == GETTERS[0]).cloned().unwrap();
        assert_eq!(g.votes, vec![(FOUR[0].1, VOTES), (0x7900, 1)]);
        assert_eq!(g.vote_count(), VOTES + 1);
        // A caller pair whose call lands anywhere else is no vote.
        let mut img = synthetic_image();
        put_callers(&mut img, 0x3600, 5, 0x7900, GETTERS[0] + 1);
        assert_eq!(resolve_manager_slot(&img, GIMMICK_TABLE), Ok(FOUR[0].1));
    }

    #[test]
    fn indirect_candidates_that_are_not_the_table_are_skipped_not_errors() {
        // A decoy cell whose value is below the image base, or whose VA lands
        // past the end of the image, is not a name in this image. Neither may
        // turn into an error for a table that resolves fine.
        for bad in [7u64, (SYN_BASE + 0x9000) as u64] {
            let mut img = synthetic_image();
            put(&mut img, 0x6910, &bad.to_le_bytes());
            assert_eq!(resolve_manager_slot_based(&img, SYN_BASE, FACTION_NODE_TABLE), Ok(FOUR[3].1));
        }
        // And a wrong base makes the *name* stop resolving, rather than
        // reading some other byte range as a string.
        let img = synthetic_image();
        let e = resolve_manager_slot_based(&img, SYN_BASE + 0x10, FACTION_NODE_TABLE).unwrap_err();
        assert!(e.contains("no accessor of any encoding"), "{e}");
    }

    #[test]
    fn the_census_names_every_encoding_it_kept() {
        let img = synthetic_image();
        let e = resolve_manager_slot_based(&img, SYN_BASE, b"NoSuchTable").unwrap_err();
        assert!(e.contains("lea r8=2"), "{e}");
        assert!(e.contains("mov r8=3"), "{e}");
        assert!(e.contains("getters=5"), "{e}");
        assert!(e.contains(&format!("callers={}", 5 * VOTES)), "{e}");
        let e = resolve_manager_slot(&img, b"NoSuchTable").unwrap_err();
        assert!(e.contains("lea r8=2"), "{e}");
        assert!(!e.contains("mov r8"), "{e}");
    }

    /// One scan answers for every table, and answers what the per-call
    /// resolvers answer.
    ///
    /// This is the whole claim `AccessorSites` makes: `desert-dispatch`
    /// resolves `FactionNode` and `dropsetinfo` from one scan instead of two,
    /// and must get the same two addresses it got when each call scanned for
    /// itself. The decoy is in this image too, so "same answer" includes still
    /// skipping it.
    #[test]
    fn one_scan_answers_for_every_table() {
        let img = synthetic_image();
        let sites = AccessorSites::scan(&img, Some(SYN_BASE)).unwrap();
        for (table, slot, loader) in FOUR {
            assert_eq!(sites.manager_slot(&img, table), resolve_manager_slot_based(&img, SYN_BASE, table));
            assert_eq!(sites.manager_slot(&img, table), Ok(slot));
            assert_eq!(
                sites.record_loader(&img, SYN_BASE, table),
                resolve_record_loader_for(&img, SYN_BASE, table)
            );
            assert_eq!(sites.record_loader(&img, SYN_BASE, table), Ok(SYN_BASE + loader));
        }
        // A base-less scan is the looter's shape: the indirect encoding is
        // never kept, so the two tables only it names stay unreachable and the
        // other two answer exactly what the per-call resolver answers.
        let lea = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(lea.manager_slot(&img, GIMMICK_TABLE), resolve_manager_slot(&img, GIMMICK_TABLE));
        assert_eq!(lea.manager_slot(&img, GIMMICK_TABLE), Ok(FOUR[0].1));
        assert_eq!(lea.manager_slot(&img, DROPSET_TABLE), Ok(FOUR[1].1));
        assert!(lea.manager_slot(&img, ITEM_TABLE).is_err());
        assert!(lea.manager_slot(&img, FACTION_NODE_TABLE).is_err());
        // A base-less scan still hands back an address for a `lea`-named
        // table: the base it lacks is the one that reads a name out of a
        // pointer cell, not the one an address is built from. This is the
        // shape `desert_harvest::gatherer` uses.
        assert_eq!(lea.record_loader(&img, SYN_BASE, GIMMICK_TABLE), Ok(SYN_BASE + FOUR[0].2));
        assert!(lea.record_loader(&img, SYN_BASE, FACTION_NODE_TABLE).is_err());
    }

    /// A base-less scan keeps nothing of the indirect encoding.
    ///
    /// This was a cost guard when the head was what the image walk searched
    /// for (a per-lookup base once doubled the looter's startup scan); since
    /// 26636972 the walk is for the getter either way, and what stays is the
    /// contract: a base-less census never names, counts or answers for the
    /// `mov r8` encoding.
    #[test]
    fn a_base_less_scan_skips_the_indirect_encodings() {
        let img = synthetic_image();
        let lea = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(lea.counts(), [2, 0]);
        let e = lea.manager_slot(&img, b"NoSuchTable").unwrap_err();
        for t in ACCESSORS.iter().filter(|t| !t.indirect) {
            assert!(e.contains(t.label), "census is missing {}: {e}", t.label);
        }
        for t in ACCESSORS.iter().filter(|t| t.indirect) {
            assert!(!e.contains(t.label), "census names the unkept {}: {e}", t.label);
        }
        assert!(e.contains("the lea encoding"), "{e}");
        assert!(lea.census(&img).unwrap().iter().all(|r| r.encoding == 0));
    }

    /// Sites from one image are refused for another rather than answered. The
    /// two images here are the same length, so the pointer is what separates
    /// them.
    #[test]
    fn sites_from_another_image_are_refused() {
        let img = synthetic_image();
        let other = synthetic_image();
        let sites = AccessorSites::scan(&img, Some(SYN_BASE)).unwrap();
        assert_eq!(sites.manager_slot(&img, GIMMICK_TABLE), Ok(FOUR[0].1));
        let e = sites.manager_slot(&other, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("different image"), "{e}");
        let e = sites.record_loader(&other, SYN_BASE, GIMMICK_TABLE).unwrap_err();
        assert!(e.contains("different image"), "{e}");
    }

    /// Two loader calls in one window is an ambiguity: the point is to find
    /// the one call, not to prefer one.
    #[test]
    fn a_second_loader_call_in_the_window_is_ambiguous() {
        let mut img = synthetic_image();
        // A second call in the fill, before the real one.
        let at = FUNCS[0] + CALL_OFF + 0x20;
        let mut c = vec![0x4C, 0x8D, 0x4D, 0xD0, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8];
        c.extend_from_slice(&rel32(at + c.len() + 4, FOUR[1].2));
        put(&mut img, at, &c);
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("2 loader calls"), "{e}");
        assert_eq!(resolve_record_loader_for(&img, SYN_BASE, DROPSET_TABLE), Ok(SYN_BASE + FOUR[1].2));
    }

    #[test]
    fn the_loader_search_stops_at_the_window_and_the_next_head() {
        // A call that starts past B_WINDOW is not found; one byte inside it is.
        let mut img = synthetic_image();
        let call = img[FUNCS[0] + B_OFF..FUNCS[0] + B_OFF + 19].to_vec();
        img[FUNCS[0] + B_OFF..FUNCS[0] + B_OFF + 19].fill(0);
        let far = FUNCS[0] + CALL_OFF + B_WINDOW;
        let mut moved = call.clone();
        moved[15..19].copy_from_slice(&rel32(far + 19, FOUR[0].2));
        put(&mut img, far, &moved);
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("no loader call"), "{e}");
        img[far..far + 19].fill(0);
        let near = far - 1;
        moved[15..19].copy_from_slice(&rel32(near + 19, FOUR[0].2));
        put(&mut img, near, &moved);
        assert_eq!(resolve_record_loader(&img, SYN_BASE), Ok(SYN_BASE + FOUR[0].2));

        // Another accessor's head between the file-load call and the loader
        // call: the search stops there and does not borrow the call. Its
        // function starts 0x70 into this one, its head lands in the fill, and
        // a getter of its own reaches it.
        let mut img = synthetic_image();
        let inner = FUNCS[0] + 0x70;
        put(&mut img, inner + HEAD_AT, &head_bytes(inner + HEAD_AT, false, 0x6400));
        put_getter(&mut img, 0x900, inner);
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("no loader call"), "{e}");
    }

    #[test]
    fn a_loader_call_whose_target_is_not_a_loader_is_an_error() {
        let mut img = synthetic_image();
        img[FOUR[0].2] ^= 0xFF;
        let e = resolve_record_loader(&img, SYN_BASE).unwrap_err();
        assert!(e.contains("does not open with LOADER_PREFIX"), "{e}");
        // The other tables are unaffected, and a loader with only the common
        // prefix is still a loader to the resolver.
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.record_loader(&img, SYN_BASE, DROPSET_TABLE), Ok(SYN_BASE + FOUR[1].2));
        assert_ne!(img.get(FOUR[1].2..FOUR[1].2 + LOADER_STOLEN), Some(&LOADER_PROLOGUE[..]));
    }

    #[test]
    fn an_unknown_tail_is_rejected_and_counted_not_a_site() {
        let mut img = synthetic_image();
        // `lea rcx,[rbx+0x50]`: one ModRM bit off the known shape.
        img[FUNCS[1] + HEAD_AT + A_HEAD_LEN + 2] = 0x4B;
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.counts(), [1, 0]);
        assert_eq!(sites.rejected(), &[FUNCS[1] + HEAD_AT]);
        let e = sites.manager_slot(&img, DROPSET_TABLE).unwrap_err();
        assert!(e.contains("unknown tail=1"), "{e}");
        assert_eq!(sites.manager_slot(&img, GIMMICK_TABLE), Ok(FOUR[0].1));
    }

    #[test]
    fn a_getter_that_reaches_no_head_is_an_orphan() {
        // The head moved past HEAD_WINDOW.
        let mut img = synthetic_image();
        let h = FUNCS[1] + HEAD_AT;
        let head = img[h..h + A_HEAD_LEN].to_vec();
        img[h..h + A_HEAD_LEN].fill(0x90);
        put(&mut img, FUNCS[1] + HEAD_WINDOW, &head);
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.orphans(), &[GETTERS[1]]);
        assert!(sites.manager_slot(&img, DROPSET_TABLE).is_err());
        assert_eq!(sites.manager_slot(&img, GIMMICK_TABLE), Ok(FOUR[0].1));

        // Two heads in the window: not an accessor function this module knows.
        let mut img = synthetic_image();
        put(&mut img, FUNCS[1] + 0x10, &head_bytes(FUNCS[1] + 0x10, false, 0x6400));
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.orphans(), &[GETTERS[1]]);

        // The call moved past CALL_WINDOW (the decoy's getter, the last, so
        // the moved call lands on nobody else's bytes).
        let mut img = synthetic_image();
        let g = GETTERS[4];
        img[g + G_CALL_AT..g + G_CALL_AT + 5].fill(0x90);
        let far = g + CALL_WINDOW;
        img[far] = 0xE8;
        put(&mut img, far + 1, &rel32(far + 5, FUNCS[1]));
        let sites = AccessorSites::scan(&img, None).unwrap();
        assert_eq!(sites.orphans(), &[g]);
    }

    #[test]
    fn accessor_tails_parse_in_the_one_shape_and_nothing_else() {
        assert_eq!(parse_accessor_tail(&[0x48, 0x8D, 0x4D, 0x50, 0xE8, 1, 2, 3, 4]), Some((AccessorTail::RbpDisp8(0x50), 4)));
        assert_eq!(parse_accessor_tail(&[0x48, 0x8D, 0x4D, 0x40, 0xE8]), Some((AccessorTail::RbpDisp8(0x40), 4)));
        // Not a call after the lea, a different base register, the old shapes,
        // too short.
        assert_eq!(parse_accessor_tail(&[0x48, 0x8D, 0x4D, 0x50, 0xE9]), None);
        assert_eq!(parse_accessor_tail(&[0x48, 0x8D, 0x4B, 0x50, 0xE8]), None);
        assert_eq!(parse_accessor_tail(&[0x49, 0x8D, 0x4B, 0x10, 0xE8]), None);
        assert_eq!(parse_accessor_tail(&[0x48, 0x8D, 0x4C, 0x24, 0x70, 0xE8]), None);
        assert_eq!(parse_accessor_tail(&[0x48, 0x8D, 0x4D, 0x50]), None);
        assert_eq!(parse_accessor_tail(&[]), None);
    }

    #[test]
    fn loader_calls_parse_in_every_grammar_shape() {
        let lea_r9 = [0x4C, 0x8D, 0x4D, 0xD0];
        let idx: [(&[u8], IndexLoad); 6] = [
            (&[], IndexLoad::None),
            (&[0x45, 0x0F, 0xB7, 0xC7], IndexLoad::Movzx),
            (&[0x45, 0x0F, 0xB7, 0xC6], IndexLoad::Movzx),
            (&[0x44, 0x0F, 0xB7, 0xC7], IndexLoad::Movzx),
            (&[0x45, 0x0F, 0xB6, 0xC7], IndexLoad::MovzxByte),
            (&[0x45, 0x8B, 0xC7], IndexLoad::Mov),
        ];
        let rdx: [&[u8]; 2] = [&[0x48, 0x8B, 0xD6], &[0x49, 0x8B, 0xD0]];
        let rcx: [&[u8]; 2] = [&[0x49, 0x8B, 0xCE], &[0x48, 0x8B, 0xCB]];
        for (i, index) in idx {
            for r in rdx {
                for c in rcx {
                    let mut b = lea_r9.to_vec();
                    b.extend_from_slice(i);
                    b.extend_from_slice(r);
                    b.extend_from_slice(c);
                    let call_at = b.len();
                    b.extend_from_slice(&[0xE8, 1, 2, 3, 4]);
                    assert_eq!(
                        parse_loader_call(&b),
                        Some(LoaderCall { index, r9_disp: -0x30, call_at }),
                        "{b:02X?}"
                    );
                    // Every truncation short of the E8 is rejected, not a panic.
                    for n in 0..=call_at {
                        assert_eq!(parse_loader_call(&b[..n]), None);
                    }
                }
            }
        }
        // An index load into some register other than r8d, the two moves the
        // other way round, and the old rsp form are not this call.
        let no = [
            &[0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x8B, 0xCE, 0x48, 0x8B, 0xD7, 0x48, 0x8B, 0xCE, 0xE8][..],
            &[0x4C, 0x8D, 0x4D, 0xD0, 0x48, 0x8B, 0xCE, 0x48, 0x8B, 0xD7, 0xE8],
            &[0x4C, 0x8D, 0x4C, 0x24, 0x30, 0x48, 0x8D, 0x94, 0x24, 0x88, 0, 0, 0, 0x48, 0x8B, 0xCB, 0xE8],
        ];
        for b in no {
            assert_eq!(parse_loader_call(b), None, "{b:02X?}");
        }
        assert_eq!(parse_loader_call(&LCALL).map(|c| c.index), Some(IndexLoad::Movzx));
    }

    #[test]
    fn the_26949954_fill_parses_to_a_one_record_stream() {
        let code = hex_bytes(FILL_26949954);
        let one = StreamFill { layout: StreamLayout::NEW, cursor: CursorFill::Register };
        assert_eq!(parse_stream_fill(&code, -0x30), Some(one));
        // The r9 displacement is what the offsets are relative to.
        assert_eq!(
            parse_stream_fill(&code, -0x40).map(|f| f.layout),
            Some(StreamLayout { buf: 0x30, size: 0x38, cursor: 0x3C })
        );
        // A store below the object's start is not a field of it.
        assert_eq!(parse_stream_fill(&code, -0x0F), None);
    }

    #[test]
    fn the_26636972_fill_still_parses_to_a_loaded_cursor() {
        let code = hex_bytes(FILL_26636972);
        assert_eq!(
            parse_stream_fill(&code, -0x30),
            Some(StreamFill { layout: StreamLayout::NEW, cursor: CursorFill::FileOffset })
        );
    }

    #[test]
    fn a_fill_missing_a_store_or_with_one_twice_does_not_parse() {
        let code = hex_bytes(FILL_26949954);
        // Drop the cursor store (`89 7D FC` -> `90 90 90`): no cursor.
        let cut = code.windows(3).position(|w| w == [0x89, 0x7D, 0xFC]).unwrap();
        let mut missing = code.clone();
        missing[cut..cut + 3].fill(0x90);
        assert_eq!(parse_stream_fill(&missing, -0x30), None);
        // The size pair twice: ambiguous.
        let mut twice = code.clone();
        twice.extend_from_slice(&[0x8B, 0x43, 0x0C, 0x89, 0x45, 0xF4]);
        assert_eq!(parse_stream_fill(&twice, -0x30), None);
        // The buffer stored twice: ambiguous.
        let mut buf2 = code.clone();
        buf2.extend_from_slice(&[0x48, 0x8B, 0x03, 0x48, 0x89, 0x45, 0xE0]);
        assert_eq!(parse_stream_fill(&buf2, -0x30), None);
        // A second dword field stored: which one is the cursor is ambiguous.
        let mut two = code.clone();
        two.extend_from_slice(&[0x89, 0x7D, 0xDC]);
        assert_eq!(parse_stream_fill(&two, -0x30), None);
        // The old rsp-relative stores are not read any more.
        let old = [
            0x48, 0x8B, 0x01, 0x48, 0x89, 0x44, 0x24, 0x50, 0x8B, 0x41, 0x0C, 0x89, 0x44, 0x24, 0x58, 0x8B, 0x42,
            0x04, 0x89, 0x44, 0x24, 0x5C,
        ];
        assert_eq!(parse_stream_fill(&old, 0x30), None);
        assert_eq!(parse_stream_fill(&[], -0x30), None);
    }

    #[test]
    fn register_allocated_variants_parse() {
        // Holder in rcx, the cursor through a SIB, [rdx+r15+0x4].
        let sib = [
            0x48, 0x8B, 0x01, 0x48, 0x89, 0x45, 0xF0, 0x8B, 0x41, 0x0C, 0x89, 0x45, 0xF8, 0x44, 0x89, 0x6D, 0xFC,
            0x42, 0x8B, 0x44, 0x3A, 0x04, 0x89, 0x45, 0xFC,
        ];
        assert_eq!(parse_stream_fill(&sib, -0x30), Some(StreamFill { layout: StreamLayout::NEW, cursor: CursorFill::FileOffset }));
        // The cursor from r13d alone is a register store.
        assert_eq!(
            parse_stream_fill(&sib[..17], -0x30),
            Some(StreamFill { layout: StreamLayout::NEW, cursor: CursorFill::Register })
        );
        // The size must come off the buffer's holder: off another register it
        // is no size at all.
        let mut other = sib;
        other[8] = 0x42;
        assert_eq!(parse_stream_fill(&other, -0x30), None);
    }

    #[test]
    fn the_old_layout_round_trips_through_a_synthesised_fill() {
        let mut code = vec![0x90; 4];
        code.extend_from_slice(&[0x48, 0x8B, 0x03, 0x48, 0x89, 0x45, 0xE0]);
        code.extend_from_slice(&[0x8B, 0x43, 0x0C, 0x89, 0x45, 0xE8]);
        code.extend_from_slice(&[0x8B, 0x42, 0x04, 0x89, 0x45, 0xEC]);
        assert_eq!(parse_stream_fill(&code, -0x30).map(|f| f.layout), Some(StreamLayout::OLD));
    }

    fn reading(l: StreamLayout, buf: usize, size: u32, cursor: u32) -> StreamReading {
        StreamReading { layout: l, buf: Some(buf), size: Some(size), cursor: Some(cursor) }
    }

    #[test]
    fn choose_layout_takes_the_one_that_validates() {
        // A one-record stream: the old offsets read two zeroed qwords.
        let c = [reading(StreamLayout::NEW, 0x1238_0000, 0x2F5, 0), reading(StreamLayout::OLD, 0, 0, 0)];
        let (l, why) = choose_layout(&c, 0x2F5).unwrap();
        assert_eq!(l, StreamLayout::NEW);
        assert!(why.contains("matches entry[idx].size"), "{why}");
        // And the other way round.
        let c = [reading(StreamLayout::NEW, 0x7FF0_0000, 0x10, 0x99), reading(StreamLayout::OLD, 0x1238_0000, 0x40, 0)];
        assert_eq!(choose_layout(&c, 0x40).map(|r| r.0), Ok(StreamLayout::OLD));
    }

    #[test]
    fn choose_layout_refuses_none_and_refuses_two() {
        let none = [
            reading(StreamLayout::NEW, 0, 0x20, 0),
            reading(StreamLayout::OLD, 0x1000, 0x21, 0),
            StreamReading { layout: StreamLayout::OLD, buf: None, size: None, cursor: None },
            reading(StreamLayout::NEW, 0x1000, 0x20, 0x8),
        ];
        let e = choose_layout(&none, 0x20).unwrap_err();
        assert!(e.contains("null") && e.contains("size 0x21") && e.contains("cursor 0x8"), "{e}");
        // A whole-table stream (the 26636972 shape) is not a one-record one.
        assert!(choose_layout(&[reading(StreamLayout::NEW, 0x1000, 0x0103_0000, 0x400)], 0x20).is_err());
        // A zero size never matches, even a zero expectation.
        assert!(choose_layout(&[reading(StreamLayout::NEW, 0x1000, 0, 0)], 0).is_err());
        // Both validate: an ambiguity.
        let two = [reading(StreamLayout::NEW, 0x1000, 0x20, 0), reading(StreamLayout::OLD, 0x2000, 0x20, 0)];
        assert!(choose_layout(&two, 0x20).unwrap_err().contains("refusing to guess"));
        assert!(choose_layout(&[], 0x20).is_err());
    }

    /// A synthetic address space: regions of bytes at addresses, read the way
    /// `safe::read_into` reads (all or nothing).
    struct Mem(Vec<(usize, Vec<u8>)>);

    impl Mem {
        fn read(&self, addr: usize, len: usize) -> Option<Vec<u8>> {
            self.0.iter().find_map(|(at, b)| {
                let off = addr.checked_sub(*at)?;
                b.get(off..off.checked_add(len)?).map(<[u8]>::to_vec)
            })
        }
    }

    /// Lay out `records` (key, blocks, load factor) under `l` in fresh memory.
    /// `(key, vanilla blocks, load factor)` for one synthetic record.
    type SynthRecord = (u32, Vec<(u32, u64, u64)>, u64);

    fn synth(l: &ParsedLayout, records: &[SynthRecord]) -> (Mem, Vec<ParsedSample>) {
        let mut mem = Vec::new();
        let mut samples = Vec::new();
        let mut next = 0x1000_0000usize;
        for (key, blocks, k) in records {
            let obj = next;
            let list = next + 0x1_0000;
            next += 0x10_0000;
            let mut o = vec![0u8; PARSED_WINDOW];
            // Filler that looks like nothing in particular: small odd values.
            for (i, c) in o.chunks_mut(4).enumerate() {
                c.copy_from_slice(&((i as u32) * 2 + 1001).to_le_bytes());
            }
            o[l.key..l.key + 4].copy_from_slice(&key.to_le_bytes());
            match l.head {
                None => {
                    o[l.list..l.list + 8].copy_from_slice(&(list as u64).to_le_bytes());
                    o[l.count..l.count + 4].copy_from_slice(&(blocks.len() as u32).to_le_bytes());
                }
                Some(h) => {
                    let hdr_at = next - 0x8_0000;
                    let mut hdr = vec![0u8; 0x40];
                    hdr[l.list..l.list + 8].copy_from_slice(&(list as u64).to_le_bytes());
                    hdr[l.count..l.count + 4].copy_from_slice(&(blocks.len() as u32).to_le_bytes());
                    o[h..h + 8].copy_from_slice(&(hdr_at as u64).to_le_bytes());
                    mem.push((hdr_at, hdr));
                }
            }
            let mut entries = vec![0u8; blocks.len() * l.entry];
            for (i, &(item, mn, mx)) in blocks.iter().enumerate() {
                let baddr = list + 0x1000 + i * 0x200;
                entries[i * l.entry..i * l.entry + 8].copy_from_slice(&(baddr as u64).to_le_bytes());
                let mut b = vec![0x5Au8; BLOCK_WINDOW];
                b[l.block_item..l.block_item + 4].copy_from_slice(&item.to_le_bytes());
                b[l.block_min..l.block_min + 8].copy_from_slice(&(mn * k).to_le_bytes());
                b[l.block_max..l.block_max + 8].copy_from_slice(&(mx * k).to_le_bytes());
                mem.push((baddr, b));
            }
            mem.push((obj, o));
            mem.push((list, entries));
            samples.push(ParsedSample { key: *key, obj, blocks: blocks.clone() });
        }
        (Mem(mem), samples)
    }

    fn sample_records() -> Vec<SynthRecord> {
        vec![
            (1001081, vec![(22008, 5, 5)], 2),
            (17020006, vec![(757006, 4, 7), (757007, 2, 3), (1, 1, 1)], 1),
            (1002971, vec![(710001, 1, 1)], 2),
            (17080001, vec![(5001, 1, 2), (5002, 3, 6)], 5),
        ]
    }

    #[test]
    fn the_old_layout_is_taken_when_it_fits() {
        let (mem, samples) = synth(&ParsedLayout::OLD, &sample_records());
        assert_eq!(probe_parsed_layout(&samples, |a, n| mem.read(a, n)), Ok(ParsedLayout::OLD));
    }

    #[test]
    fn a_shifted_layout_is_found_by_narrowing() {
        let moved = ParsedLayout {
            key: 0x18,
            head: None,
            list: 0x1f0,
            count: 0x1f8,
            entry: 16,
            entry_item: Some(8),
            block_item: 0x60,
            block_min: 0x10,
            block_max: 0x18,
        };
        let (mem, samples) = synth(&moved, &sample_records());
        assert_eq!(probe_parsed_layout(&samples, |a, n| mem.read(a, n)), Ok(moved));
        assert!(moved.describe().starts_with("key +0x18, list +0x1f0, count +0x1f8, entry 16"));
        // An 8-byte stride with no entry key field is found too.
        let narrow = ParsedLayout { entry: 8, entry_item: None, ..moved };
        let (mem, samples) = synth(&narrow, &sample_records());
        assert_eq!(probe_parsed_layout(&samples, |a, n| mem.read(a, n)), Ok(narrow));
    }

    #[test]
    fn the_probe_says_which_step_failed() {
        let (mem, mut samples) = synth(&ParsedLayout::OLD, &sample_records());
        // A remembered key that is in no object: the key step fails.
        if let Some(s) = samples.get_mut(0) {
            s.key = 0xDEAD_BEEF;
        }
        let e = probe_parsed_layout(&samples, |a, n| mem.read(a, n)).unwrap_err();
        assert!(e.starts_with("key: 0 candidate offsets"), "{e}");
        // Nothing readable at all.
        let e = probe_parsed_layout(&samples, |_, _| None).unwrap_err();
        assert!(e.starts_with("none of 4 remembered records"), "{e}");
        assert!(probe_parsed_layout(&[], |_, _| None).is_err());
        // Remembered yields that are no whole multiple of what is there.
        let (mem, mut samples) = synth(&ParsedLayout::OLD, &sample_records());
        for s in &mut samples {
            for b in &mut s.blocks {
                b.1 = 1_000_003;
            }
        }
        let e = probe_parsed_layout(&samples, |a, n| mem.read(a, n)).unwrap_err();
        assert!(e.starts_with("list/block:"), "{e}");
    }

    #[test]
    fn a_vanilla_factor_is_one_whole_multiplier_for_both_halves() {
        assert_eq!(vanilla_factor(10, 10, 5, 5), Some(2));
        assert_eq!(vanilla_factor(8, 14, 4, 7), Some(2));
        assert_eq!(vanilla_factor(4, 7, 4, 7), Some(1));
        assert_eq!(vanilla_factor(8, 7, 4, 7), None, "two different factors");
        assert_eq!(vanilla_factor(9, 14, 4, 7), None, "not a multiple");
        assert_eq!(vanilla_factor(0, 0, 4, 7), None);
    }

    #[test]
    fn load_factors_are_whole_and_bounded() {
        assert_eq!(load_factor(10, 5), Some(2));
        assert_eq!(load_factor(5, 5), Some(1));
        assert_eq!(load_factor(7, 5), None);
        assert_eq!(load_factor(0, 5), None);
        assert_eq!(load_factor(5, 0), None);
        assert_eq!(load_factor(5 * (MAX_LOAD_MULT + 1), 5), None);
    }

    /// Write `v` at `off` in the object of every sample (a second key copy,
    /// a vector capacity).
    fn poke_objects(mem: &mut Mem, samples: &[ParsedSample], off: usize, v: impl Fn(&ParsedSample) -> u32) {
        for smp in samples {
            if let Some((_, b)) = mem.0.iter_mut().find(|(at, _)| *at == smp.obj) {
                b[off..off + 4].copy_from_slice(&v(smp).to_le_bytes());
            }
        }
    }

    /// A `{ptr, size, cap}`-shaped layout with the key at `+0x10`, as the
    /// 26361232 dumps showed the key; only a test fixture.
    const SHAPED: ParsedLayout = ParsedLayout { key: 0x10, list: 0xD0, count: 0xD8, ..ParsedLayout::OLD };

    #[test]
    fn the_count_step_names_its_best_near_miss() {
        let (mut mem, samples) = synth(&SHAPED, &sample_records());
        // One record's count stops matching: no offset holds it on all four,
        // and the error says +0xd8 held it on three.
        poke_objects(&mut mem, &samples[..1], 0xD8, |_| 9);
        let e = probe_parsed_layout(&samples, |a, n| mem.read(a, n)).unwrap_err();
        assert!(e.contains("best count offset +0xd8 on 3 of 4"), "{e}");
    }

    #[test]
    fn the_item_finder_follows_the_chain() {
        let l = ParsedLayout { list: 0x70, count: 0x78, ..SHAPED };
        let (mem, samples) = synth(&l, &sample_records());
        let s = &samples[1];
        let item = s.blocks[0].0;
        let paths = find_item_paths(s.obj, item, |a, n| mem.read(a, n), 3, 200, 4);
        assert!(paths.contains(&vec![0x70, 0, l.block_item]), "{paths:x?}");
        // Bounded: no nodes, no hits; depth 0 sees only the object itself.
        assert!(find_item_paths(s.obj, item, |a, n| mem.read(a, n), 3, 0, 4).is_empty());
        assert!(find_item_paths(s.obj, item, |a, n| mem.read(a, n), 0, 200, 4).is_empty());
        assert!(find_item_paths(s.obj, item, |_, _| None, 3, 200, 4).is_empty());
    }

    /// The shape the 26361232 dumps showed (the key twice, a full vector whose
    /// size and capacity read the same), with block offsets that are not the
    /// old ones, so neither known layout fits and the general probe has to
    /// carry both key copies and both counts through to the end.
    #[test]
    fn redundant_copies_are_carried_and_collapsed() {
        let moved = ParsedLayout { block_item: 0x60, block_min: 0x10, block_max: 0x18, ..SHAPED };
        let (mut mem, samples) = synth(&moved, &sample_records());
        poke_objects(&mut mem, &samples, 0x44, |s| s.key);
        poke_objects(&mut mem, &samples, 0xDC, |s| s.blocks.len() as u32);
        assert_eq!(probe_parsed_layout(&samples, |a, n| mem.read(a, n)), Ok(moved));
    }

    #[test]
    fn choose_parsed_collapses_copies_and_refuses_two_structures() {
        let a = SHAPED;
        let copies = [ParsedLayout { key: 0x44, ..a }, ParsedLayout { count: 0xDC, ..a }, a, ParsedLayout { block_item: 0x6C, ..a }];
        assert_eq!(choose_parsed(&copies), Ok(a));
        // No adjacent count: the lowest one.
        let far = [ParsedLayout { count: 0x120, ..a }, ParsedLayout { count: 0x100, ..a }];
        assert_eq!(choose_parsed(&far).map(|l| l.count), Ok(0x100));
        let two = [a, ParsedLayout { list: 0x70, count: 0x78, ..a }];
        let e = choose_parsed(&two).unwrap_err();
        assert!(e.starts_with("list: 2 different layouts"), "{e}");
        assert!(choose_parsed(&[]).is_err());
    }

    #[test]
    fn the_26361232_layout_is_a_known_one_and_describes_itself() {
        let (mem, samples) = synth(&ParsedLayout::NEW, &sample_records());
        assert_eq!(probe_parsed_layout(&samples, |a, n| mem.read(a, n)), Ok(ParsedLayout::NEW));
        assert_eq!(
            ParsedLayout::NEW.describe(),
            "key +0x10, list +0x128 -> +0x0, count +0x128 -> +0x8, entry 16, block item +0x68, min +0x20, max +0x28"
        );
        assert_eq!(
            ParsedLayout::OLD.describe(),
            "key +0x8, list +0x278, count +0x280, entry 16, block item +0x68, min +0x20, max +0x28"
        );
    }

    fn hexb(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }

    /// `mine_rock_09` (key 1001482) as the 26361232 launch of 2026-11-01
    /// 21:05 UTC dumped it: the object's first 0x130 bytes, the list-header
    /// run its `+0x70` points into (its output-list header is the fourth,
    /// at `+0x30`, which the object's `+0x128` points at), the entries and
    /// the first block, byte for byte. The other two blocks were not dumped
    /// and are the first one with its item id swapped for theirs.
    #[test]
    fn the_26361232_layout_fits_the_real_mine_rock_bytes() {
        let obj = 0x39E_BAE0_3800usize;
        let mut o = hexb(
            "68 88 B6 45 01 00 00 00 40 10 DF BA 9E 03 00 00 0A 48 0F 00 00 00 00 00 60 D6 D3 BA 9E 03 00 00 \
             00 00 00 00 00 00 00 00 80 F0 D9 BA 9E 03 00 00 07 00 00 00 07 00 00 00 A0 F0 D9 BA 9E 03 00 00 \
             00 02 00 00 0A 48 0F 00 20 00 00 00 00 00 00 00 80 10 DF BA 9E 03 00 00 20 CD E9 46 01 00 00 00",
        );
        // The probe reads a 0x400-byte window; the real object is at least
        // that big (0x300 of it was dumped), so pad past what was shown.
        o.resize(PARSED_WINDOW, 0);
        o[0x70..0x88].copy_from_slice(&hexb(
            "30 EE D6 BA 9E 03 00 00 40 EE D6 BA 9E 03 00 00 50 EE D6 BA 9E 03 00 00",
        ));
        o[0xC8] = 0xFF;
        o[0xD0..0xE0].copy_from_slice(&hexb("00 F1 D9 BA 9E 03 00 00 03 00 00 00 03 00 00 00"));
        o[0x128..0x130].copy_from_slice(&hexb("60 EE D6 BA 9E 03 00 00"));
        let headers = hexb(
            "18 FB 7D BA 9E 03 00 00 01 00 00 00 01 00 00 00 20 FB 7D BA 9E 03 00 00 02 00 00 00 02 00 00 00 \
             28 FB 7D BA 9E 03 00 00 01 00 00 00 01 00 00 00 C0 9F D0 BA 9E 03 00 00 03 00 00 00 03 00 00 00 \
             A4 4E 00 00 7E C6 D8 9A 0A 48 0F 00 00 00 00 00 48 FB 7D BA 9E 03 00 00 01 00 00 00 01 00 00 00",
        );
        let entries = hexb(
            "40 D7 D3 BA 9E 03 00 00 00 00 00 00 FF FF FF FF B0 D7 D3 BA 9E 03 00 00 00 00 00 00 5F 72 6F 63 \
             20 D8 D3 BA 9E 03 00 00 00 00 00 00 00 00 00 00 80 E3 D3 BA 9E 03 00 00 00 00 00 00 00 00 00 00",
        );
        let block = |item: u32| {
            let mut b = hexb(
                "00 00 00 00 FF FF FF FF FF FF 00 00 BA 8C A4 1D 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                 01 00 00 00 00 00 00 00 01 00 00 00 00 00 00 00 FF FF 00 00 00 00 00 00 27 05 00 00 00 00 00 00 \
                 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                 00 00 00 00 00 00 00 00 F1 44 0F 00 00 00 00 00 00 00 00 00 FF FF FF FF 66 23 00 00 BA 8C A4 1D",
            );
            b[0x68..0x6C].copy_from_slice(&item.to_le_bytes());
            b
        };
        let mem = Mem(vec![
            (obj, o),
            (0x39E_BAD6_EE30, headers),
            (0x39E_BAD0_9FC0, entries),
            (0x39E_BAD3_D740, block(1_000_689)),
            (0x39E_BAD3_D7B0, block(1_000_555)),
            (0x39E_BAD3_D820, block(1_000_610)),
        ]);
        let samples = [ParsedSample {
            key: 1_001_482,
            obj,
            blocks: vec![(1_000_689, 1, 1), (1_000_555, 1, 1), (1_000_610, 1, 1)],
        }];
        assert_eq!(probe_parsed_layout(&samples, |a, n| mem.read(a, n)), Ok(ParsedLayout::NEW));
        // The old layout reads a heap pointer where the key was: not it.
        assert_ne!(u32_at(mem.read(obj, 0x10).as_deref().unwrap_or_default(), 0x08), Some(1_001_482));
        // The looter's reader takes the same bytes to the same three blocks,
        // and only the new layout reads them at all.
        let read = |a, n| mem.read(a, n);
        let got = parsed_outputs(obj, &ParsedLayout::NEW, &read).unwrap();
        assert_eq!(
            got.iter().map(|o| (o.item, o.min, o.max)).collect::<Vec<_>>(),
            vec![(1_000_689, 1, 1), (1_000_555, 1, 1), (1_000_610, 1, 1)]
        );
        assert!(parsed_outputs(obj, &ParsedLayout::OLD, &read).is_none());
        let mut vote = LayoutVote::default();
        vote.observe(obj, |k| k == 1_001_482, &read);
        assert_eq!(vote.hits(), &[0, 1, 0]);
    }

    /// Give every synthetic record object a name at `at`: a string region,
    /// and for `**` a pointer cell between, written into fresh memory.
    fn name_records(mem: &mut Mem, samples: &[ParsedSample], names: &[&str], at: NameAt) {
        for (i, (s, name)) in samples.iter().zip(names).enumerate() {
            let str_at = 0x7000_0000 + i * 0x1000;
            let cell_at = str_at + 0x800;
            let mut text = name.as_bytes().to_vec();
            text.push(0);
            text.resize(NAME_MAX, 0x41);
            mem.0.push((str_at, text));
            let first = if at.derefs == 2 {
                mem.0.push((cell_at, (str_at as u64).to_le_bytes().to_vec()));
                cell_at
            } else {
                str_at
            };
            let obj = mem.0.iter_mut().find(|(a, _)| *a == s.obj).unwrap();
            obj.1[at.offset..at.offset + 8].copy_from_slice(&(first as u64).to_le_bytes());
        }
    }

    const SAMPLE_NAMES: [&str; 4] = ["gimmick_well_0001_parts01", "Begonia_01", "mine_rock_09", "Wheat_01"];

    fn known_sample_key(k: u32) -> bool {
        sample_records().iter().any(|(key, _, _)| *key == k)
    }

    #[test]
    fn parsed_outputs_reads_both_known_layouts() {
        for l in ParsedLayout::KNOWN {
            let (mem, samples) = synth(&l, &sample_records());
            for s in &samples {
                let got = parsed_outputs(s.obj, &l, &|a, n| mem.read(a, n)).unwrap();
                // `synth` writes min/max times the load factor; compare items
                // and that each is a whole multiple of vanilla.
                assert_eq!(got.len(), s.blocks.len());
                for (o, &(item, mn, mx)) in got.iter().zip(&s.blocks) {
                    assert_eq!(o.item, item);
                    assert!(vanilla_factor(o.min, o.max, mn, mx).is_some());
                }
            }
        }
    }

    #[test]
    fn parsed_outputs_refuses_a_bad_record_whole() {
        let l = ParsedLayout::NEW;
        let (mut mem, samples) = synth(&l, &sample_records());
        let read = |m: &Mem, a: usize| parsed_outputs(a, &l, &|x, n| m.read(x, n));
        // The wrong layout reads nothing.
        assert!(parsed_outputs(samples[1].obj, &ParsedLayout::OLD, &|a, n| mem.read(a, n)).is_none());
        // min > max in one block of three: the whole record goes.
        let obj = samples[1].obj;
        let list = obj + 0x1_0000;
        let b1 = list + 0x1000 + 0x200;
        let blk = mem.0.iter_mut().find(|(a, _)| *a == b1).unwrap();
        blk.1[l.block_min..l.block_min + 8].copy_from_slice(&9u64.to_le_bytes());
        assert!(read(&mem, obj).is_none());
        // A nonzero entry item that disagrees with its block is refused; one
        // that agrees is accepted (the zero every real record carries is
        // covered above).
        let obj = samples[0].obj;
        let list = obj + 0x1_0000;
        let entries = mem.0.iter_mut().find(|(a, _)| *a == list).unwrap();
        entries.1[8..12].copy_from_slice(&22008u32.to_le_bytes());
        assert_eq!(read(&mem, obj).map(|v| v.len()), Some(1));
        let entries = mem.0.iter_mut().find(|(a, _)| *a == list).unwrap();
        entries.1[8..12].copy_from_slice(&1u32.to_le_bytes());
        assert!(read(&mem, obj).is_none());
        // Unreadable memory is `None`, never a panic, and so is a zero stride.
        assert!(parsed_outputs(obj, &l, &|_, _| None).is_none());
        assert!(parsed_outputs(obj, &ParsedLayout { entry: 0, ..l }, &|a, n| mem.read(a, n)).is_none());
    }

    #[test]
    fn layout_vote_picks_the_layout_the_records_were_laid_out_in() {
        for l in ParsedLayout::KNOWN {
            let (mem, samples) = synth(&l, &sample_records());
            let mut vote = LayoutVote::default();
            for s in &samples {
                vote.observe(s.obj, known_sample_key, &|a, n| mem.read(a, n));
            }
            assert_eq!(vote.best(), samples.len());
            assert_eq!(vote.verdict(3), Some(l), "{vote:?}");
            // Not enough agreeing records yet: no verdict, so nothing latches.
            assert_eq!(vote.verdict(5), None);
        }
        // Keys that are not gather keys vote for nothing.
        let (mem, samples) = synth(&ParsedLayout::NEW, &sample_records());
        let mut vote = LayoutVote::default();
        for s in &samples {
            vote.observe(s.obj, |_| false, &|a, n| mem.read(a, n));
        }
        assert_eq!(vote.hits(), &[0, 0, 0]);
        assert_eq!(vote.verdict(1), None);
        // A tie is refused.
        let tie = LayoutVote { hits: [4, 4, 0] };
        assert_eq!(tie.verdict(3), None);
    }

    #[test]
    fn the_name_probe_finds_the_old_offset_under_the_old_layout() {
        let (mut mem, samples) = synth(&ParsedLayout::OLD, &sample_records());
        name_records(&mut mem, &samples, &SAMPLE_NAMES, NameAt::OLD);
        let mut vote = NameVote::default();
        for (s, name) in samples.iter().zip(SAMPLE_NAMES) {
            // The table's case need not match the collect row's.
            vote.observe(s.obj, &name.to_ascii_uppercase(), &|a, n| mem.read(a, n));
        }
        assert_eq!(vote.verdict(3), Some(NameAt::OLD));
        assert_eq!(NameAt::OLD.describe(), "**(rec+0x10)");
        assert_eq!(
            read_name_at(samples[0].obj, NameAt::OLD, &|a, n| mem.read(a, n)).as_deref(),
            Some("gimmick_well_0001_parts01")
        );
    }

    #[test]
    fn the_name_probe_finds_a_moved_name_under_the_new_layout() {
        // The key is at +0x10 now, so the old name slot holds the key and
        // reads nothing; the name sits behind +0x08 in this synthetic object.
        let (mut mem, samples) = synth(&ParsedLayout::NEW, &sample_records());
        let at = NameAt { offset: 0x08, derefs: 2 };
        name_records(&mut mem, &samples, &SAMPLE_NAMES, at);
        let read = |a, n| mem.read(a, n);
        assert!(read_name_at(samples[0].obj, NameAt::OLD, &read).is_none());
        let mut vote = NameVote::default();
        for (s, name) in samples.iter().zip(SAMPLE_NAMES) {
            vote.observe(s.obj, name, &read);
        }
        assert_eq!(vote.verdict(3), Some(at));
        assert_eq!(vote.best(), 4);
        // Two records are not enough to latch on.
        let mut two = NameVote::default();
        for (s, name) in samples.iter().zip(SAMPLE_NAMES).take(2) {
            two.observe(s.obj, name, &read);
        }
        assert_eq!(two.verdict(3), None);
        // A single indirection is found too, and a wrong name finds nothing.
        let (mut mem, samples) = synth(&ParsedLayout::NEW, &sample_records());
        let at = NameAt { offset: 0x30, derefs: 1 };
        name_records(&mut mem, &samples, &SAMPLE_NAMES, at);
        let mut vote = NameVote::default();
        let mut wrong = NameVote::default();
        for (s, name) in samples.iter().zip(SAMPLE_NAMES) {
            vote.observe(s.obj, name, &|a, n| mem.read(a, n));
            wrong.observe(s.obj, "item_basic_onehand", &|a, n| mem.read(a, n));
        }
        assert_eq!(vote.verdict(3), Some(at));
        assert_eq!(wrong.verdict(1), None);
    }

    /// The two item record shapes the probe must tell apart: `Old` is `u32
    /// key @0, **(rec+0x08)` (through 25477059), `Swapped` is
    /// `**(rec+0x00), u32 key @8` (what 26361232 looks like by analogy with
    /// the gimmick move). Every record also has a unique heap pointer at
    /// `+0x10` and a constant at `+0x18`, the kind of neighbours a real
    /// record has; with `category` the constant slot instead points straight
    /// at a second identifier, so two name places qualify.
    #[derive(Clone, Copy, PartialEq)]
    enum ItemShape {
        Old,
        Swapped,
    }

    fn synth_items(shape: ItemShape, keys: &[u32], category: bool) -> (Mem, Vec<usize>) {
        let mut mem = Mem(Vec::new());
        let mut objs = Vec::new();
        let cat_at = 0x5000_0000usize;
        let mut cat = b"Category_Material\0".to_vec();
        cat.resize(NAME_MAX, 0);
        mem.0.push((cat_at, cat));
        for (i, &key) in keys.iter().enumerate() {
            let obj = 0x1000_0000 + i * 0x100;
            let str_at = 0x2000_0000 + i * 0x100;
            let cell = 0x3000_0000 + i * 0x100;
            let name = if key == MONEY_ITEM_KEY { "Money_Copper".to_string() } else { format!("item_basic_{i:04}") };
            let mut text = name.into_bytes();
            text.push(0);
            text.resize(NAME_MAX, 0);
            mem.0.push((str_at, text));
            mem.0.push((cell, (str_at as u64).to_le_bytes().to_vec()));
            let mut b = vec![0u8; 0x40];
            let (key_at, name_at) = match shape {
                ItemShape::Old => (0, 8),
                ItemShape::Swapped => (8, 0),
            };
            b[key_at..key_at + 4].copy_from_slice(&key.to_le_bytes());
            b[name_at..name_at + 8].copy_from_slice(&(cell as u64).to_le_bytes());
            b[0x10..0x18].copy_from_slice(&((0x4000_0000 + i * 0x10) as u64).to_le_bytes());
            let tail = if category { cat_at as u64 } else { 7 };
            b[0x18..0x20].copy_from_slice(&tail.to_le_bytes());
            mem.0.push((obj, b));
            objs.push(obj);
        }
        (mem, objs)
    }

    const KNOWN_ITEMS: [u32; 5] = [22008, 1_000_689, 757_006, 710_001, 720_004];

    fn item_keys(n: usize, money: bool) -> Vec<u32> {
        let mut keys: Vec<u32> = KNOWN_ITEMS.to_vec();
        if money {
            keys.push(MONEY_ITEM_KEY);
        }
        keys.extend((0..n as u32).map(|i| 3_000_000 + i));
        keys
    }

    fn known_items() -> std::collections::HashSet<u32> {
        // One id the table does not hold, as in game: not every output item
        // has to be loaded for the vote to work.
        KNOWN_ITEMS.iter().copied().chain([999_999_999]).collect()
    }

    #[test]
    fn the_item_probe_reads_the_old_shape() {
        let (mem, objs) = synth_items(ItemShape::Old, &item_keys(40, true), false);
        let got = probe_item_layout(&objs, &known_items(), &|a, n| mem.read(a, n));
        assert_eq!(got, Ok(ItemLayout::OLD));
        assert_eq!(ItemLayout::OLD.describe(), "key +0x0, name **(rec+0x8)");
    }

    #[test]
    fn the_item_probe_reads_the_swapped_shape() {
        let (mem, objs) = synth_items(ItemShape::Swapped, &item_keys(40, false), false);
        let read = |a, n| mem.read(a, n);
        let want = ItemLayout { key: 8, name: NameAt { offset: 0, derefs: 2 } };
        assert_eq!(probe_item_layout(&objs, &known_items(), &read), Ok(want));
        // The old reading gets a pointer's low half for a key and no name.
        assert!(read_name_at(objs[0], ItemLayout::OLD.name, &read).is_none());
        let mut keys = ItemKeyVote::default();
        for &o in &objs {
            keys.observe(o, &read);
        }
        let scores = keys.scores(&known_items());
        assert_eq!(scores[0], ItemKeyScore { known: 0, unique: true });
        assert_eq!(scores[2], ItemKeyScore { known: 5, unique: true });
        assert!(!scores[1].unique);
        assert_eq!(keys.record_with_key(8, 22008), Some(objs[0]));
        assert_eq!(keys.record_with_key(6, 22008), None);
    }

    #[test]
    fn the_item_probe_does_not_latch_on_too_little() {
        let known = known_items();
        // Too few records walked.
        let (mem, objs) = synth_items(ItemShape::Swapped, &item_keys(10, false), false);
        let err = probe_item_layout(&objs, &known, &|a, n| mem.read(a, n)).unwrap_err();
        assert!(err.starts_with("no key offset"), "{err}");
        // Enough records, but not one known id among their keys.
        let keys: Vec<u32> = (0..60).map(|i| 4_000_000 + i).collect();
        let (mem, objs) = synth_items(ItemShape::Old, &keys, false);
        let err = probe_item_layout(&objs, &known, &|a, n| mem.read(a, n)).unwrap_err();
        assert!(err.contains("+0x0:0 "), "{err}");
        // Nothing readable at all: an error, never a panic.
        assert!(probe_item_layout(&objs, &known, &|_, _| None).is_err());
        assert!(probe_item_layout(&[], &known, &|_, _| None).is_err());
    }

    #[test]
    fn a_duplicated_key_offset_is_not_a_key() {
        let mut keys = item_keys(40, false);
        keys.push(22008);
        let (mem, objs) = synth_items(ItemShape::Old, &keys, false);
        let err = probe_item_layout(&objs, &known_items(), &|a, n| mem.read(a, n)).unwrap_err();
        assert!(err.contains("+0x0:5(dup)"), "{err}");
    }

    #[test]
    fn the_money_record_settles_two_name_places() {
        // With a second identifier behind `*(rec+0x18)` in every record, two
        // places read a name from all of them: a tie, refused ...
        let (mem, objs) = synth_items(ItemShape::Swapped, &item_keys(40, false), true);
        let err = probe_item_layout(&objs, &known_items(), &|a, n| mem.read(a, n)).unwrap_err();
        assert!(err.starts_with("no name place"), "{err}");
        // ... until the money record is loaded and names one of them.
        let (mem, objs) = synth_items(ItemShape::Swapped, &item_keys(40, true), true);
        let got = probe_item_layout(&objs, &known_items(), &|a, n| mem.read(a, n));
        assert_eq!(got, Ok(ItemLayout { key: 8, name: NameAt { offset: 0, derefs: 2 } }));
    }

    #[test]
    fn a_record_name_is_probed_without_a_known_name() {
        let (mem, objs) = synth_items(ItemShape::Swapped, &item_keys(40, false), false);
        let read = |a, n| mem.read(a, n);
        let at = NameAt { offset: 0, derefs: 2 };
        assert_eq!(probe_record_name(&objs, 8, &read), Ok((at, Vec::new())));
        // Two places reading a name from every record: the lower one wins,
        // and the other is reported as tied.
        let (mem, objs) = synth_items(ItemShape::Swapped, &item_keys(40, false), true);
        let read = |a, n| mem.read(a, n);
        let got = probe_record_name(&objs, 8, &read);
        assert_eq!(got, Ok((at, vec![NameAt { offset: 0x18, derefs: 1 }])));
        // Too few records, or none readable: an error, never a panic.
        let few = objs.get(..5).unwrap_or(&[]);
        assert!(probe_record_name(few, 8, &read).is_err());
        assert!(probe_record_name(&objs, 8, &|_, _| None).is_err());
        assert!(probe_record_name(&[], 8, &read).is_err());
    }

    #[test]
    fn an_item_key_may_not_overlap_its_name_pointer() {
        let n = |offset| NameAt { offset, derefs: 2 };
        assert!(ItemLayout::OLD.consistent());
        assert!(ItemLayout { key: 8, name: n(0) }.consistent());
        assert!(!ItemLayout { key: 8, name: n(8) }.consistent());
        assert!(!ItemLayout { key: 0xC, name: n(8) }.consistent());
        assert!(ItemLayout { key: 4, name: n(8) }.consistent());
        assert!(ItemLayout { key: 0x10, name: n(8) }.consistent());
        assert!(is_identifier("Money_Copper") && is_identifier("abc"));
        assert!(!is_identifier("ab") && !is_identifier("UI/Icon/x") && !is_identifier("a b c"));
    }
}

#[cfg(test)]
mod range_tests {
    use super::*;

    #[test]
    fn refusal_never_inverts_a_range() {
        for (old, new) in [(2, 10), (10, 2)] {
            for limit in 0..=2 {
                let edit = |offset| Edit { offset, old, new };
                let mut values = [old; 2];
                let mut calls = 0;
                let count = write_range(edit(0), edit(1), |e| {
                    calls += 1;
                    if calls > limit { return false; }
                    values[e.offset] = e.new;
                    assert!(values[0] <= values[1]);
                    true
                });
                assert_eq!(count, limit);
                assert_eq!(calls, (limit + 1).min(2));
            }
        }
    }
}
