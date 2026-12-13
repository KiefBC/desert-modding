//! `retarget census`: the static-info access chain, measured over the whole image.
//!
//! The gatherer and dispatch reach every static-info table through one
//! compiler template (`crates/desert-core/src/gimmick.rs`, module docs). On
//! build 26949954 every table is loaded lazily, one record at a time, and the
//! chain is:
//!
//! ```text
//! caller     mov rcx,[rip+slot]; call getter            the table's manager (one vote per pair)
//! getter     mov [rsp+8],rbx; mov [rsp+0x18],rbp; mov [rsp+0x20],rsi; push rdi; sub rsp,0x30
//!            mov ebp,edx; mov rsi,rcx; cmp edx,[rcx+0x20]   record count
//!            lea rdi,[rbp*2]; add rdi,rbp; shl rdi,4; add rdi,[rsi+0x18]   entries, 48 bytes
//!            cmp qword [rdi+0x20],0                     parsed object at entry+0x20
//!            ... E8 accessor (+0xC0..+0xCB)             only when not loaded
//! accessor   push/spill prologue, entry lookup, then 0x66..0x71 in, the HEAD:
//!            mov r9,[r9]; lea|mov r8,<name>; mov rdx,[r14+0x10]
//!            lea rcx,[rbp+0x50]; E8 file-load           the TAIL: reads entry.size bytes
//!            ... the stream object filled rbp-relative (buffer, size, cursor = 0)
//!            lea r9,[rbp-0x30]; movzx r8d,r15w; mov rdx,rsi; mov rcx,r14; E8 loader
//! loader     the record loader, hooked for gimmickinfo
//! ```
//!
//! A game update changes the codegen around all of it, and the plugin's
//! patterns are only as good as the census they were written from. This is
//! that census, re-measured in seconds: every getter (its register moves, the
//! manager layout its body indexes, how far its call is from its start, the
//! slot its callers vote for), every accessor (head encoding, offset into its
//! function, tail), every loader call (shape, distance from the head, the
//! prologue at its target), every stream fill, one slot per table name, and
//! the names against `static-info-names.txt`.
//!
//! History, for reading old findings notes: on 26636972 the getter loaded the
//! slot itself (`mov rcx,[rip+slot]; cmp r8d,[rcx+0x28]`, 159 getters, often
//! inlined), the manager kept 24-byte entries at `+0x20` with the count at
//! `+0x28`, the head was `xor r9d,r9d; lea|mov r8,name; mov rdx,[rcx+8]` with
//! the tail `lea rcx,[rbp+0x40]`, 151 accessors, a 15-byte loader prologue and
//! a whole-table stream whose cursor was the entry's file offset. Through
//! 26480954 there was no getter: the slot load `mov rbx,[rip+slot]; cmp
//! r32,[rbx+8]` sat 0x33/0x3B bytes before an accessor HEAD inside a larger
//! function, the head ended `mov rdx,[rbx+0x10]`, the tail was `lea
//! rcx,[rsp+d8]` (through 25477059) or `lea rcx,[r11+0x10]` (26345091 on), the
//! fill was rsp-relative, the loader prologue 12 bytes, and the manager kept
//! its count at +0x08, an offsets table at +0x28 and an object-pointer array
//! at +0x58. 149 accessors through 25477059, 154 on 26345091..26480954.
//!
//! **The constants below mirror `crates/desert-core/src/gimmick.rs`** (the
//! accessor heads, the getter and caller patterns, `LOADER_PROLOGUE`,
//! `LOADER_PREFIX`, the loader-call grammar, `parse_getter_entries` and
//! `parse_stream_fill`) and `crates/desert-core/src/manager.rs`.
//! `crates/tools/` does not depend on `desert-core`, deliberately; the
//! plugin-side real-exe test (`crates/desert-core/tests/gimmick_real.rs`)
//! asserts the same numbers this measures, so a drift between the two shows up
//! as one of them failing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};

use desert_tools::pattern::Pattern;

use crate::{hex_bytes, Exe};

/// The two lazy accessor heads: `mov r9,[r9]`, the table name into `r8`
/// (`lea` the string, or `mov` a cell holding its VA), then `mov
/// rdx,[r14+0x10]`. 14 bytes each; what follows is the tail. The bool is
/// "indirect": the operand is a pointer cell, not the string. The
/// whole-table copies now share the head. Filter their known tail separately.
pub const HEADS: [(&str, &str, bool); 2] = [
    ("lea r8", "4D 8B 09 4C 8D 05 ?? ?? ?? ?? 49 8B 56 10", false),
    ("mov r8", "4D 8B 09 4C 8B 05 ?? ?? ?? ?? 49 8B 56 10", true),
];
pub const A_HEAD_LEN: usize = 14;
const A_DISP_AT: usize = 6;
const A_RIP_AT: usize = 10;
/// How far past a getter's call target the accessor head may sit (0x68 to
/// 0xA6 on 27311695).
pub const HEAD_REACH: u32 = 0xB0;
/// The getter's prologue and bounds check (`gimmick::GETTER_PATTERN`), the
/// two register moves wildcarded.
pub const GETTER_PATTERN: &str = "48 89 5C 24 08 48 89 6C 24 18 48 89 74 24 20 57 48 83 EC 30 8B ?? 48 8B ?? 3B 51 20";
pub const GETTER_LEN: usize = 28;
/// The record count's displacement the getter pattern compares against.
pub const GETTER_COUNT: u8 = 0x20;
/// How far past the getter's start its call to the accessor is looked for.
pub const CALL_WINDOW: usize = 0x100;
/// A caller handing a getter its manager (`gimmick::CALL_PATTERN`).
pub const CALL_PATTERN: &str = "48 8B 0D ?? ?? ?? ?? E8 ?? ?? ?? ??";
/// Fewest unanimous votes a slot is accepted on (`gimmick::MIN_SLOT_VOTES`).
pub const MIN_SLOT_VOTES: usize = 2;
/// The record loader's first 12 bytes (`gimmick::LOADER_PROLOGUE`): `mov
/// [rsp+0x10],rbx; mov [rsp+0x18],rbp; push rsi; push rdi`.
pub const LOADER_PROLOGUE: [u8; 12] = [0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x6C, 0x24, 0x18, 0x56, 0x57];
/// What every loader opens with (`gimmick::LOADER_PREFIX`), `mov [rsp+0x10],rbx`.
pub const LOADER_PREFIX: [u8; 5] = [0x48, 0x89, 0x5C, 0x24, 0x10];

const R64: [&str; 16] = ["rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15"];
const R32: [&str; 16] = ["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "r8d", "r9d", "r10d", "r11d", "r12d", "r13d", "r14d", "r15d"];
const R16: [&str; 16] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "r8w", "r9w", "r10w", "r11w", "r12w", "r13w", "r14w", "r15w"];
const R8: [&str; 16] = ["al", "cl", "dl", "bl", "spl", "bpl", "sil", "dil", "r8b", "r9b", "r10b", "r11b", "r12b", "r13b", "r14b", "r15b"];

fn reg(names: &'static [&'static str; 16], n: u8) -> &'static str {
    names[(n & 15) as usize]
}

/// The manager layout a getter's body indexes: the record count's
/// displacement (from the getter pattern's `cmp edx,[rcx+d8]`), the entries
/// pointer's (`add r64,[m+d8]`), the entry stride and the parsed object's
/// offset in an entry (`cmp qword [r+d8],0`). 138 getters on 26949954 read
/// 48-byte entries at `+0x18` with the object at `+0x20`; `AIEventTableInfo`
/// reads 56 with the object at `+0x28`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManagerLayout {
    pub count: u8,
    pub entries: Option<u8>,
    pub stride: Option<u32>,
    pub object: Option<u8>,
}

impl ManagerLayout {
    pub fn label(&self) -> String {
        let o = |v: Option<u8>| v.map(|x| format!("+{x:#x}")).unwrap_or_else(|| "?".into());
        format!(
            "count +{:#x}, entries {}, stride {}, object {}",
            self.count,
            o(self.entries),
            self.stride.map(|s| s.to_string()).unwrap_or_else(|| "?".into()),
            o(self.object)
        )
    }
}

fn modrm_rm(rex: u8, m: u8) -> u8 {
    ((rex & 1) << 3) | (m & 7)
}

fn modrm_reg(rex: u8, m: u8) -> u8 {
    (((rex >> 2) & 1) << 3) | ((m >> 3) & 7)
}

