//! Property tests for the pure byte parsers.
//!
//! The game hands these functions untrusted bytes on every load (a record the
//! loader is about to parse, the mapped image, an ini the player edited), and a
//! panic in the game process is a crash to desktop. So the property that matters
//! everywhere here is "never panics, and what it returns is consistent with what
//! it was given". Each property runs 512 cases.
//!
//! An integration test, so `clippy.toml` exempts it from the unwrap/index/panic
//! lints the shipped code is held to.

use std::collections::HashSet;

use desert_core::gimmick::{self, BLOCK_MIN, BLOCK_TAIL, ITEM_AT, MAX_COUNT, TAIL_ITEM_AT, TAIL_MAX_AT, TAIL_MIN_AT};
use desert_core::pattern::{self, Pattern};
use desert_core::schema::Kind;
use desert_core::{ini, pe, rtti};
use proptest::prelude::*;

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 512, ..ProptestConfig::default() }
}

// ---------------------------------------------------------------------------
// Builders (no slice indexing, so the file needs no allow)
// ---------------------------------------------------------------------------

/// One well-formed resource-output block, laid out field by field, in the
/// shortest 26949954 shape (all three conditions absent, [`BLOCK_MIN`] bytes).
///
/// Until 2026-09-12 the builder put the item id at `+5` and `+64`, the two zero
/// pads, matching the constants of the day rather than the table, which is half of why
/// the off-by-4 in the item offsets survived its own test suite (the
/// other half is the identical builder in `gimmick.rs`'s unit tests).
fn block(item: u32, min: u64, max: u64) -> Vec<u8> {
    let mut b = Vec::with_capacity(BLOCK_MIN);
    b.push(1u8); //  +0  present
    b.extend_from_slice(&item.to_le_bytes()); //  +1  keyRaw: item
    b.extend_from_slice(&[0; 4]); //  +5  keyRaw: high dword
    b.push(0); //  +9  kind: an item
    b.extend_from_slice(&[0; 3]); // +10  three absent conditions
    b.extend_from_slice(&[0; 4 + 16]); // +13  tag, percent, subPercent
    b.extend_from_slice(&min.to_le_bytes()); // +33  min
    b.extend_from_slice(&max.to_le_bytes()); // +41  max
    b.extend_from_slice(&[0xFF, 0xFF]); // +49  enchantLevel
    b.extend_from_slice(&item.to_le_bytes()); // +51  item again
    b.extend_from_slice(&[0; 4]); // +55  the entry key
    assert_eq!(b.len(), BLOCK_MIN);
    b
}

/// A record the scanner must find exactly one output list in: header, filler,
/// `u32 count`, `count` blocks, filler. Returns the record and the offset of
/// the count. Every generator below keeps `0x01` out of the filler, the key,
/// the name and the yields, so the only byte a block can start at is a real
/// block start and the list is located unambiguously.
fn record(key: u32, name: &str, blocks: &[(u32, u64, u64)]) -> (Vec<u8>, usize) {
    let mut r = Vec::new();
    r.extend_from_slice(&key.to_le_bytes());
    r.extend_from_slice(&(name.len() as u32).to_le_bytes());
    r.extend_from_slice(name.as_bytes());
    r.push(0);
    r.extend_from_slice(&[0xAB; 16]);
    let at = r.len();
    r.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    for &(item, min, max) in blocks {
        r.extend_from_slice(&block(item, min, max));
    }
    r.extend_from_slice(&[0xAB; 8]);
    (r, at)
}

const OPT_SIZE: usize = 240;