/// The entries load, stride and object offset in a getter body (the bytes
/// from the end of the getter pattern to its call), the same reading as
/// `gimmick::parse_getter_entries`: the first `add r64,[b+d8]` (mod 01, no
/// SIB) names the entry register and the entries offset; the stride is the
/// `imm8` of an `imul r,x,imm8` before it, or 48 for a `shl r,4` that a
/// `lea r,[x*2]` / `lea r,[x+x*2]` precedes; the object is the first `cmp
/// qword [r+d8],0` after it. Fields that do not parse are `None`.
pub fn parse_manager(body: &[u8], count: u8) -> ManagerLayout {
    let at = |i: usize| body.get(i..).unwrap_or_default();
    let add = (0..body.len()).find_map(|i| match at(i) {
        [rex @ 0x48..=0x4F, 0x03, m, d, ..] if m >> 6 == 1 && m & 7 != 4 => Some((i, modrm_reg(*rex, *m), *d)),
        _ => None,
    });
    let Some((pos, r, entries)) = add else { return ManagerLayout { count, entries: None, stride: None, object: None } };
    let imul = (0..pos).find_map(|i| match at(i) {
        [rex @ 0x48..=0x4F, 0x6B, m, imm, ..] if m >> 6 == 3 && modrm_reg(*rex, *m) == r => Some(u32::from(*imm)),
        _ => None,
    });
    let shl4 = (0..pos).find(|&i| {
        matches!(at(i), [rex @ 0x48..=0x4F, 0xC1, m, 0x04, ..] if m >> 6 == 3 && (m >> 3) & 7 == 4 && modrm_rm(*rex, *m) == r)
    });
    let lea2 = |end: usize| {
        (0..end).any(|i| {
            matches!(at(i), [rex @ 0x48..=0x4F, 0x8D, m, sib, ..]
                if m & 7 == 4 && m >> 6 == 0 && sib >> 6 == 1 && modrm_reg(*rex, *m) == r)
        })
    };
    let stride = match (imul, shl4) {
        (Some(s), None) => Some(s),
        (None, Some(s)) if lea2(s) => Some(48),
        _ => None,
    };
    let object = (pos..body.len()).find_map(|i| match at(i) {
        [rex @ 0x48..=0x4F, 0x83, m, d, 0x00, ..] if m >> 6 == 1 && (m >> 3) & 7 == 7 && m & 7 != 4 && modrm_rm(*rex, *m) == r => {
            Some(*d)
        }
        _ => None,
    });
    ManagerLayout { count, entries: Some(entries), stride, object }
}

#[derive(Debug, Clone)]
pub struct Getter {
    /// The getter function, the getter pattern's hit.
    pub at: u32,
    /// The two register moves the pattern wildcards, e.g. `mov ebp,edx; mov rsi,rcx`.
    pub regs: String,
    pub manager: ManagerLayout,
    /// The `E8` that reaches the accessor.
    pub call_at: u32,
    /// The accessor function the call lands on.
    pub target: u32,
    /// Index into `Census::sites`.
    pub site: usize,
    /// `slot -> callers loading it`, over the caller pairs whose call lands here.
    pub votes: BTreeMap<u32, usize>,
}

impl Getter {
    pub fn call_dist(&self) -> u32 {
        self.call_at - self.at
    }

    /// The slot the callers agree on: unanimous, at least `MIN_SLOT_VOTES`.
    pub fn slot(&self) -> Option<u32> {
        match self.votes.iter().collect::<Vec<_>>().as_slice() {
            [(s, n)] if **n >= MIN_SLOT_VOTES => Some(**s),
            _ => None,
        }
    }

    pub fn vote_count(&self) -> usize {
        self.votes.values().sum()
    }
}

/// `mov ebp,edx; mov rsi,rcx` for the getter pattern's two wildcarded ModRMs.
fn getter_regs(b: &[u8]) -> String {
    match (b.get(21), b.get(24)) {
        (Some(&m1), Some(&m2)) if m1 >> 6 == 3 && m2 >> 6 == 3 => format!(
            "mov {},{}; mov {},{}",
            reg(&R32, (m1 >> 3) & 7),
            reg(&R32, m1 & 7),
            reg(&R64, (m2 >> 3) & 7),
            reg(&R64, m2 & 7)
        ),
        _ => "?".into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tail {
    /// `lea rcx,[rbp+d8]`, the frame-pointer codegen since 26636972.
    RbpDisp8(i8),
    /// Anything else, with its first bytes: the early warning.
    Other(String),
}

impl Tail {
    pub fn label(&self) -> String {
        match self {
            Tail::RbpDisp8(d) => format!("lea rcx,[rbp{}]", signed(*d)),
            Tail::Other(b) => format!("other: {b}"),
        }
    }

    pub fn class(&self) -> &'static str {
        match self {
            Tail::RbpDisp8(_) => "lea rcx,[rbp+d8]",
            Tail::Other(_) => "other",
        }
    }
}

fn signed(d: i8) -> String {
    if d < 0 {
        format!("-{:#x}", -i16::from(d))
    } else {
        format!("+{d:#x}")
    }
}

/// The tail after a head, and the offset of the accessor's own `E8` from the
/// head start, when the tail is the known shape.
pub fn parse_tail(after_head: &[u8]) -> (Tail, Option<usize>) {
    match after_head {
        [0x48, 0x8D, 0x4D, d, 0xE8, ..] => (Tail::RbpDisp8(*d as i8), Some(A_HEAD_LEN + 4)),
        other => (Tail::Other(hex_bytes(&other[..other.len().min(6)])), None),
    }
}

/// The optional index load into `r8d` before the loader call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IndexLoad {
    /// Nothing: `r8d` already holds the index.
    None,
    /// `44|45 0F B7 C0+r`: `movzx r8d,r16`.
    Movzx16(&'static str),
    /// `44|45 0F B6 C0+r`: `movzx r8d,r8`.
    Movzx8(&'static str),
    /// `44|45 8B C0+r`: `mov r8d,r32`, the tables indexed by a full `u32`.
    Mov(&'static str),
}

/// The shape of one loader call: the index load and the two argument moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shape {
    pub index: IndexLoad,
    /// The source of `mov rdx,r64` (the status pointer).
    pub rdx: &'static str,
    /// The source of `mov rcx,r64` (the manager).
    pub rcx: &'static str,
}

impl Shape {
    pub fn label(self) -> String {
        let idx = match self.index {
            IndexLoad::None => "no index load".to_string(),
            IndexLoad::Movzx16(r) | IndexLoad::Movzx8(r) => format!("movzx r8d,{r}"),
            IndexLoad::Mov(r) => format!("mov r8d,{r}"),
        };
        format!("{idx}; mov rdx,{}; mov rcx,{}", self.rdx, self.rcx)
    }
}

/// `mov <dst>,r64` in either encoding (`8B` dst<-src or `89` src->dst), for
/// a legacy destination register `dst`: the source register.
fn mov_to(b: &[u8], dst: u8) -> Option<(u8, &[u8])> {
    match b {
        [rex @ (0x48 | 0x49), 0x8B, m, r @ ..] if m & 0xF8 == 0xC0 | dst << 3 => Some(((rex & 1) << 3 | m & 7, r)),
        [rex @ (0x48 | 0x4C), 0x89, m, r @ ..] if m & 0xC7 == 0xC0 | dst => Some((((rex >> 2) & 1) << 3 | (m >> 3) & 7, r)),
        _ => None,
    }
}

/// A parsed loader call: its shape, the `lea r9` displacement (the stream
/// object's start) and where the `E8` is from the grammar start. The same
/// grammar as `gimmick::parse_loader_call`:
///
/// ```text
/// 4C 8D 4D d8                                lea r9,[rbp+d8]
/// [44|45 0F B7 C0+r | 0F B6 C0+r | 8B C0+r]  optional index load into r8d
/// 48 8B D0+r | 48 89 C2+8r                   mov rdx,r64
/// 48 8B C8+r | 48 89 C1+8r                   mov rcx,r64
/// E8                                         call
/// ```
pub fn parse_loader_call(b: &[u8]) -> Option<(Shape, i8, usize)> {
    let [0x4C, 0x8D, 0x4D, d, rest @ ..] = b else { return None };
    let (index, rest) = match rest {
        [rex @ (0x44 | 0x45), 0x0F, 0xB7, m, r @ ..] if m & 0xF8 == 0xC0 => (IndexLoad::Movzx16(reg(&R16, (rex & 1) << 3 | m & 7)), r),
        [rex @ (0x44 | 0x45), 0x0F, 0xB6, m, r @ ..] if m & 0xF8 == 0xC0 => (IndexLoad::Movzx8(reg(&R8, (rex & 1) << 3 | m & 7)), r),
        [rex @ (0x44 | 0x45), 0x8B, m, r @ ..] if m & 0xF8 == 0xC0 => (IndexLoad::Mov(reg(&R32, (rex & 1) << 3 | m & 7)), r),
        _ => (IndexLoad::None, rest),
    };
    let (rdx, rest) = mov_to(rest, 2)?;
    let (rcx, rest) = mov_to(rest, 1)?;
    if rest.len() < 5 || rest[0] != 0xE8 {
        return None;
    }
    Some((Shape { index, rdx: reg(&R64, rdx), rcx: reg(&R64, rcx) }, *d as i8, b.len() - rest.len()))
}

/// Where the loader's stream object keeps the buffer pointer, its size and
/// the cursor (`gimmick::StreamLayout`): offsets from the object's start,
/// which is the loader call's `lea r9,[rbp+d8]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct StreamLayout {
    pub buf: u32,
    pub size: u32,
    pub cursor: u32,
}

impl StreamLayout {
    pub fn label(&self) -> String {
        format!("buffer +{:#x} size +{:#x} cursor +{:#x}", self.buf, self.size, self.cursor)
    }
}

/// What the cursor is stored from (`gimmick::CursorFill`): a dword loaded off
/// the entry (the record's file offset in a whole-table buffer, through
/// 26636972), or a register (0 in a one-record buffer, 26949954).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CursorFill {
    FileOffset,
    Register,
}

impl CursorFill {
    pub fn label(self) -> &'static str {
        match self {
            CursorFill::FileOffset => "cursor loaded from the entry (whole table)",
            CursorFill::Register => "cursor from a register (one record)",
        }
    }
}

/// `gimmick::StreamFill`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct StreamFill {
    pub layout: StreamLayout,
    pub cursor: CursorFill,
}

/// `mov rax,[base]`: `48`/`49`, `8B`, ModRM mod 00 reg rax, no SIB or RIP.
/// The same decode as `gimmick.rs`'s `holder_load`.
fn holder_load(b: &[u8]) -> Option<((u8, u8), usize)> {
    match b {
        [rex @ (0x48 | 0x49), 0x8B, m, ..] if m & 0xF8 == 0x00 && !matches!(m & 7, 4 | 5) => Some(((rex & 1, m & 7), 3)),
        _ => None,
    }
}

/// `mov eax,[base+d8]` or `mov eax,[base+index+d8]` with an optional REX
/// without W. The same decode as `gimmick.rs`'s `dword_load`.
fn dword_load(b: &[u8]) -> Option<((u8, u8), u8, usize)> {
    let (rex, rest) = match b {
        [r @ 0x40..=0x47, rest @ ..] => (*r, rest),
        _ => (0, b),
    };
    let pre = b.len() - rest.len();
    match rest {
        [0x8B, 0x44, sib, d, ..] => Some(((rex & 1, sib & 7), *d, pre + 4)),
        [0x8B, m, d, ..] if m & 0xC0 == 0x40 && m & 0x38 == 0 && m & 7 != 4 => Some(((rex & 1, m & 7), *d, pre + 3)),
        _ => None,
    }
}

/// `mov [rbp+d8],rax` when `wide`, else `mov [rbp+d8],eax`: its disp8.
fn rbp_store(b: &[u8], wide: bool) -> Option<i8> {
    match (wide, b) {
        (true, [0x48, 0x89, 0x45, d, ..]) | (false, [0x89, 0x45, d, ..]) => Some(*d as i8),
        _ => None,
    }
}

/// `mov [rbp+d8],r32` for any register: its disp8.
fn rbp_dword_store(b: &[u8]) -> Option<i8> {
    match b {
        [0x40..=0x47, 0x89, m, d, ..] | [0x89, m, d, ..] if m & 0xC7 == 0x45 => Some(*d as i8),
        _ => None,
    }
}