/// A PE32+ file whose headers parse but whose section table is whatever the
/// caller passes: the point is to drive `file_to_image` with hostile
/// `(virtual_size, virtual_address, raw_size, raw_offset)` quadruples.
fn pe_file(image_base: u64, size_of_image: u32, sections: &[(u32, u32, u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"MZ");
    b.resize(0x3C, 0);
    b.extend_from_slice(&0x80u32.to_le_bytes()); // e_lfanew
    b.resize(0x80, 0);
    b.extend_from_slice(b"PE\0\0"); // +0
    b.extend_from_slice(&0x8664u16.to_le_bytes()); // +4  machine
    b.extend_from_slice(&(sections.len() as u16).to_le_bytes()); // +6  NumberOfSections
    b.extend_from_slice(&[0; 12]); // +8
    b.extend_from_slice(&(OPT_SIZE as u16).to_le_bytes()); // +20 SizeOfOptionalHeader
    b.extend_from_slice(&[0; 2]); // +22 Characteristics
    let opt = b.len();
    b.extend_from_slice(&0x20Bu16.to_le_bytes()); // +0  PE32+ magic
    b.extend_from_slice(&[0; 22]);
    b.extend_from_slice(&image_base.to_le_bytes()); // +24 ImageBase
    b.extend_from_slice(&[0; 24]);
    b.extend_from_slice(&size_of_image.to_le_bytes()); // +56 SizeOfImage
    b.resize(opt + OPT_SIZE, 0);
    for &(vsize, vaddr, rsize, roff) in sections {
        b.extend_from_slice(b".text\0\0\0"); // +0  name
        b.extend_from_slice(&vsize.to_le_bytes()); // +8
        b.extend_from_slice(&vaddr.to_le_bytes()); // +12
        b.extend_from_slice(&rsize.to_le_bytes()); // +16
        b.extend_from_slice(&roff.to_le_bytes()); // +20
        b.extend_from_slice(&[0; 12]);
        b.extend_from_slice(&0x6000_0020u32.to_le_bytes()); // +36 Characteristics
    }
    b.resize(b.len() + 512, 0xCC); // a little section data to copy
    b
}

/// `Pattern::parse`'s tokenisation, repeated here because `Pattern`'s bytes are
/// private: `None` for the same inputs `Pattern::parse` rejects.
fn tokens(text: &str) -> Option<Vec<Option<u8>>> {
    let mut out = Vec::new();
    for tok in text.split_whitespace() {
        match tok {
            "??" | "?" => out.push(None),
            t if t.len() == 2 => out.push(Some(u8::from_str_radix(t, 16).ok()?)),
            _ => return None,
        }
    }
    if out.is_empty() || out.iter().all(Option::is_none) {
        return None;
    }
    Some(out)
}

fn pattern_text(toks: &[Option<u8>]) -> String {
    toks.iter()
        .map(|t| match t {
            Some(b) => format!("{b:02X}"),
            None => "??".to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// gimmick
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// A header is never read past the end of the record, and what it reports
    /// is exactly what sits where its shape says: the name at +8 then a NUL
    /// (`KeyFirst`), or the name at +4, the key, a zero, the rooted path and a
    /// 0/1 flag (`NameFirst`).
    #[test]
    fn parse_header_stays_inside_the_record(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        if let Some(h) = gimmick::parse_header(&bytes) {
            let len = h.name.len();
            prop_assert!((1..=255).contains(&len) || h.shape == gimmick::HeaderShape::KeyOnly);
            prop_assert!(h.body <= bytes.len());
            prop_assert_eq!(gimmick::detect_header_shape(&bytes), Some(h.shape));
            match h.shape {
                gimmick::HeaderShape::KeyFirst => {
                    prop_assert_eq!(h.body, 8 + len + 1);
                    prop_assert_eq!(&bytes[8..8 + len], h.name.as_bytes());
                    prop_assert_eq!(bytes[8 + len], 0);
                    prop_assert!(h.path.is_none());
                }
                gimmick::HeaderShape::NameFirst => {
                    let path = h.path.clone().unwrap_or_default();
                    prop_assert_eq!(h.body, 4 + len + 9 + path.len() + 1);
                    prop_assert_eq!(&bytes[4..4 + len], h.name.as_bytes());
                    prop_assert_eq!(bytes[4 + len + 4], 0);
                    prop_assert!(path.starts_with('/'));
                    prop_assert!(bytes[h.body - 1] <= 1);
                }
                gimmick::HeaderShape::KeyOnly => {
                    let path = h.path.clone().unwrap_or_default();
                    prop_assert!(h.name.is_empty());
                    prop_assert_eq!(h.body, 13 + path.len() + 1);
                    prop_assert_eq!(bytes[8], 0);
                    prop_assert!(path.starts_with('/'));
                    prop_assert!(bytes[h.body - 1] <= 1);
                }
            }
            prop_assert!(h.name.bytes().all(|b| (0x20..=0x7E).contains(&b)));
        }
    }

    /// The parsed-layout probe never panics over arbitrary memory and arbitrary
    /// remembered records, and whatever layout it returns fits inside the
    /// windows it reads.
    #[test]
    fn parsed_layout_probe_never_panics(
        mem in prop::collection::vec(any::<u8>(), 0..0x600),
        samples in prop::collection::vec(
            (any::<u32>(), 0usize..0x700, prop::collection::vec((any::<u32>(), 1u64..10, 1u64..10), 0..4)),
            0..4,
        ),
    ) {
        const BASE: usize = 0x1000_0000;
        let read = |addr: usize, len: usize| -> Option<Vec<u8>> {
            let off = addr.checked_sub(BASE)?;
            mem.get(off..off.checked_add(len)?).map(<[u8]>::to_vec)
        };
        let samples: Vec<gimmick::ParsedSample> = samples
            .into_iter()
            .map(|(key, off, blocks)| gimmick::ParsedSample { key, obj: BASE + off, blocks })
            .collect();
        if let Ok(l) = gimmick::probe_parsed_layout(&samples, read) {
            prop_assert!(l.key + 4 <= gimmick::PARSED_WINDOW && l.count + 4 <= gimmick::PARSED_WINDOW);
            prop_assert!(l.block_min + 8 <= gimmick::BLOCK_WINDOW && l.block_max + 8 <= gimmick::BLOCK_WINDOW);
        }
    }

    /// Collapsing candidate layouts never panics, and an answer has one of the
    /// inputs' structures and the lowest key offset among the inputs that
    /// share it; two structures are always refused.
    #[test]
    fn choose_parsed_is_consistent(
        raw in prop::collection::vec((0usize..4, 0usize..3, 0usize..3, 0usize..2), 0..8),
    ) {
        let found: Vec<gimmick::ParsedLayout> = raw
            .iter()
            .map(|&(k, l, c, m)| gimmick::ParsedLayout {
                key: 0x10 + k * 0x34,
                list: 0xD0 + l * 0x40,
                count: 0xD8 + c * 4,
                block_min: 0x20 + m * 0x10,
                ..gimmick::ParsedLayout::OLD
            })
            .collect();
        let shapes: std::collections::BTreeSet<(usize, usize)> = found.iter().map(|l| (l.list, l.block_min)).collect();
        match gimmick::choose_parsed(&found) {
            Ok(got) => {
                prop_assert_eq!(shapes.len(), 1);
                prop_assert!(shapes.contains(&(got.list, got.block_min)));
                let min_key = found.iter().map(|l| l.key).min();
                prop_assert_eq!(Some(got.key), min_key);
            }
            Err(_) => prop_assert!(shapes.len() != 1),
        }
    }

    /// The item finder never panics over arbitrary memory and keeps to its
    /// bounds: no path deeper than `max_depth` pointers, no more than
    /// `max_hits` paths, every path ending on an aligned offset.
    #[test]
    fn item_finder_keeps_to_its_bounds(
        mem in prop::collection::vec(any::<u8>(), 0..0x800),
        item in any::<u32>(),
        depth in 0usize..4,
        hits in 0usize..6,
    ) {
        const BASE: usize = 0x1000_0000;
        let read = |addr: usize, len: usize| -> Option<Vec<u8>> {
            let off = addr.checked_sub(BASE)?;
            mem.get(off..off.checked_add(len)?).map(<[u8]>::to_vec)
        };
        let paths = gimmick::find_item_paths(BASE, item, read, depth, 64, hits);
        prop_assert!(paths.len() <= hits);
        for p in &paths {
            prop_assert!(!p.is_empty() && p.len() <= depth + 1, "{:?}", p);
            prop_assert!(p.last().is_some_and(|o| o % 4 == 0));
        }
    }

    /// Synthesised headers of both shapes round-trip and are detected as the
    /// shape they were built in, whatever follows. A `KeyFirst` key below 256
    /// also reads as a `NameFirst` name length; full validation still picks
    /// `KeyFirst`, because the "name" would be its zero-padded length field.
    #[test]
    fn headers_of_both_shapes_round_trip(
        key in prop_oneof![0u32..256, any::<u32>()],
        name in "[ -~]{1,40}",
        path in "/[ -~]{0,60}",
        flag in 0u8..2,
        which in 0u8..3,
        index in 0u32..20_000,
        rest in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let name_first = which == 1;
        let mut b = Vec::new();
        let (shape, body) = if which == 2 {
            b.extend_from_slice(&key.to_le_bytes());
            b.extend_from_slice(&index.to_le_bytes());
            b.push(0);
            b.extend_from_slice(&(path.len() as u32).to_le_bytes());
            b.extend_from_slice(path.as_bytes());
            b.push(flag);
            (gimmick::HeaderShape::KeyOnly, b.len())
        } else if name_first {
            b.extend_from_slice(&(name.len() as u32).to_le_bytes());
            b.extend_from_slice(name.as_bytes());
            b.extend_from_slice(&key.to_le_bytes());
            b.push(0);
            b.extend_from_slice(&(path.len() as u32).to_le_bytes());
            b.extend_from_slice(path.as_bytes());
            b.push(flag);
            (gimmick::HeaderShape::NameFirst, b.len())
        } else {
            b.extend_from_slice(&key.to_le_bytes());
            b.extend_from_slice(&(name.len() as u32).to_le_bytes());
            b.extend_from_slice(name.as_bytes());
            b.push(0);
            (gimmick::HeaderShape::KeyFirst, b.len())
        };
        b.extend_from_slice(&rest);
        prop_assert_eq!(gimmick::detect_header_shape(&b), Some(shape));
        let h = gimmick::parse_header(&b).expect("a well-formed header parses");
        let want_name = if which == 2 { "" } else { name.as_str() };
        prop_assert_eq!((h.key, h.name.as_str(), h.shape, h.body), (key, want_name, shape, body));
        prop_assert_eq!(h.path.as_deref(), (which != 0).then_some(path.as_str()));
        // Every truncation inside the header is refused, in both shapes.
        for n in 0..body {
            prop_assert!(gimmick::parse_header_as(&b[..n], shape).is_none());
        }
    }

    /// The two content resolvers survive arbitrary bytes and an arbitrary
    /// table name: never a panic, and anything they do return points inside
    /// the image they were given.
    #[test]
    fn manager_slot_resolver_never_panics_and_stays_inside(
        bytes in prop::collection::vec(any::<u8>(), 0..8192),
        name in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        if let Ok(rva) = gimmick::resolve_manager_slot(&bytes, &name) {
            prop_assert!(rva < bytes.len(), "slot rva 0x{:X} outside a {}-byte image", rva, bytes.len());
        }
        const BASE: usize = 0x1_4000_0000;
        if let Ok(va) = gimmick::resolve_record_loader(&bytes, BASE) {
            prop_assert!(va >= BASE);
            prop_assert!(va - BASE < bytes.len());
        }
    }

    /// Every list the scanner reports has a plausible count and fits whole.
    #[test]
    fn output_lists_fit_and_are_bounded(bytes in prop::collection::vec(any::<u8>(), 0..4096)) {
        let lists = gimmick::output_lists(&bytes);
        let mut prev_end = 0usize;
        for (at, count) in lists {
            prop_assert!((1..=MAX_COUNT).contains(&count));
            // Blocks have no fixed length since 26949954; each is at least
            // BLOCK_MIN bytes, so this is a bound, and the blocks' own ends
            // are checked through `output_blocks` below.
            let end = at + 4 + count as usize * BLOCK_MIN;
            prop_assert!(end <= bytes.len());
            prop_assert!(at >= prev_end, "lists must not overlap");
            prev_end = end;
        }
    }

    /// `apply` writes every edit `multiply` produced and nothing else: the only
    /// bytes that change are the eight of each edited `u64`.
    #[test]
    fn multiply_then_apply_touches_only_the_yield_fields(
        bytes in prop::collection::vec(any::<u8>(), 0..4096),
        mult in 1u32..=16,
    ) {
        let edits = gimmick::multiply(&bytes, mult);
        if mult <= 1 {
            prop_assert!(edits.is_empty(), "a multiplier of {} is a no-op", mult);
        }
        let mut copy = bytes.clone();
        prop_assert_eq!(gimmick::apply(&mut copy, &edits), edits.len());
        prop_assert_eq!(copy.len(), bytes.len());

        let mut touched: HashSet<usize> = HashSet::new();
        for e in &edits {
            prop_assert_eq!(e.new, e.old.saturating_mul(u64::from(mult)));
            prop_assert!(e.offset + 8 <= bytes.len());
            prop_assert_eq!(u64::from_le_bytes(bytes[e.offset..e.offset + 8].try_into().unwrap()), e.old);
            prop_assert_eq!(u64::from_le_bytes(copy[e.offset..e.offset + 8].try_into().unwrap()), e.new);
            touched.extend(e.offset..e.offset + 8);
        }
        for (i, (before, after)) in bytes.iter().zip(copy.iter()).enumerate() {
            if !touched.contains(&i) {
                prop_assert_eq!(before, after, "byte {} changed outside an edit", i);
            }
        }
    }

    /// On a record built the way the table stores one, both yields of every
    /// block come out multiplied and nothing else moves.
    #[test]
    fn multiply_scales_every_yield_of_a_well_formed_record(
        key in 2u32..=255,
        name in "[a-z_]{2,20}",
        blocks in prop::collection::vec((2u32..=255, 2u64..=8, 2u64..=8), 1..5),
        mult in 2u32..=16,
    ) {
        let blocks: Vec<(u32, u64, u64)> =
            blocks.into_iter().map(|(i, a, b)| (i, a.min(b), a.max(b))).collect();
        let (rec, at) = record(key, &name, &blocks);
        prop_assert_eq!(gimmick::output_lists(&rec), vec![(at, blocks.len() as u32)]);

        let edits = gimmick::multiply(&rec, mult);
        prop_assert_eq!(edits.len(), blocks.len() * 2);
        let mut copy = rec.clone();
        prop_assert_eq!(gimmick::apply(&mut copy, &edits), edits.len());

        for (n, &(_, min, max)) in blocks.iter().enumerate() {
            let tail = at + 4 + n * BLOCK_MIN + BLOCK_MIN - BLOCK_TAIL;
            for (field, want) in [(TAIL_MIN_AT, min), (TAIL_MAX_AT, max)] {
                let o = tail + field;
                let got = u64::from_le_bytes(copy[o..o + 8].try_into().unwrap());
                // `multiply` saturates; these values are far from the ceiling,
                // so the saturating product is the plain one.
                prop_assert_eq!(got, want.saturating_mul(u64::from(mult)));
                prop_assert_eq!(got, want * u64::from(mult));
            }
        }
    }

    /// `output_blocks` is the read-only view of exactly the blocks `multiply`
    /// edits: same blocks, same order, and the pair of edits for block `n` is
    /// its two scalars at their two offsets, carrying its two vanilla values.
    /// That correspondence is what the live re-apply path stands on - it
    /// rebuilds the edit from a remembered block long after the bytes are gone.
    #[test]
    fn output_blocks_are_the_blocks_multiply_edits(
        bytes in prop::collection::vec(any::<u8>(), 0..4096),
        mult in 2u32..=16,
    ) {
        let blocks = gimmick::output_blocks(&bytes);
        let edits = gimmick::multiply(&bytes, mult);
        prop_assert_eq!(edits.len(), blocks.len() * 2);

        let mut prev_end = 0usize;
        for (n, b) in blocks.iter().enumerate() {
            // Inside the buffer, whole, and never overlapping the block before.
            let t = b.min_at - TAIL_MIN_AT;
            prop_assert!(b.offset >= prev_end);
            prop_assert!(t >= b.offset + BLOCK_MIN - BLOCK_TAIL);
            prop_assert!(t + BLOCK_TAIL <= bytes.len());
            prev_end = t + BLOCK_TAIL;

            // The signature keeps both copies of the item id in step, so the
            // one in the tail is the one at ITEM_AT. Before 2026-09-12 both
            // constants pointed at a zero pad and this held vacuously; it is a
            // real cross-check now.
            let tail = u32::from_le_bytes(bytes[t + TAIL_ITEM_AT..t + TAIL_ITEM_AT + 4].try_into().unwrap());
            let head = u32::from_le_bytes(
                bytes[b.offset + ITEM_AT..b.offset + ITEM_AT + 4].try_into().unwrap());
            prop_assert_eq!(b.item, tail);
            prop_assert_eq!(b.item, head);
            prop_assert!(1 <= b.min && b.min <= b.max && b.max <= gimmick::MAX_QTY);

            let (lo, hi) = (&edits[n * 2], &edits[n * 2 + 1]);
            prop_assert_eq!(lo.offset, b.min_at);
            prop_assert_eq!(hi.offset, b.min_at + 8);
            prop_assert_eq!(lo.old, b.min);
            prop_assert_eq!(hi.old, b.max);
            prop_assert_eq!(lo.new, b.min.saturating_mul(u64::from(mult)));
            prop_assert_eq!(hi.new, b.max.saturating_mul(u64::from(mult)));
        }
    }
}

// ---------------------------------------------------------------------------
// gimmick: the accessor tail, the loader call, the stream fill
// ---------------------------------------------------------------------------

/// One loader call in the grammar `parse_loader_call` reads, built from its
/// choices: the `lea r9,[rbp+d8]` displacement, the index load (0 none, 1
/// movzx, 2 movzx byte, 3 mov) with its REX (`44`/`45`) and source register,
/// and the source registers of `mov rdx` and `mov rcx` with their REX
/// (`48`/`49`). Returns the bytes and the offset of the `E8`.
fn loader_call(r9: u8, index: u8, rex_b: bool, src: u8, rdx: u8, rcx: u8) -> (Vec<u8>, usize) {
    let mut b = vec![0x4C, 0x8D, 0x4D, r9];
    let rex = if rex_b { 0x45 } else { 0x44 };
    match index % 4 {
        1 => b.extend_from_slice(&[rex, 0x0F, 0xB7, 0xC0 | (src & 7)]),
        2 => b.extend_from_slice(&[rex, 0x0F, 0xB6, 0xC0 | (src & 7)]),
        3 => b.extend_from_slice(&[rex, 0x8B, 0xC0 | (src & 7)]),
        _ => {}
    }
    b.extend_from_slice(&[0x48 | (rdx >> 3 & 1), 0x8B, 0xD0 | (rdx & 7)]);
    b.extend_from_slice(&[0x48 | (rcx >> 3 & 1), 0x8B, 0xC8 | (rcx & 7)]);
    let e8 = b.len();
    b.push(0xE8);
    (b, e8)
}

/// The stream fill `parse_stream_fill` reads, synthesised: the buffer and size
/// off one holder (`holder` 1 = rcx, 2 = rdx, 3 = rbx), the cursor in one of
/// two load forms (`form` 0 `[rdx+4]`, 1 `[rdx+r15+4]`), each store at
/// `[rbp + r9 + offset]`, `nop` filler of the given lengths in front of each
/// pair.
fn stream_fill(holder: u8, form: u8, r9: i8, offs: [u8; 3], pad: [usize; 3]) -> Vec<u8> {
    let at = |o: u8| (i16::from(r9) + i16::from(o)) as i8 as u8;
    let mut b = vec![0x90; pad[0]];
    b.extend_from_slice(&[0x48, 0x8B, holder, 0x48, 0x89, 0x45, at(offs[0])]);
    b.extend(std::iter::repeat_n(0x90, pad[1]));
    b.extend_from_slice(&[0x8B, 0x40 | holder, 0x0C, 0x89, 0x45, at(offs[1])]);
    b.extend(std::iter::repeat_n(0x90, pad[2]));
    match form % 3 {
        0 => b.extend_from_slice(&[0x8B, 0x42, 0x04, 0x89, 0x45, at(offs[2])]),
        1 => b.extend_from_slice(&[0x42, 0x8B, 0x44, 0x3A, 0x04, 0x89, 0x45, at(offs[2])]),
        // 26949954: a zeroed register stored, `nop; mov [rbp+d8],edi`.
        _ => b.extend_from_slice(&[0x90, 0x89, 0x7D, at(offs[2])]),
    }
    b
}

proptest! {
    #![proptest_config(cfg())]

    /// The tail parser never panics, and what it accepts is the one shape
    /// with the `E8` exactly where it says.
    #[test]
    fn accessor_tail_parse_is_exact(bytes in prop::collection::vec(any::<u8>(), 0..16)) {
        if let Some((tail, e8)) = gimmick::parse_accessor_tail(&bytes) {
            prop_assert_eq!(bytes.get(e8), Some(&0xE8));
            let gimmick::AccessorTail::RbpDisp8(d) = tail;
            prop_assert_eq!(e8, 4);
            prop_assert_eq!(&bytes[..4], &[0x48, 0x8D, 0x4D, d][..]);
        }
    }

    /// The tail round-trips for every displacement, whatever follows.
    #[test]
    fn accessor_tails_round_trip(d in any::<u8>(), rest in prop::collection::vec(any::<u8>(), 0..8)) {
        let mut b = vec![0x48, 0x8D, 0x4D, d, 0xE8];
        b.extend_from_slice(&rest);
        prop_assert_eq!(gimmick::parse_accessor_tail(&b), Some((gimmick::AccessorTail::RbpDisp8(d), 4)));
    }

    /// The catch site's actor-register parser never panics, only ever names
    /// a callee-saved register, and only accepts a `mov r64,[base+0x68]`
    /// (after an optional `nop`).
    #[test]
    fn catch_actor_register_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..10)) {
        if let Some(r) = desert_core::creature::catch_actor_register(&bytes) {
            prop_assert!(matches!(r, 3 | 5 | 6 | 7 | 12..=15), "register {}", r);
            let b = if bytes[0] == 0x90 { &bytes[1..] } else { &bytes[..] };
            prop_assert_eq!(b[0] & 0xF8, 0x48);
            prop_assert_eq!(b[1], 0x8B);
            prop_assert!(b[3] == 0x68 || (b[3] == 0x24 && b[4] == 0x68));
        }
    }

    /// The loader-call parser never panics on arbitrary bytes, and whatever it
    /// accepts starts with `lea r9,[rbp+d8]` and has its `E8` in range.
    #[test]
    fn loader_call_parse_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..40)) {
        if let Some(c) = gimmick::parse_loader_call(&bytes) {
            prop_assert_eq!(&bytes[..3], &[0x4C, 0x8D, 0x4D][..]);
            prop_assert_eq!(c.r9_disp, bytes[3] as i8);
            prop_assert_eq!(bytes.get(c.call_at), Some(&0xE8));
            prop_assert!((10..=14).contains(&c.call_at), "E8 at {}", c.call_at);
        }
    }

    /// Every grammar shape round-trips: built from its choices, it parses
    /// back to the same choices and the same `E8` offset, whatever follows;
    /// and every truncation before the `E8` is refused.
    #[test]
    fn loader_calls_round_trip(
        r9 in any::<u8>(),
        index in 0u8..4,
        rex_b in any::<bool>(),
        src in 0u8..8,
        rdx in 0u8..16,
        rcx in 0u8..16,
        rest in prop::collection::vec(any::<u8>(), 0..8),
    ) {
        let (mut b, e8) = loader_call(r9, index, rex_b, src, rdx, rcx);
        b.extend_from_slice(&rest);
        let want_index = match index {
            1 => gimmick::IndexLoad::Movzx,
            2 => gimmick::IndexLoad::MovzxByte,
            3 => gimmick::IndexLoad::Mov,
            _ => gimmick::IndexLoad::None,
        };
        prop_assert_eq!(
            gimmick::parse_loader_call(&b),
            Some(gimmick::LoaderCall { index: want_index, r9_disp: r9 as i8, call_at: e8 })
        );
        for n in 0..=e8 {
            prop_assert_eq!(gimmick::parse_loader_call(&b[..n]), None);
        }
    }

    /// The stream-fill parser never panics on arbitrary bytes, and whatever it
    /// accepts is three stores at or past the object's start, inside a disp8.
    #[test]
    fn stream_fill_parse_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..160), r9 in any::<i8>()) {
        if let Some(f) = gimmick::parse_stream_fill(&bytes, r9) {
            let l = f.layout;
            for o in [l.buf, l.size, l.cursor] {
                prop_assert!(i64::from(o) + i64::from(r9) <= 0x7F, "{l:?} r9 {r9}");
            }
        }
    }

    /// Every synthesised fill round-trips to the offsets it was built from,
    /// whichever holder and cursor form it uses, for any r9 displacement that
    /// keeps the stores inside a disp8.
    #[test]
    fn stream_fills_round_trip(
        holder in 1u8..4,
        form in 0u8..3,
        r9 in -0x40i8..0x3F,
        offs in prop::array::uniform3(0u8..0x40),
        pad in prop::array::uniform3(0usize..12),
    ) {
        // Three real fields: the size and the cursor are distinct and outside
        // the buffer pointer's eight bytes.
        prop_assume!(offs[1] != offs[2]);
        prop_assume!(!(offs[0]..offs[0] + 8).contains(&offs[1]) && !(offs[0]..offs[0] + 8).contains(&offs[2]));
        let b = stream_fill(holder, form, r9, offs, pad);
        let cursor = if form < 2 { gimmick::CursorFill::FileOffset } else { gimmick::CursorFill::Register };
        prop_assert_eq!(
            gimmick::parse_stream_fill(&b, r9),
            Some(gimmick::StreamFill {
                layout: gimmick::StreamLayout { buf: offs[0].into(), size: offs[1].into(), cursor: offs[2].into() },
                cursor,
            })
        );
        // Shifting the object's start past a store takes that field away.
        let lowest = offs.iter().min().copied().unwrap_or(0);
        prop_assert_eq!(gimmick::parse_stream_fill(&b, (i16::from(r9) + i16::from(lowest) + 1) as i8), None);
    }

    /// A scan of arbitrary bytes never panics, its census stays inside the
    /// image, and every site it reports has its file-load `E8` where it says.
    #[test]
    fn accessor_census_stays_inside(bytes in prop::collection::vec(any::<u8>(), 0..4096)) {
        let sites = gimmick::AccessorSites::scan(&bytes, Some(0x1_4000_0000)).expect("patterns parse");
        for g in sites.getters() {
            prop_assert!(g.at < bytes.len() && g.accessor < bytes.len());
            prop_assert!(g.slot().map_or(true, |s| s < bytes.len()));
            prop_assert!(g.votes.iter().all(|&(s, n)| s < bytes.len() && n > 0));
        }
        for r in sites.census(&bytes).expect("same image") {
            prop_assert!(r.site.call_at < bytes.len());
            prop_assert_eq!(bytes.get(r.site.call_at), Some(&0xE8));
            prop_assert!(r.site.at >= r.site.func && r.site.at - r.site.func <= gimmick::HEAD_WINDOW);
            if let Ok((load, slot)) = r.slot {
                prop_assert!(load < bytes.len() && slot < bytes.len());
            }
            if let Ok((b, c, target)) = r.loader {
                prop_assert!(b >= r.site.call_at && b - r.site.call_at < gimmick::B_WINDOW);
                prop_assert!(target < bytes.len());
                prop_assert_eq!(bytes.get(b + c.call_at), Some(&0xE8));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// pe
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// Arbitrary bytes are rejected, not parsed off the end.
    #[test]
    fn pe_parse_and_layout_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..8192)) {
        if let Some(h) = pe::parse(&bytes) {
            if let Some(img) = pe::file_to_image(&bytes) {
                prop_assert_eq!(img.len(), h.size_of_image as usize);
            }
        }
    }

    /// A parseable PE whose section table is nonsense still lays out: every
    /// out-of-range or overflowing section is skipped, not copied.
    #[test]
    fn pe_layout_survives_a_hostile_section_table(
        image_base in any::<u64>(),
        size_of_image in 0u32..0x20000,
        sections in prop::collection::vec(
            (any::<u32>(), any::<u32>(), any::<u32>(), any::<u32>()), 0..6),
    ) {
        let f = pe_file(image_base, size_of_image, &sections);
        let h = pe::parse(&f).expect("the synthetic headers parse");
        prop_assert_eq!(h.image_base, image_base);
        prop_assert_eq!(h.sections.len(), sections.len());
        let img = pe::file_to_image(&f).expect("layout of a parseable file");
        prop_assert_eq!(img.len(), size_of_image as usize);
    }
}