/// The stream layout an accessor's fill sequence encodes, from the bytes
/// between its file-load call and the loader call, relative to the loader
/// call's `lea r9,[rbp+d8]` displacement: the buffer is the only qword stored
/// from `[holder]`, the size the dword from `[holder+0xC]`, the cursor the
/// one other dword field stored into, loaded off the entry
/// ([`CursorFill::FileOffset`]) or from a register ([`CursorFill::Register`]).
/// **Mirrors `gimmick::parse_stream_fill` in `crates/desert-core/src/gimmick.rs`**;
/// the plugin-side census in `crates/desert-core/tests/gimmick_real.rs`
/// asserts the same answer. Through 26480954 the stores were `[rsp+d8]`.
pub fn parse_stream_fill(code: &[u8], r9_disp: i8) -> Option<StreamFill> {
    let field = |d: i8| (d >= r9_disp).then(|| (i16::from(d) - i16::from(r9_disp)) as u32);
    let tail = |i: usize| code.get(i..).unwrap_or_default();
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
    // Pairs keyed by store position: a disp8 of 0x40..0x47 before a load
    // decodes as a REX too, and the later start wins.
    let mut pairs: Vec<(usize, (u8, u8), u8, i8)> = Vec::new();
    for i in 0..code.len() {
        let Some((reg, disp, n)) = dword_load(tail(i)) else { continue };
        let Some(d) = rbp_store(tail(i + n), false) else { continue };
        match pairs.last_mut() {
            Some(last) if last.0 == i + n => *last = (i + n, reg, disp, d),
            _ => pairs.push((i + n, reg, disp, d)),
        }
    }
    let sizes: Vec<i8> = pairs.iter().filter(|&&(_, reg, disp, _)| reg == holder && disp == 0x0C).map(|p| p.3).collect();
    let [size_d] = sizes.as_slice() else { return None };
    let size_f = field(*size_d)?;
    let mut others: Vec<u32> = Vec::new();
    for i in 0..code.len() {
        // `89 /r` right after a REX.W byte is the tail of a qword store.
        if i > 0 && matches!(code.get(i - 1), Some(0x48..=0x4F)) && code.get(i) == Some(&0x89) {
            continue;
        }
        let Some(d) = rbp_dword_store(tail(i)) else { continue };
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

/// Lower case with a trailing `info` removed: the key under which a table
/// name an accessor passes (`gimmickinfo`, `Skill`, `FactionNode`,
/// `statchangeInfo`) and the class name in `static-info-names.txt`
/// (`GimmickInfo`, `SkillInfo`, `FactionNodeInfo`, `StatChangeInfo`) are the
/// same name.
pub fn name_key(s: &str) -> String {
    let l = s.to_ascii_lowercase();
    l.strip_suffix("info").unwrap_or(&l).to_string()
}

/// The first bytes of a loader target, as a census key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoaderPrologue {
    /// `E9 rel32`: an incremental-link style jump, not the loader body.
    Jmp,
    /// The first `LOADER_PROLOGUE.len()` bytes.
    Bytes(String),
}

impl LoaderPrologue {
    pub fn label(&self) -> String {
        match self {
            LoaderPrologue::Jmp => "E9 jmp".into(),
            LoaderPrologue::Bytes(b) => b.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoaderCall {
    /// Where the grammar starts (`lea r9,[rbp+d8]`).
    pub at: u32,
    pub shape: Shape,
    /// The `lea r9` displacement: the stream object's start.
    pub r9_disp: i8,
    /// The `E8`.
    pub call_at: u32,
    pub target: u32,
    pub prologue: LoaderPrologue,
    /// The target opens with `LOADER_PREFIX` (a loader at all).
    pub prefix_ok: bool,
    /// The target opens with `LOADER_PROLOGUE` (the one the hook steals).
    pub prologue_ok: bool,
}

#[derive(Debug, Clone)]
pub struct Site {
    pub head: usize,
    pub at: u32,
    /// The accessor function: the getters' call target, else the exception
    /// directory's start.
    pub fn_start: Option<u32>,
    /// `true` when `fn_start` came from a getter's call.
    pub fn_from_getter: bool,
    pub tail: Tail,
    /// The accessor's own `E8` (the file-load call), right after the tail.
    pub call_at: Option<u32>,
    /// Indices into `Census::getters` of the getters calling this accessor.
    pub getters: Vec<usize>,
    /// The settled slots of those getters.
    pub slots: BTreeSet<u32>,
    /// Votes cast for those getters' slots.
    pub votes: usize,
    pub loader: Option<LoaderCall>,
    /// What the fill sequence before the loader call encodes, when there is a
    /// loader call and its fill parses.
    pub stream: Option<StreamFill>,
    pub name: Option<String>,
    pub known: bool,
}

impl Site {
    /// Head offset into the accessor function.
    pub fn head_offset(&self) -> Option<u32> {
        Some(self.at - self.fn_start.filter(|&s| s <= self.at)?)
    }

    /// Loader-call grammar start minus the head.
    pub fn loader_head_dist(&self) -> Option<u32> {
        Some(self.loader.as_ref()?.at - self.at)
    }

    /// Loader-call grammar start minus the accessor's call: the distance
    /// `B_WINDOW` has to cover when the search starts at the call.
    pub fn loader_dist(&self) -> Option<u32> {
        Some(self.loader.as_ref()?.at - self.call_at?)
    }

    /// The one slot this accessor's getters settled on.
    pub fn slot(&self) -> Option<u32> {
        match self.slots.len() {
            1 => self.slots.first().copied(),
            _ => None,
        }
    }
}

pub struct Census {
    pub getters: Vec<Getter>,
    /// Getter-pattern hits whose call reaches no accessor head.
    pub lookalikes: usize,
    /// `CALL_PATTERN` hits, voting or not.
    pub calls: usize,
    pub sites: Vec<Site>,
    pub b_window: usize,
    /// Names in the list file.
    pub names_total: usize,
    /// Names in the list file that no accessor site passes.
    pub names_unseen: Vec<String>,
}

fn count_by<K: Ord, I: IntoIterator<Item = K>>(it: I) -> BTreeMap<K, usize> {
    let mut m = BTreeMap::new();
    for k in it {
        *m.entry(k).or_insert(0) += 1;
    }
    m
}

impl Census {
    pub fn head_counts(&self) -> [usize; 2] {
        let mut c = [0; 2];
        for s in &self.sites {
            c[s.head] += 1;
        }
        c
    }

    pub fn tails(&self) -> BTreeMap<&'static str, usize> {
        count_by(self.sites.iter().map(|s| s.tail.class()))
    }

    pub fn rejected_tails(&self) -> Vec<&Site> {
        self.sites.iter().filter(|s| matches!(s.tail, Tail::Other(_))).collect()
    }

    /// Head offset into the accessor function, as `(offset, sites)`.
    pub fn head_offsets(&self) -> BTreeMap<u32, usize> {
        count_by(self.sites.iter().filter_map(Site::head_offset))
    }

    /// Accessors whose function start came from a getter's call.
    pub fn fns_from_getters(&self) -> usize {
        self.sites.iter().filter(|s| s.fn_from_getter).count()
    }

    /// Getters per register-move variant.
    pub fn getter_regs(&self) -> BTreeMap<String, usize> {
        count_by(self.getters.iter().map(|g| g.regs.clone()))
    }

    /// Getter start to the accessor call, as `(distance, getters)`.
    pub fn getter_call_dists(&self) -> BTreeMap<u32, usize> {
        count_by(self.getters.iter().map(Getter::call_dist))
    }

    /// The manager layouts the getter bodies use.
    pub fn manager_layouts(&self) -> BTreeMap<ManagerLayout, usize> {
        count_by(self.getters.iter().map(|g| g.manager))
    }

    /// The `(count, entries)` displacements the getters use: one pair on a
    /// sane build, whatever the entry stride.
    pub fn manager_heads(&self) -> BTreeMap<(u8, Option<u8>), usize> {
        count_by(self.getters.iter().map(|g| (g.manager.count, g.manager.entries)))
    }

    /// Tables whose getters use a layout other than the most common one.
    pub fn manager_outliers(&self) -> BTreeMap<ManagerLayout, BTreeSet<&str>> {
        let common = self.manager_layouts().into_iter().max_by_key(|&(_, n)| n).map(|(m, _)| m);
        let mut m: BTreeMap<ManagerLayout, BTreeSet<&str>> = BTreeMap::new();
        for g in self.getters.iter().filter(|g| Some(g.manager) != common) {
            let name = self.sites.get(g.site).and_then(|s| s.name.as_deref()).unwrap_or("?");
            m.entry(g.manager).or_default().insert(name);
        }
        m
    }

    /// Getters per accessor, as `(getters, accessors)`.
    pub fn getters_per_site(&self) -> BTreeMap<usize, usize> {
        count_by(self.sites.iter().map(|s| s.getters.len()))
    }

    pub fn sites_without_getter(&self) -> Vec<&Site> {
        self.sites.iter().filter(|s| s.getters.is_empty()).collect()
    }

    /// Accessors with a getter but no settled slot: too few votes, or votes
    /// for more than one slot.
    pub fn sites_without_slot(&self) -> Vec<&Site> {
        self.sites.iter().filter(|s| !s.getters.is_empty() && s.slots.is_empty()).collect()
    }

    /// Getters whose callers vote for more than one slot.
    pub fn split_votes(&self) -> Vec<&Getter> {
        self.getters.iter().filter(|g| g.votes.len() > 1).collect()
    }

    /// Votes per getter, bucketed `0`, `1`, `2-9`, `10-99`, `100-999`, `1000+`.
    pub fn vote_buckets(&self) -> BTreeMap<usize, usize> {
        count_by(self.getters.iter().map(|g| match g.vote_count() {
            0 => 0,
            1 => 1,
            2..=9 => 2,
            10..=99 => 10,
            100..=999 => 100,
            _ => 1000,
        }))
    }

    /// Accessors whose getters settled on more than one slot.
    pub fn slot_disagreements(&self) -> Vec<&Site> {
        self.sites.iter().filter(|s| s.slots.len() > 1).collect()
    }

    /// Table name to the slots its accessors' getters settled on.
    pub fn slots_by_name(&self) -> BTreeMap<&str, BTreeSet<u32>> {
        let mut m: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
        for s in &self.sites {
            if let Some(n) = s.name.as_deref() {
                m.entry(n).or_default().extend(s.slots.iter().copied());
            }
        }
        m
    }

    /// Names passed by more than one accessor, or whose accessors' getters
    /// settled on more than one slot.
    pub fn names_without_one_slot(&self) -> Vec<(&str, usize)> {
        self.slots_by_name().into_iter().filter(|(_, s)| s.len() > 1).map(|(n, s)| (n, s.len())).collect()
    }

    pub fn distinct_slots(&self) -> usize {
        self.getters.iter().filter_map(Getter::slot).collect::<BTreeSet<_>>().len()
    }

    pub fn loader_shapes(&self) -> BTreeMap<String, usize> {
        count_by(self.sites.iter().filter_map(|s| s.loader.as_ref()).map(|l| l.shape.label()))
    }

    pub fn loaders_found(&self) -> usize {
        self.sites.iter().filter(|s| s.loader.is_some()).count()
    }

    pub fn loaders_with_prefix(&self) -> usize {
        self.sites.iter().filter(|s| s.loader.as_ref().is_some_and(|l| l.prefix_ok)).count()
    }

    pub fn loaders_with_prologue(&self) -> usize {
        self.sites.iter().filter(|s| s.loader.as_ref().is_some_and(|l| l.prologue_ok)).count()
    }

    /// Distinct loader-target prologues, as `(prologue, sites)`.
    pub fn loader_prologues(&self) -> BTreeMap<LoaderPrologue, usize> {
        count_by(self.sites.iter().filter_map(|s| s.loader.as_ref()).map(|l| l.prologue.clone()))
    }

    /// Loader-call distance from the head, as `(distance, sites)`.
    pub fn loader_head_dist_hist(&self) -> BTreeMap<u32, usize> {
        count_by(self.sites.iter().filter_map(Site::loader_head_dist))
    }

    /// Min and max of the loader-call distance from the accessor's call.
    pub fn loader_dist_range(&self) -> Option<(u32, u32)> {
        let d: Vec<u32> = self.sites.iter().filter_map(|s| s.loader_dist()).collect();
        Some((*d.iter().min()?, *d.iter().max()?))
    }

    pub fn loader_dist_hist(&self) -> BTreeMap<u32, usize> {
        count_by(self.sites.iter().filter_map(Site::loader_dist))
    }

    /// The `B_WINDOW` the plugin should use: the largest distance from the
    /// accessor's call rounded up to 0x10, plus 0x40 of slack, as `gimmick.rs`
    /// documents it.
    pub fn suggested_b_window(&self) -> Option<usize> {
        let (_, max) = self.loader_dist_range()?;
        Some((max as usize).div_ceil(0x10) * 0x10 + 0x40)
    }

    pub fn names_seen(&self) -> BTreeSet<&str> {
        self.sites.iter().filter_map(|s| s.name.as_deref()).collect()
    }

    pub fn unknown_names(&self) -> Vec<&Site> {
        self.sites.iter().filter(|s| !s.known).collect()
    }

    /// Sites per parsed stream fill.
    pub fn stream_hist(&self) -> BTreeMap<StreamFill, usize> {
        count_by(self.sites.iter().filter_map(|s| s.stream))
    }

    /// Sites with a loader call whose stream fill does not parse.
    pub fn streams_unparsed(&self) -> Vec<&Site> {
        self.sites.iter().filter(|s| s.loader.is_some() && s.stream.is_none()).collect()
    }

    /// `stream fill: buffer +0x20 size +0x28 cursor +0x2c, cursor from a
    /// register (one record) at 137 of 139 sites`, with every other fill and
    /// the unparsed count after it.
    pub fn stream_summary(&self) -> String {
        let h = self.stream_hist();
        let mut v: Vec<(&StreamFill, &usize)> = h.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        let n = self.sites.len();
        let mut parts: Vec<String> =
            v.iter().map(|(f, c)| format!("{}, {} at {c} of {n} sites", f.layout.label(), f.cursor.label())).collect();
        if parts.is_empty() {
            parts.push(format!("none parsed at {n} sites"));
        }
        let bad = self.streams_unparsed().len();
        let none = self.sites.iter().filter(|s| s.loader.is_none()).count();
        let mut s = format!("stream fill: {}", parts.join("; "));
        if bad > 0 {
            s.push_str(&format!(" ({bad} site(s) with a loader call: no fill parsed)"));
        }
        if none > 0 {
            s.push_str(&format!(" ({none} site(s) without a loader call)"));
        }
        s
    }

    pub fn site_named(&self, name: &str) -> Option<&Site> {
        self.sites.iter().find(|s| s.name.as_deref() == Some(name))
    }

    /// The getters of the accessor passing `name`.
    pub fn getters_of(&self, name: &str) -> Vec<&Getter> {
        self.site_named(name).map(|s| s.getters.iter().filter_map(|&i| self.getters.get(i)).collect()).unwrap_or_default()
    }
}

/// One name per line, `#` lines and blank lines ignored, as `sigscan` reads it.
pub fn read_names(path: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the name list {}", path.display()))?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect())
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    let b = b.get(at..at + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    let b = b.get(at..at + 8)?;
    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

/// The RVA `rip + disp32` names, for an instruction whose next byte is `rip`.
fn rip_target(at: u32, rip_at: usize, disp: i32) -> u32 {
    (at as i64 + rip_at as i64 + disp as i64) as u32
}

/// The table name an accessor at `at` passes in `r8`.
fn site_name(exe: &Exe, at: u32, indirect: bool) -> Option<String> {
    let disp = i32_at(&exe.image, at as usize + A_DISP_AT)?;
    let target = rip_target(at, A_RIP_AT, disp);
    if !indirect {
        return exe.cstr(target);
    }
    let va = u64_at(&exe.image, target as usize)?;
    let rva = va.checked_sub(exe.base)?;
    exe.cstr(u32::try_from(rva).ok()?)
}

/// The index of the head in `heads` (sorted by address) that a call target
/// `t` reaches: the first head at or after `t`, if it is within `HEAD_REACH`.
fn head_reached(heads: &[(usize, u32)], t: u32) -> Option<usize> {
    let i = heads.partition_point(|&(_, a)| a < t);
    let &(_, a) = heads.get(i)?;
    (a - t < HEAD_REACH).then_some(i)
}

/// The first `E8` in `[from, to)` whose target reaches an accessor head: the
/// call's address, its target and the head's index.
fn find_getter_call(img: &[u8], from: usize, to: usize, heads: &[(usize, u32)]) -> Option<(u32, u32, usize)> {
    for p in from..to.min(img.len().saturating_sub(5)) {
        if img[p] != 0xE8 {
            continue;
        }
        let Some(rel) = i32_at(img, p + 1) else { continue };
        let t = rip_target(p as u32, 5, rel);
        if let Some(h) = head_reached(heads, t) {
            return Some((p as u32, t, h));
        }
    }
    None
}

/// The first loader call starting in `[from, from + window)`, stopping at
/// `stop` (the next accessor head) if that comes first.
fn find_loader(img: &[u8], from: u32, window: usize, stop: Option<u32>) -> Option<LoaderCall> {
    let end = (from as usize + window).min(img.len());
    let end = match stop {
        Some(s) => end.min(s as usize),
        None => end,
    };
    for p in from as usize..end {
        if img[p] != 0x4C {
            continue;
        }
        let w = &img[p..(p + 32).min(img.len())];
        let Some((shape, r9_disp, call_off)) = parse_loader_call(w) else { continue };
        let call_at = p + call_off;
        let rel = i32_at(img, call_at + 1)?;
        let target = rip_target(call_at as u32, 5, rel);
        let head = img.get(target as usize..target as usize + LOADER_PROLOGUE.len());
        let prologue_ok = head == Some(&LOADER_PROLOGUE[..]);
        let prefix_ok = head.is_some_and(|h| h.starts_with(&LOADER_PREFIX));
        let prologue = match head {
            Some([0xE9, ..]) => LoaderPrologue::Jmp,
            Some(b) => LoaderPrologue::Bytes(hex_bytes(b)),
            None => LoaderPrologue::Bytes("(outside the image)".into()),
        };
        return Some(LoaderCall { at: p as u32, shape, r9_disp, call_at: call_at as u32, target, prologue, prefix_ok, prologue_ok });
    }
    None
}

pub fn measure(exe: &Exe, b_window: usize, names_file: &Path) -> Result<Census> {
    let names = read_names(names_file)?;
    let known: BTreeSet<String> = names.iter().map(|n| name_key(n)).collect();
    let img = &exe.image;

    let mut heads: Vec<(usize, u32)> = Vec::new();
    for (i, (_, pat, _)) in HEADS.iter().enumerate() {
        let p = Pattern::parse(pat).context("a HEADS pattern does not parse")?;
        heads.extend(p.find_all_overlapping(img).into_iter().map(|at| (i, at as u32)));
    }
    // 27311695 also emits these heads for whole-table reads. Only exclude
    // their specific tail so an unfamiliar lazy tail still trips the census.
    heads.retain(|&(_, at)| {
        let tail = img.get(at as usize + A_HEAD_LEN..).unwrap_or_default();
        !matches!(parse_tail(tail), (Tail::RbpDisp8(0x67), Some(_)))
    });
    heads.sort_by_key(|&(_, at)| at);

    // Getters: every getter-pattern hit whose call reaches a head.
    let getter_pat = Pattern::parse(GETTER_PATTERN).context("GETTER_PATTERN does not parse")?;
    let mut getters = Vec::new();
    let mut lookalikes = 0;
    for p in getter_pat.find_all_overlapping(img) {
        let Some((call_at, target, site)) = find_getter_call(img, p + GETTER_LEN, p + CALL_WINDOW, &heads) else {
            lookalikes += 1;
            continue;
        };
        let manager = parse_manager(&img[p + GETTER_LEN..call_at as usize], GETTER_COUNT);
        getters.push(Getter {
            at: p as u32,
            regs: getter_regs(&img[p..p + GETTER_LEN]),
            manager,
            call_at,
            target,
            site,
            votes: BTreeMap::new(),
        });
    }

    // The vote: every `mov rcx,[rip+slot]; call` pair whose call lands on a getter.
    let call_pat = Pattern::parse(CALL_PATTERN).context("CALL_PATTERN does not parse")?;
    let calls = call_pat.find_all_overlapping(img);
    let by_start: BTreeMap<u32, usize> = getters.iter().enumerate().map(|(i, g)| (g.at, i)).collect();
    for &c in &calls {
        let (Some(sd), Some(cd)) = (i32_at(img, c + 3), i32_at(img, c + 8)) else { continue };
        let target = rip_target(c as u32, 12, cd);
        let Some(&gi) = by_start.get(&target) else { continue };
        *getters[gi].votes.entry(rip_target(c as u32, 7, sd)).or_insert(0) += 1;
    }

    let mut sites = Vec::with_capacity(heads.len());
    for (n, &(head, at)) in heads.iter().enumerate() {
        let after = &img[(at as usize + A_HEAD_LEN).min(img.len())..];
        let (tail, call_off) = parse_tail(after);
        let call_at = call_off.map(|o| at + o as u32);
        let next_head = heads.get(n + 1).map(|&(_, a)| a);
        let from = call_at.map(|c| c + 5).unwrap_or(at + A_HEAD_LEN as u32);
        let loader = find_loader(img, from, b_window, next_head);
        // The fill runs from the end of the accessor's call (`E8` + rel32)
        // to the loader call's `lea r9,[rbp+d8]`.
        let stream = match (&loader, call_at) {
            (Some(l), Some(c)) => img.get(c as usize + 5..l.at as usize).and_then(|code| parse_stream_fill(code, l.r9_disp)),
            _ => None,
        };
        let mine: Vec<usize> = getters.iter().enumerate().filter(|(_, g)| g.site == n).map(|(i, _)| i).collect();
        let slots: BTreeSet<u32> = mine.iter().filter_map(|&i| getters[i].slot()).collect();
        let votes = mine.iter().map(|&i| getters[i].vote_count()).sum();
        let from_getter = mine.iter().map(|&i| getters[i].target).min();
        let (fn_start, fn_from_getter) = match from_getter {
            Some(t) => (Some(t), true),
            None => (exe.function_start(at).0, false),
        };
        let name = site_name(exe, at, HEADS[head].2);
        let is_known = name.as_deref().is_some_and(|n| known.contains(&name_key(n)));
        sites.push(Site {
            head,
            at,
            fn_start,
            fn_from_getter,
            tail,
            call_at,
            getters: mine,
            slots,
            votes,
            loader,
            stream,
            name,
            known: is_known,
        });
    }

    let seen: BTreeSet<String> = sites.iter().filter_map(|s| s.name.as_deref()).map(name_key).collect();
    let names_unseen = names.iter().filter(|n| !seen.contains(&name_key(n))).cloned().collect();
    Ok(Census { getters, lookalikes, calls: calls.len(), sites, b_window, names_total: names.len(), names_unseen })
}

fn hist<K: std::fmt::Display>(m: &BTreeMap<K, usize>) -> String {
    m.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ")
}

fn hist_hex(m: &BTreeMap<u32, usize>) -> String {
    m.iter().map(|(k, v)| format!("{k:#x}: {v}")).collect::<Vec<_>>().join(", ")
}

pub fn print_sites(out: &mut impl Write, c: &Census, tsv: bool) -> Result<()> {
    if tsv {
        writeln!(out, "rva\thead\tfn\thead_off\tfn_from\ttail\tcall_at\tgetters\tvotes\tslots\tloader_at\tloader_head_dist\tloader_shape\tloader_call\tloader_target\tloader_prologue\tprologue_ok\tstream_buf\tstream_size\tstream_cursor\tcursor_fill\tname\tknown")?;
    }
    for s in &c.sites {
        let opt = |v: Option<u32>| v.map(|x| format!("{x:#x}")).unwrap_or_default();
        let slots = s.slots.iter().map(|x| format!("{x:#x}")).collect::<Vec<_>>().join(",");
        let (la, ld, ls, lc, lt, lp, lok) = match &s.loader {
            Some(l) => (
                format!("{:#x}", l.at),
                opt(s.loader_head_dist()),
                l.shape.label(),
                format!("{:#x}", l.call_at),
                format!("{:#x}", l.target),
                l.prologue.label(),
                if l.prologue_ok { "ok" } else if l.prefix_ok { "prefix" } else { "NO" }.to_string(),
            ),
            None => Default::default(),
        };
        let name = s.name.clone().unwrap_or_else(|| "?".into());
        let (fb, fs, fc, ff) = match &s.stream {
            Some(f) => (
                format!("{:#x}", f.layout.buf),
                format!("{:#x}", f.layout.size),
                format!("{:#x}", f.layout.cursor),
                match f.cursor {
                    CursorFill::FileOffset => "entry",
                    CursorFill::Register => "reg",
                }
                .to_string(),
            ),
            None => Default::default(),
        };
        let fill = if fb.is_empty() { "-".to_string() } else { format!("{fb}/{fs}/{fc} {ff}") };
        let from = if s.fn_from_getter { "getter" } else { "pdata" };
        if tsv {
            writeln!(
                out,
                "{:#x}\t{}\t{}\t{}\t{from}\t{}\t{}\t{}\t{}\t{slots}\t{la}\t{ld}\t{ls}\t{lc}\t{lt}\t{lp}\t{lok}\t{fb}\t{fs}\t{fc}\t{ff}\t{name}\t{}",
                s.at,
                s.head,
                opt(s.fn_start),
                opt(s.head_offset()),
                s.tail.label(),
                opt(s.call_at),
                s.getters.len(),
                s.votes,
                s.known
            )?;
        } else {
            writeln!(
                out,
                "  +{:#x} h{} fn {:<10} +{:<5} {:<18} getters {} votes {:<5} slot {:<10} loader +{:<5} {:<50} {:<6} fill {:<18} {name}{}",
                s.at,
                s.head,
                opt(s.fn_start),
                opt(s.head_offset()),
                s.tail.label(),
                s.getters.len(),
                s.votes,
                if slots.is_empty() { "-" } else { &slots },
                if ld.is_empty() { "-" } else { &ld },
                if ls.is_empty() { "-" } else { &ls },
                if lok.is_empty() { "-" } else { &lok },
                fill,
                if s.known { "" } else { "  (NOT in the name list)" }
            )?;
        }
    }
    Ok(())
}

pub fn print(out: &mut impl Write, c: &Census, sites: bool, tsv: bool) -> Result<()> {
    if tsv {
        if sites {
            return print_sites(out, c, true);
        }
        writeln!(out, "key\tvalue")?;
        writeln!(out, "getters\t{}", c.getters.len())?;
        writeln!(out, "getter_lookalikes\t{}", c.lookalikes)?;
        writeln!(out, "callers\t{}", c.calls)?;
        for (k, v) in c.getter_regs() {
            writeln!(out, "getter_regs\t{k}\t{v}")?;
        }
        for (k, v) in c.getter_call_dists() {
            writeln!(out, "getter_call_dist\t{k:#x}\t{v}")?;
        }
        for (k, v) in c.vote_buckets() {
            writeln!(out, "getter_votes\t{k}\t{v}")?;
        }
        for (k, v) in c.manager_layouts() {
            writeln!(out, "manager\t{}\t{v}", k.label())?;
        }
        writeln!(out, "sites\t{}", c.sites.len())?;
        for (i, n) in c.head_counts().iter().enumerate() {
            writeln!(out, "head{i}\t{n}")?;
        }
        for (k, v) in c.head_offsets() {
            writeln!(out, "head_offset\t{k:#x}\t{v}")?;
        }
        for (k, v) in c.tails() {
            writeln!(out, "tail\t{k}\t{v}")?;
        }
        for (k, v) in c.getters_per_site() {
            writeln!(out, "getters_per_site\t{k}\t{v}")?;
        }
        writeln!(out, "sites_without_slot\t{}", c.sites_without_slot().len())?;
        writeln!(out, "split_votes\t{}", c.split_votes().len())?;
        writeln!(out, "slot_disagreements\t{}", c.slot_disagreements().len())?;
        writeln!(out, "names_without_one_slot\t{}", c.names_without_one_slot().len())?;
        writeln!(out, "distinct_slots\t{}", c.distinct_slots())?;
        for (k, v) in c.loader_shapes() {
            writeln!(out, "loader_shape\t{k}\t{v}")?;
        }
        writeln!(out, "loaders\t{}", c.loaders_found())?;
        writeln!(out, "loaders_with_prefix\t{}", c.loaders_with_prefix())?;
        writeln!(out, "loaders_with_prologue\t{}", c.loaders_with_prologue())?;
        for (k, v) in c.loader_prologues() {
            writeln!(out, "loader_prologue\t{}\t{v}", k.label())?;
        }
        for (k, v) in c.loader_head_dist_hist() {
            writeln!(out, "loader_head_dist\t{k:#x}\t{v}")?;
        }
        for (k, v) in c.loader_dist_hist() {
            writeln!(out, "loader_dist\t{k:#x}\t{v}")?;
        }
        if let Some(w) = c.suggested_b_window() {
            writeln!(out, "b_window_suggested\t{w:#x}")?;
        }
        for (f, v) in c.stream_hist() {
            writeln!(out, "stream_fill\t{:#x}\t{:#x}\t{:#x}\t{:?}\t{v}", f.layout.buf, f.layout.size, f.layout.cursor, f.cursor)?;
        }
        writeln!(out, "stream_unparsed\t{}", c.streams_unparsed().len())?;
        writeln!(out, "names_total\t{}", c.names_total)?;
        writeln!(out, "names_seen\t{}", c.names_seen().len())?;
        writeln!(out, "names_unknown\t{}", c.unknown_names().len())?;
        for n in &c.names_unseen {
            writeln!(out, "name_unseen\t{n}")?;
        }
        return Ok(());
    }

    writeln!(
        out,
        "census: {} getter(s), {} accessor site(s), {} loader call(s); loader-call window {:#x}",
        c.getters.len(),
        c.sites.len(),
        c.loaders_found(),
        c.b_window
    )?;
    let regs: Vec<String> = c.getter_regs().iter().map(|(r, n)| format!("{r}: {n}")).collect();
    writeln!(
        out,
        "  getters: prologue and `cmp edx,[rcx+0x20]` with a call into an accessor within {CALL_WINDOW:#x}; {} other prologue hit(s) reach none; registers {}",
        c.lookalikes,
        if regs.is_empty() { "none".to_string() } else { regs.join(", ") }
    )?;
    let mgr: Vec<String> = c.manager_layouts().iter().map(|(m, n)| format!("{}: {n}", m.label())).collect();
    writeln!(out, "    manager: {}", if mgr.is_empty() { "none".to_string() } else { mgr.join("; ") })?;
    for (m, names) in c.manager_outliers() {
        writeln!(out, "      {}: {}", m.label(), names.iter().copied().collect::<Vec<_>>().join(" "))?;
    }
    writeln!(out, "    getter start -> accessor call: {}", hist_hex(&c.getter_call_dists()))?;
    writeln!(
        out,
        "    slot vote: {} `mov rcx,[rip+slot]; call` pair(s) exe-wide; votes per getter {} (bucket: 0, 1, 2-9, 10-99, 100-999, 1000+); {} getter(s) with split votes; at least {MIN_SLOT_VOTES} unanimous to settle",
        c.calls,
        hist(&c.vote_buckets()),
        c.split_votes().len()
    )?;
    let hc = c.head_counts();
    writeln!(
        out,
        "  accessors: {} head(s), function start from a getter's call at {}, head offset into the function {}",
        c.sites.len(),
        c.fns_from_getters(),
        hist_hex(&c.head_offsets())
    )?;
    for (i, (label, pat, _)) in HEADS.iter().enumerate() {
        writeln!(out, "    head {i} {label:<8} {:>4}  {pat}", hc[i])?;
    }
    writeln!(out, "    tails: {}", hist(&c.tails()))?;
    for s in c.rejected_tails() {
        writeln!(out, "      REJECTED tail at +{:#x}: {}", s.at, s.tail.label())?;
    }
    writeln!(
        out,
        "  slots: getters per accessor {}; {} accessor(s) without a getter; {} without a settled slot; {} with getters disagreeing on the slot; {} distinct slot(s); {} name(s) without exactly one slot",
        hist(&c.getters_per_site()),
        c.sites_without_getter().len(),
        c.sites_without_slot().len(),
        c.slot_disagreements().len(),
        c.distinct_slots(),
        c.names_without_one_slot().len()
    )?;
    for s in c.sites_without_getter() {
        writeln!(out, "    no getter: +{:#x} {}", s.at, s.name.clone().unwrap_or_else(|| "?".into()))?;
    }
    for s in c.sites_without_slot() {
        writeln!(out, "    no settled slot: +{:#x} {} ({} vote(s))", s.at, s.name.clone().unwrap_or_else(|| "?".into()), s.votes)?;
    }
    for (n, k) in c.names_without_one_slot() {
        writeln!(out, "    {n}: {k} slots")?;
    }
    let shapes: Vec<String> = c.loader_shapes().iter().map(|(s, n)| format!("{s}: {n}")).collect();
    writeln!(
        out,
        "  loader calls: {}/{} found, {} open with LOADER_PREFIX, {} with LOADER_PROLOGUE ({} bytes); shapes {}",
        c.loaders_found(),
        c.sites.len(),
        c.loaders_with_prefix(),
        c.loaders_with_prologue(),
        LOADER_PROLOGUE.len(),
        if shapes.is_empty() { "none".to_string() } else { shapes.join("; ") }
    )?;
    writeln!(out, "    distance from the head: {}", hist_hex(&c.loader_head_dist_hist()))?;
    if let Some((lo, hi)) = c.loader_dist_range() {
        writeln!(
            out,
            "    distance from the accessor's call: {lo:#x}..{hi:#x} ({}); suggested B_WINDOW {:#x}",
            hist_hex(&c.loader_dist_hist()),
            c.suggested_b_window().unwrap_or(0)
        )?;
    }
    for (p, n) in c.loader_prologues() {
        let mark = if p == LoaderPrologue::Bytes(hex_bytes(&LOADER_PROLOGUE)) { "  (= LOADER_PROLOGUE)" } else { "" };
        writeln!(out, "    loader prologue {}: {n}{mark}", p.label())?;
    }
    writeln!(out, "  {}", c.stream_summary())?;
    for s in c.streams_unparsed() {
        writeln!(out, "    no fill parsed: +{:#x} {}", s.at, s.name.clone().unwrap_or_else(|| "?".into()))?;
    }
    writeln!(
        out,
        "  names: {} distinct passed by the sites, {} in the list, {} site(s) pass a name not in the list, {} list name(s) passed by no site",
        c.names_seen().len(),
        c.names_total,
        c.unknown_names().len(),
        c.names_unseen.len()
    )?;
    for s in c.unknown_names() {
        writeln!(out, "    not in the list: +{:#x} passes {}", s.at, s.name.clone().unwrap_or_else(|| "(unreadable)".into()))?;
    }
    if !c.names_unseen.is_empty() {
        writeln!(out, "    unseen: {}", c.names_unseen.join(" "))?;
    }
    if let Some(g) = c.site_named("gimmickinfo") {
        let fs = g.fn_start.map(|s| format!("+{s:#x}")).unwrap_or_else(|| "?".into());
        writeln!(
            out,
            "  gimmickinfo: accessor function {fs}, head +{:#x} ({}), tail {}",
            g.at,
            g.head_offset().map(|o| format!("+{o:#x} in")).unwrap_or_else(|| "offset unknown".into()),
            g.tail.label()
        )?;
        for x in c.getters_of("gimmickinfo") {
            writeln!(
                out,
                "    getter +{:#x}, slot {} ({} vote(s)), call +{:#x}; {}",
                x.at,
                x.slot().map(|s| format!("+{s:#x}")).unwrap_or_else(|| "NOT SETTLED".into()),
                x.vote_count(),
                x.call_at,
                x.manager.label()
            )?;
        }
        if let Some(l) = &g.loader {
            writeln!(
                out,
                "    loader call +{:#x} ({}, call at +{:#x}, head+{:#x}) -> loader +{:#x}, prologue {}",
                l.at,
                l.shape.label(),
                l.call_at,
                g.loader_head_dist().unwrap_or(0),
                l.target,
                if l.prologue_ok { "= LOADER_PROLOGUE".to_string() } else { format!("DIFFERS: {}", l.prologue.label()) }
            )?;
        }
        match &g.stream {
            Some(f) => writeln!(out, "    stream fill: {}, {}", f.layout.label(), f.cursor.label())?,
            None => writeln!(out, "    stream fill: NOT PARSED")?,
        }
    } else {
        writeln!(out, "  gimmickinfo: NO accessor passes that name")?;
    }
    if sites {
        print_sites(out, c, false)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hexv(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }

    /// The `gimmickinfo` getter on 26949954 (`+0x3ead20`) up to its call to
    /// the accessor at `+0xcb`.
    const GETTER_26949954: &str = "48 89 5c 24 08 48 89 6c 24 18 48 89 74 24 20 57 48 83 ec 30 8b ea 48 8b f1 3b 51 20 \
        0f 83 0e 01 00 00 48 8b 49 08 e8 a5 5f 54 02 84 c0 0f 84 fd 00 00 00 48 8d 3c 6d 00 00 00 00 48 03 fd \
        48 c1 e7 04 48 03 7e 18 48 8b 46 08 80 78 18 00 0f 84 d6 00 00 00 80 78 20 00 0f 85 cc 00 00 00 80 78 \
        21 00 0f 85 c2 00 00 00 e8 23 db ff ff 48 8b d8 48 89 44 24 20 c6 44 24 28 01 b8 01 00 00 00 f0 0f c1 \
        43 08 ff c0 8b 4b 0c c1 e9 1f 84 c9 75 0f 83 f8 01 0f 94 c2 48 8b 03 48 8b cb ff 50 30 f7 43 0c 00 00 \
        00 40 74 04 f0 ff 43 0c 48 8b 03 33 d2 48 8b cb ff 50 18 90 48 83 7f 20 00 75 1a 44 0f b7 c5 48 8d 54 \
        24 48 48 8b ce e8 00 00 00 00";

    #[test]
    fn the_getter_pattern_and_manager_layout_parse() {
        let g = hexv(GETTER_26949954);
        assert!(Pattern::parse(GETTER_PATTERN).unwrap().find_all(&g) == vec![0]);
        assert_eq!(getter_regs(&g), "mov ebp,edx; mov rsi,rcx");
        let m = parse_manager(&g[GETTER_LEN..0xCB], GETTER_COUNT);
        assert_eq!(m, ManagerLayout { count: 0x20, entries: Some(0x18), stride: Some(48), object: Some(0x20) });
        assert_eq!(m.label(), "count +0x20, entries +0x18, stride 48, object +0x20");
        // AIEventTableInfo's 56-byte entries: imul rdi,rbp,0x38; add rdi,[rsi+0x18]; cmp qword [rdi+0x28],0
        let wide = hexv("48 6b fd 38 48 03 7e 18 48 8b 46 08 48 83 7f 28 00");
        assert_eq!(parse_manager(&wide, 0x20), ManagerLayout { count: 0x20, entries: Some(0x18), stride: Some(56), object: Some(0x28) });
        // No entries load: nothing else is read.
        assert_eq!(parse_manager(&[0x90; 16], 0x20), ManagerLayout { count: 0x20, entries: None, stride: None, object: None });
    }

    #[test]
    fn the_tail_parses_and_anything_else_is_rejected() {
        assert_eq!(parse_tail(&[0x48, 0x8D, 0x4D, 0x50, 0xE8, 0, 0, 0, 0]), (Tail::RbpDisp8(0x50), Some(18)));
        assert_eq!(Tail::RbpDisp8(0x50).label(), "lea rcx,[rbp+0x50]");
        assert_eq!(Tail::RbpDisp8(-0x30).label(), "lea rcx,[rbp-0x30]");
        let (t, c) = parse_tail(&[0x49, 0x8D, 0x4B, 0x10, 0xE8, 0, 0, 0, 0]);
        assert!(matches!(t, Tail::Other(_)));
        assert_eq!(c, None);
        assert!(matches!(parse_tail(&[0x48, 0x8D, 0x4D, 0x40, 0x90]).0, Tail::Other(_)), "a tail without the call is not a tail");
        assert!(matches!(parse_tail(&[]).0, Tail::Other(_)));
    }

    #[test]
    fn the_loader_call_grammar_covers_every_seen_shape() {
        let sh = |index, rdx, rcx| Shape { index, rdx, rcx };
        let movzx = [0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x0F, 0xB7, 0xC7, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8, 0, 0, 0, 0];
        assert_eq!(parse_loader_call(&movzx), Some((sh(IndexLoad::Movzx16("r15w"), "rsi", "r14"), -0x30, 14)));
        assert_eq!(sh(IndexLoad::Movzx16("r15w"), "rsi", "r14").label(), "movzx r8d,r15w; mov rdx,rsi; mov rcx,r14");
        let mov = [0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x8B, 0xC7, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8, 0, 0, 0, 0];
        assert_eq!(parse_loader_call(&mov), Some((sh(IndexLoad::Mov("r15d"), "rsi", "r14"), -0x30, 13)));
        let byte = [0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x0F, 0xB6, 0xC7, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8, 0, 0, 0, 0];
        assert_eq!(parse_loader_call(&byte).map(|t| t.0.index), Some(IndexLoad::Movzx8("r15b")));
        let bare = [0x4C, 0x8D, 0x4D, 0xD0, 0x48, 0x89, 0xFA, 0x48, 0x89, 0xF1, 0xE8, 0, 0, 0, 0];
        assert_eq!(parse_loader_call(&bare), Some((sh(IndexLoad::None, "rdi", "rsi"), -0x30, 10)));
        assert_eq!(parse_loader_call(&movzx[..15]), None);
        assert_eq!(parse_loader_call(&[0x4C, 0x8D, 0x4C, 0x24, 0x30, 0x48, 0x8B, 0xD7, 0x48, 0x8B, 0xCE, 0xE8, 0, 0, 0, 0]), None);
        assert_eq!(parse_loader_call(&[0x90; 20]), None);
    }

    #[test]
    fn table_and_class_names_share_a_key() {
        assert_eq!(name_key("gimmickinfo"), name_key("GimmickInfo"));
        assert_eq!(name_key("Skill"), name_key("SkillInfo"));
        assert_eq!(name_key("statchangeInfo"), "statchange");
        assert_ne!(name_key("Faction"), name_key("FactionNode"));
    }

    #[test]
    fn a_getter_call_must_reach_a_head() {
        let heads = [(0usize, 0x169u32), (1, 0x400)];
        assert_eq!(head_reached(&heads, 0x100), Some(0));
        assert_eq!(head_reached(&heads, 0x169), Some(0));
        assert_eq!(head_reached(&heads, 0x0BA), Some(0));
        assert_eq!(head_reached(&heads, 0x0B9), None);
        assert_eq!(head_reached(&heads, 0x500), None);
        let mut img = vec![0x90u8; 0x100];
        img[0x10] = 0xE8;
        img[0x11..0x15].copy_from_slice(&0x1000i32.to_le_bytes());
        img[0x20] = 0xE8;
        img[0x21..0x25].copy_from_slice(&(0x100i32 - 0x25).to_le_bytes());
        assert_eq!(find_getter_call(&img, 0x08, 0x100, &heads), Some((0x20, 0x100, 0)));
        assert_eq!(find_getter_call(&img, 0x21, 0x100, &heads), None);
        assert_eq!(find_getter_call(&img, 0x08, 0x20, &heads), None, "the window is honoured");
    }

    #[test]
    fn the_loader_search_stops_at_the_next_head() {
        let mut img = vec![0x90u8; 0x200];
        let call = [0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x0F, 0xB7, 0xC7, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8, 0, 0, 0, 0];
        img[0x100..0x100 + call.len()].copy_from_slice(&call);
        img[0x113..0x113 + LOADER_PROLOGUE.len()].copy_from_slice(&LOADER_PROLOGUE);
        let l = find_loader(&img, 0x80, 0x400, None).unwrap();
        assert_eq!((l.at, l.call_at, l.target, l.prologue_ok, l.prefix_ok, l.r9_disp), (0x100, 0x10E, 0x113, true, true, -0x30));
        assert!(find_loader(&img, 0x80, 0x400, Some(0xF0)).is_none(), "a head before it ends the search");
        assert!(find_loader(&img, 0x80, 0x40, None).is_none(), "the window is honoured");
        img[0x118] = 0x4C; // still the prefix, not the prologue
        let l = find_loader(&img, 0x80, 0x400, None).unwrap();
        assert_eq!((l.prologue_ok, l.prefix_ok), (false, true));
        img[0x113] = 0xE9;
        assert_eq!(find_loader(&img, 0x80, 0x400, None).unwrap().prologue, LoaderPrologue::Jmp);
    }

    #[test]
    fn b_window_is_the_rounded_maximum_plus_slack() {
        let c = Census { getters: Vec::new(), lookalikes: 0, calls: 0, sites: Vec::new(), b_window: 0, names_total: 0, names_unseen: Vec::new() };
        assert_eq!(c.suggested_b_window(), None);
        let s = Site {
            head: 0,
            at: 0x169,
            fn_start: Some(0x100),
            fn_from_getter: true,
            tail: Tail::RbpDisp8(0x50),
            call_at: Some(0x17B),
            getters: Vec::new(),
            slots: BTreeSet::new(),
            votes: 0,
            loader: Some(LoaderCall {
                at: 0x203,
                shape: Shape { index: IndexLoad::None, rdx: "rsi", rcx: "r14" },
                r9_disp: -0x30,
                call_at: 0x211,
                target: 0,
                prologue: LoaderPrologue::Jmp,
                prefix_ok: false,
                prologue_ok: false,
            }),
            stream: None,
            name: None,
            known: false,
        };
        assert_eq!((s.head_offset(), s.loader_head_dist(), s.loader_dist()), (Some(0x69), Some(0x9A), Some(0x88)));
        let c = Census { getters: Vec::new(), lookalikes: 0, calls: 0, sites: vec![s], b_window: 0, names_total: 0, names_unseen: Vec::new() };
        assert_eq!(c.suggested_b_window(), Some(0xD0));
    }

    #[test]
    fn a_slot_settles_on_unanimous_votes_only() {
        let mut g = Getter {
            at: 0,
            regs: String::new(),
            manager: ManagerLayout { count: 0x20, entries: None, stride: None, object: None },
            call_at: 0xCB,
            target: 0,
            site: 0,
            votes: BTreeMap::new(),
        };
        assert_eq!(g.slot(), None);
        g.votes.insert(0x73F2200, 1);
        assert_eq!(g.slot(), None, "one vote is below MIN_SLOT_VOTES");
        g.votes.insert(0x73F2200, 1259);
        assert_eq!(g.slot(), Some(0x73F2200));
        g.votes.insert(0x7000000, 1);
        assert_eq!(g.slot(), None, "a split vote settles nothing");
        assert_eq!(g.vote_count(), 1260);
    }

    /// The `gimmickinfo` fill on 26949954, `+0x3ed070..+0x3ed0f3` (from the
    /// end of the file-load call to the loader call's `lea r9,[rbp-0x30]`).
    const FILL_26949954: &str = "8b 45 50 85 c0 74 46 89 06 48 8b 5d 40 48 85 db 0f 84 fa 00 00 00 48 8b cb e8 22 25 \
        23 01 e8 bd 21 23 01 41 be 0e 02 00 00 65 48 8b 04 25 58 00 00 00 48 8b 08 41 80 3c 0e 00 48 8b cb 0f 84 \
        c4 00 00 00 e8 98 4d 90 04 e9 bf 00 00 00 4c 8d 2d 4c 38 8e 05 4c 89 6d d0 c6 45 d8 00 48 89 7d e0 48 89 \
        7d e8 4c 8d 25 ad 37 8e 05 4c 89 65 d0 48 8b 5d 40 48 8b 03 48 89 45 f0 8b 43 0c 89 45 f8 89 7d fc";

    /// The `gimmickinfo` fill on 26636972, `+0x3e0d35..+0x3e0d7e`.
    const FILL_26636972: [u8; 73] = [
        0x4B, 0x8D, 0x0C, 0x76, 0x48, 0x8B, 0x46, 0x20, 0x48, 0x8D, 0x14, 0xC8, 0x4C, 0x8D, 0x25, 0x80, 0xB1, 0x75,
        0x05, 0x4C, 0x89, 0x65, 0xD0, 0xC6, 0x45, 0xD8, 0x00, 0x4C, 0x89, 0x6D, 0xE0, 0x4C, 0x89, 0x6D, 0xE8, 0x4C,
        0x8D, 0x3D, 0xB9, 0xB0, 0x75, 0x05, 0x4C, 0x89, 0x7D, 0xD0, 0x48, 0x8B, 0x5D, 0x58, 0x48, 0x8B, 0x03, 0x48,
        0x89, 0x45, 0xF0, 0x8B, 0x43, 0x0C, 0x89, 0x45, 0xF8, 0x44, 0x89, 0x6D, 0xFC, 0x8B, 0x42, 0x04, 0x89, 0x45,
        0xFC,
    ];

    #[test]
    fn the_stream_fill_parses_like_the_plugin_side() {
        let new = StreamLayout { buf: 0x20, size: 0x28, cursor: 0x2C };
        let one = StreamFill { layout: new, cursor: CursorFill::Register };
        assert_eq!(parse_stream_fill(&hexv(FILL_26949954), -0x30), Some(one));
        assert_eq!(new.label(), "buffer +0x20 size +0x28 cursor +0x2c");
        assert_eq!(
            parse_stream_fill(&FILL_26636972, -0x30),
            Some(StreamFill { layout: new, cursor: CursorFill::FileOffset })
        );
        // Relative to the object's start, which is the lea r9 displacement.
        assert_eq!(
            parse_stream_fill(&FILL_26636972, -0x20).map(|f| f.layout),
            Some(StreamLayout { buf: 0x10, size: 0x18, cursor: 0x1C })
        );
        assert_eq!(parse_stream_fill(&FILL_26636972, -0x0F), None, "a field before the object is no field");
        let mut two = FILL_26636972.to_vec();
        two.extend_from_slice(&[0x8B, 0x43, 0x0C, 0x89, 0x45, 0xE0]);
        assert_eq!(parse_stream_fill(&two, -0x30), None);
        assert_eq!(parse_stream_fill(&[0x90; 40], -0x30), None);
    }
}