// ---------------------------------------------------------------------------
// rtti
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// The three RTTI scanners walk arbitrary image bytes without panicking and
    /// only ever report offsets inside the image.
    #[test]
    fn rtti_scanners_stay_inside_the_image(
        img in prop::collection::vec(any::<u8>(), 0..4096),
        name in "[.@?A-Za-z0-9]{0,12}",
        td_rva in 0usize..4096,
        image_base in any::<u64>(),
        col_rva in 0usize..4096,
    ) {
        for td in rtti::find_type_descriptors(&img, &name) {
            prop_assert!(td + 0x10 < img.len());
        }
        for col in rtti::find_object_locators(&img, td_rva) {
            prop_assert!(col + 24 <= img.len());
        }
        let _ = rtti::find_vtables(&img, image_base, col_rva);
        let _ = rtti::vtables_for_class(&img, image_base, &name);
    }
}

// ---------------------------------------------------------------------------
// pattern
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// Any string is either a pattern or a `None`, never a panic.
    #[test]
    fn pattern_parse_never_panics(text in ".{0,64}") {
        prop_assert_eq!(Pattern::parse(&text).is_some(), tokens(&text).is_some());
    }

    /// `find_all` honours its limit and every hit is a real match: in range, and
    /// equal to the pattern on each of its literal positions.
    #[test]
    fn pattern_find_all_respects_limit_and_hits_match(
        toks in prop::collection::vec(prop::option::of(any::<u8>()), 1..12),
        hay in prop::collection::vec(any::<u8>(), 0..512),
        limit in 0usize..8,
    ) {
        let text = pattern_text(&toks);
        let Some(p) = Pattern::parse(&text) else { return Ok(()) };
        let hits = p.find_all(&hay, limit);
        prop_assert!(hits.len() <= limit);
        for &o in &hits {
            prop_assert!(o < hay.len());
            prop_assert!(o + p.len() <= hay.len());
            for (i, t) in toks.iter().enumerate() {
                if let Some(want) = t {
                    prop_assert_eq!(hay[o + i], *want, "hit {} differs at +{}", o, i);
                }
            }
        }
    }

    /// The anchored scan finds exactly what a naive offset-by-offset scan finds.
    #[test]
    fn pattern_find_all_agrees_with_a_naive_scan(
        toks in prop::collection::vec(prop::option::of(0u8..4), 1..8),
        hay in prop::collection::vec(0u8..4, 0..400),
    ) {
        let text = pattern_text(&toks);
        let Some(p) = Pattern::parse(&text) else { return Ok(()) };
        let naive: Vec<usize> = (0..hay.len().saturating_sub(toks.len() - 1))
            .filter(|&o| toks.iter().enumerate().all(|(i, t)| t.is_none_or(|w| hay[o + i] == w)))
            .collect();
        prop_assert_eq!(p.find_all(&hay, usize::MAX), naive.clone());
        prop_assert_eq!(p.find_all(&hay, 3), naive.iter().copied().take(3).collect::<Vec<_>>());
    }

    /// The whole point of the one-pass scan: a table of patterns walked
    /// together reports exactly what each of them reports walked alone. The
    /// bytes are drawn from a tiny alphabet so hits are common and anchors
    /// collide, which is where a shared-lane mistake would show.
    #[test]
    fn pattern_multi_agrees_with_one_pattern_at_a_time(
        texts in prop::collection::vec(
            prop::collection::vec(prop::option::of(0u8..4), 1..6),
            0..6,
        ),
        hay in prop::collection::vec(0u8..4, 0..400),
        limit in 0usize..5,
    ) {
        let pats: Vec<Pattern> =
            texts.iter().filter_map(|t| Pattern::parse(&pattern_text(t))).collect();
        let all = pattern::find_all_multi(&pats, &hay, limit);
        let unique = pattern::find_unique_multi(&pats, &hay);
        prop_assert_eq!(all.len(), pats.len());
        prop_assert_eq!(unique.len(), pats.len());
        for (i, p) in pats.iter().enumerate() {
            prop_assert_eq!(&all[i], &p.find_all(&hay, limit), "pattern {}", i);
            prop_assert_eq!(&unique[i], &p.find_unique(&hay), "pattern {}", i);
        }
    }

    /// The same agreement over a *skewed* alphabet and a haystack long enough
    /// to be sampled many times, which is what makes the scan's choice of
    /// anchor (the rarest literal, not the first) a real choice: `48` is the
    /// filler here the way the REX.W prefix is in the game image, so patterns
    /// routinely start on the commonest byte and must anchor elsewhere. Under a
    /// flat alphabet every byte ranks alike and this path is never taken.
    #[test]
    fn pattern_multi_agrees_on_a_skewed_alphabet(
        texts in prop::collection::vec(
            prop::collection::vec(
                prop::option::of(prop_oneof![3 => Just(0x48u8), 1 => 0u8..4]),
                1..7,
            ),
            0..6,
        ),
        hay in prop::collection::vec(prop_oneof![9 => Just(0x48u8), 1 => 0u8..4], 1000..6000),
        limit in 0usize..5,
    ) {
        let pats: Vec<Pattern> =
            texts.iter().filter_map(|t| Pattern::parse(&pattern_text(t))).collect();
        let all = pattern::find_all_multi(&pats, &hay, limit);
        let unique = pattern::find_unique_multi(&pats, &hay);
        prop_assert_eq!(all.len(), pats.len());
        prop_assert_eq!(unique.len(), pats.len());
        for (i, p) in pats.iter().enumerate() {
            prop_assert_eq!(&all[i], &p.find_all(&hay, limit), "pattern {}", i);
            prop_assert_eq!(&unique[i], &p.find_unique(&hay), "pattern {}", i);
        }
    }

    /// Arbitrary patterns over arbitrary bytes: never a panic, every reported
    /// hit is a real match inside the haystack, and no list exceeds the limit.
    #[test]
    fn pattern_multi_never_panics_and_hits_match(
        texts in prop::collection::vec(
            prop::collection::vec(prop::option::of(any::<u8>()), 1..12),
            0..80,
        ),
        hay in prop::collection::vec(any::<u8>(), 0..512),
        limit in 0usize..4,
    ) {
        let kept: Vec<(Vec<Option<u8>>, Pattern)> = texts
            .into_iter()
            .filter_map(|t| Pattern::parse(&pattern_text(&t)).map(|p| (t, p)))
            .collect();
        let pats: Vec<Pattern> = kept.iter().map(|(_, p)| p.clone()).collect();
        let all = pattern::find_all_multi(&pats, &hay, limit);
        prop_assert_eq!(all.len(), kept.len());
        for (hits, (toks, p)) in all.iter().zip(&kept) {
            prop_assert!(hits.len() <= limit);
            prop_assert!(hits.windows(2).all(|w| w[0] < w[1]));
            for &o in hits {
                prop_assert!(o + p.len() <= hay.len());
                for (i, t) in toks.iter().enumerate() {
                    if let Some(want) = t {
                        prop_assert_eq!(hay[o + i], *want, "hit {} differs at +{}", o, i);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ini
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// Any text tokenises, and every pair really came from a `key=value` line.
    #[test]
    fn ini_lines_and_key_names_never_panic(text in ".{0,256}") {
        for line in ini::lines(&text) {
            if let ini::Line::Pair(k, v) = line {
                prop_assert_eq!(k, k.trim());
                prop_assert_eq!(v, v.trim());
                prop_assert!(!k.contains('='));
            }
        }
        let _ = ini::vk_from_name(&text);
        let _ = ini::parse_bool(&text);
    }

    /// One subsystem's view of the shared ini is a subset of the whole file's:
    /// every pair `lines_in_section` yields is a pair `lines` yields too, in
    /// the same order, and asking for a section is never a panic whatever the
    /// text or the name.
    #[test]
    fn ini_lines_in_section_never_panics_and_is_a_subset(
        text in "(?s).{0,256}",
        name in "(?s)[A-Za-z\\[\\] ]{0,8}",
    ) {
        let all: Vec<_> = ini::lines(&text).collect();
        let mut from = 0;
        for line in ini::lines_in_section(&text, &name) {
            if let ini::Line::Pair(k, v) = &line {
                prop_assert_eq!(*k, k.trim());
                prop_assert!(!k.contains('='));
                prop_assert_eq!(*v, v.trim());
            }
            // the same line, at or after the position the last one was found:
            // scoping only ever drops lines, it never reorders or invents one
            let at = all.iter().skip(from).position(|l| *l == line);
            let Some(at) = at else {
                return Err(TestCaseError::fail(format!("{line:?} is not a line of the file")));
            };
            from += at + 1;
        }
        // and a section no file can declare is empty rather than the whole
        // file: a header is one trimmed line, so its name never has a newline
        let impossible = ini::lines_in_section(&text, "no such\nsection").next();
        prop_assert!(impossible.is_none());
    }
}

// ---------------------------------------------------------------------------
// schema
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// Every kind takes arbitrary value text without panicking, and what it
    /// gives back it accepts again.
    #[test]
    fn kind_normalize_never_panics(
        text in "(?s).{0,64}",
        (default, min, max) in (any::<i64>(), any::<i64>(), any::<i64>()),
        (fdefault, fmin, fmax) in (any::<f32>(), any::<f32>(), any::<f32>()),
    ) {
        let kinds = [
            Kind::Bool { default: default > 0 },
            Kind::Int { default, min, max, step: 1, slider: false, format: None },
            Kind::Float { default: fdefault, min: fmin, max: fmax, format: None },
            Kind::Choice { default: text.clone(), options: vec![text.clone(), "a".to_string()] },
            Kind::Key { default: "F10".to_string() },
        ];
        for kind in &kinds {
            let _ = kind.default_text();
            if let Some(once) = kind.normalize(&text) {
                prop_assert_eq!(kind.normalize(&once), Some(once.clone()));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ini::entries
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(cfg())]

    /// `entries` is `lines` plus the section headers: every entry that is not a
    /// header is the line `lines` reports at that position, in the same order.
    #[test]
    fn ini_entries_agree_with_lines(text in "(?s).{0,256}") {
        let mut want = ini::lines(&text);
        let mut sections = 0;
        for entry in ini::entries(&text) {
            match entry {
                ini::Entry::Section(name) => {
                    prop_assert_eq!(name, name.trim());
                    prop_assert!(!name.contains('\n'));
                    sections += 1;
                }
                ini::Entry::Pair(k, v) => {
                    prop_assert_eq!(k, k.trim());
                    prop_assert!(!k.contains('='));
                    prop_assert_eq!(want.next(), Some(ini::Line::Pair(k, v)));
                }
                ini::Entry::Bad(why) => prop_assert_eq!(want.next(), Some(ini::Line::Bad(why))),
            }
        }
        prop_assert_eq!(want.next(), None);
        prop_assert_eq!(ini::entries(&text).count(), ini::lines(&text).count() + sections);
    }

    /// Every name the picker lists resolves, and canonicalising is idempotent.
    #[test]
    fn key_names_resolve_and_canonicalise(text in "(?s).{0,32}") {
        for name in ini::key_names() {
            prop_assert!(ini::vk_from_name(name).is_some());
        }
        if let Some(canon) = ini::canonical_key_name(&text) {
            prop_assert!(ini::key_names().contains(&canon.as_str()));
            prop_assert_eq!(ini::canonical_key_name(&canon), Some(canon.clone()));
        }
    }
}

// ---------------------------------------------------------------------------
// log: the tag comes from the call site's crate
// ---------------------------------------------------------------------------

/// The constant `desert_core::log!` expands to. An integration test is its own
/// crate, which is exactly what makes this file able to prove the trick the
/// merge rests on - see `log_lines_carry_the_call_sites_tag`.
pub const LOG_TAG: &str = "props";

/// `log!` expands to `crate::LOG_TAG`, and `crate::` inside a `macro_rules!`
/// body resolves where the macro is **invoked**, not where it is defined. So
/// the line this writes must be tagged `props`, this crate's own constant, and
/// not `core`, `desert-core`'s. That is the whole reason the merge needs no
/// changes at the hundreds of existing `crate::log!` call sites: each plugin
/// crate declares its tag once and every line it writes picks it up.
///
/// Not a property (there is nothing to vary), but this is the only test crate
/// `desert-core` has, and the claim is only checkable from outside the crate.
#[test]
fn log_lines_carry_the_call_sites_tag() {
    const NAME: &str = "desert-core-props-test.log";
    let path = desert_core::log::exe_dir().join(NAME);
    desert_core::log::init(NAME);
    let _ = std::fs::remove_file(&path);

    desert_core::log!("marker {}", 7);

    let text = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(text.contains("[props] marker 7"), "{text:?}");
    assert!(!text.contains("[core]"), "the macro must not use desert-core's own tag: {text:?}");
    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// dispatch_walk / walk: the record walks the dispatch loader hooks run on a
// game thread over bytes straight off the disk
// ---------------------------------------------------------------------------

use desert_core::dispatch_walk::{self, fixture, fixture::MissionSpec};
use desert_core::walk;

/// Every offset a successful walk hands back is a whole field inside the
/// record, and the walk ended exactly: the record minus its last byte, and
/// plus one more, both fail.
fn node_offsets_hold(rec: &[u8], key: u32, index: usize) -> Result<(), TestCaseError> {
    let Ok(node) = dispatch_walk::faction_node(rec, key, index) else { return Ok(()) };
    for m in &node.missions {
        for at in [m.duration.map(|d| d.at), Some(m.min_operators.at), Some(m.skill_req.at)].into_iter().flatten() {
            prop_assert!(at + 4 <= rec.len(), "a u32 at {} of {}", at, rec.len());
        }
    }
    if let Some((_, short)) = rec.split_last() {
        prop_assert!(dispatch_walk::faction_node(short, key, index).is_err(), "a walk that ends early");
    }
    let mut long = rec.to_vec();
    long.push(0);
    prop_assert!(dispatch_walk::faction_node(&long, key, index).is_err(), "a walk that ignores a trailing byte");
    Ok(())
}

fn row_offsets_hold(rec: &[u8], key: u32, index: usize) -> Result<(), TestCaseError> {
    let Ok(row) = dispatch_walk::dropset(rec, key, index) else { return Ok(()) };
    prop_assert!(row.entries.len() <= row.declared);
    for (slot, e) in &row.entries {
        prop_assert!(*slot < row.declared);
        prop_assert!(e.min.at + 8 <= rec.len() && e.max.at + 8 <= rec.len());
        prop_assert_eq!(e.max.at, e.min.at + 8);
    }
    if let Some((_, short)) = rec.split_last() {
        prop_assert!(dispatch_walk::dropset(short, key, index).is_err());
    }
    let mut long = rec.to_vec();
    long.push(0);
    prop_assert!(dispatch_walk::dropset(&long, key, index).is_err());
    Ok(())
}

proptest! {
    #![proptest_config(cfg())]

    /// Arbitrary bytes, with a prefix that passes (so the walks get past
    /// their first check): never a panic, and whatever succeeds holds.
    #[test]
    fn the_record_walks_never_panic_on_arbitrary_bytes(tail in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let mut rec = 7u32.to_le_bytes().to_vec();
        rec.extend_from_slice(&3u32.to_le_bytes());
        rec.extend_from_slice(&tail);
        node_offsets_hold(&rec, 7, 3)?;
        row_offsets_hold(&rec, 7, 3)?;
        let mut r = walk::Cursor::new(&tail, 0);
        let _ = walk::cond_node(&mut r, 0, &mut |_| {});
        prop_assert!(r.at() <= tail.len());
        let mut r = walk::Cursor::new(&tail, 0);
        let _ = walk::drop_entry(&mut r);
        prop_assert!(r.at() <= tail.len());
    }

    /// Valid records with one byte overwritten (any byte, any value): never a
    /// panic, and a walk that still succeeds still holds its offsets inside
    /// the record and ends exactly.
    #[test]
    fn a_corrupted_record_never_panics_and_never_lies(
        missions in proptest::collection::vec((1u32..5000, 0u32..2000, 0u32..20, 0u32..70000, any::<bool>()), 0..4),
        entries in proptest::collection::vec((any::<bool>(), 0u8..7, 0i64..10000, 0i64..50, 0i64..50), 0..6),
        at in any::<usize>(),
        value in any::<u8>(),
    ) {
        let specs: Vec<MissionSpec> = missions
            .iter()
            .map(|&(key, duration, min_operators, skill_req, condition)| MissionSpec {
                key, duration, min_operators, skill_req, reward: 0, condition,
            })
            .collect();
        let mut node = fixture::faction_node(11, 2, &specs);
        prop_assert!(dispatch_walk::faction_node(&node, 11, 2).is_ok(), "the fixture walks");
        node_offsets_hold(&node, 11, 2)?;
        let i = at % node.len();
        if let Some(b) = node.get_mut(i) {
            *b = value;
        }
        node_offsets_hold(&node, 11, 2)?;

        let mut row = fixture::dropset(5, 9, &entries);
        prop_assert!(dispatch_walk::dropset(&row, 5, 9).is_ok(), "the fixture walks");
        row_offsets_hold(&row, 5, 9)?;
        let i = at % row.len();
        if let Some(b) = row.get_mut(i) {
            *b = value;
        }
        row_offsets_hold(&row, 5, 9)?;
    }
}
