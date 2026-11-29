//! Resource-output blocks in a `gimmickinfo` record, found the way the plugin
//! finds the ones it multiplies.
//!
//! A port of `desert_core::gimmick::{block_ok, output_lists}`, both equality
//! clauses included, plus the loose variant (the pad clause dropped) that
//! `items --loose` and `gen-collect-names` use to say what the plugin cannot
//! see. `crates/tools/` does not depend on `desert-core`, deliberately, so this
//! is the one copy the tools share: `gen-collect-names` decides which records
//! are rows with it, `items` walks the whole body with it, and `dmm-pack`
//! writes the pack's edits from it. Keep it in step with
//! `crates/desert-core/src/gimmick.rs`; `just test-game`'s pack oracle
//! (`multiply_reproduces_the_dmm_pack_edits`) is what fails when the two part.
//!
//! ```text
//! list    u32 count (1..=64), then count x block
//! block   +0   u8  flag = 1           (the element's present byte)
//!         +1   u32 item id            \ i64 keyRaw
//!         +5   u32 pad (0)            /
//!         +9   u8  kind
//!         +10  three conditions       ownerCondition, playerCondition,
//!                                     gimmickCachedTargetCondition: one zero
//!                                     byte each when absent, a condition tree
//!                                     when present (`gimmick_walk::opt_cond`)
//!         t    u32 dropTagNameHash    t = +13 with no condition
//!         t+4  i64 weight, t+12 i64 subPercent
//!         t+20 u64 minimum, t+28 u64 maximum
//!         t+36 FF FF (enchantLevel)
//!         t+38 u32 item id again
//!         t+42 u32 (the list entry's key field)
//!         t+46 end: 59 bytes with no condition
//! ```
//!
//! History: through 26480954 the block was 68 bytes, 69 on 26636972 (a `u8`
//! after enchantLevel, which 26949954 removed again). Through 26636972 the
//! three conditions were `u32` conditioninfo keys (`+10..+22`), so every block
//! had one length and the detector read fixed offsets (min `+42`, max `+50`,
//! `FF FF` `+58`, the echo `+61`, the key field `+65` on 26636972). 26949954
//! inlined the conditions, so a block with one is as long as its trees: the
//! detector walks them (with the same reader the record walks use) to find
//! `t`. On 26636972 394 of the 904 gather blocks (117 of the 581 lists, the
//! crops: `Wheat_01`, `Barley_01`, ...) had a condition key; with the old
//! fixed offsets 26949954's body yields only the other 464 lists / 474
//! blocks.

use crate::gimmick_walk::{opt_cond, R};

/// Bytes per block with no condition. A block with one is longer; see the
/// module comment.
pub const BLOCK: usize = 59;
/// The item id. It is `+1`, not `+5`: bytes `+5..+8` are zero padding
/// (`docs/findings/2026-09-12-water-wells.md` section 5).
pub const ITEM_AT: usize = 1;
pub const PAD_AT: usize = ITEM_AT + 4;
/// The `u8` drop kind.
pub const KIND_AT: usize = 9;
/// Where the first of the three conditions starts.
pub const CONDITIONS_AT: usize = 10;
/// Offsets from the tail `t` (the byte after the three conditions).
pub const TAIL_MIN: usize = 20;
pub const TAIL_MAX: usize = 28;
pub const TAIL_FF: usize = 36;
pub const TAIL_ITEM: usize = 38;
pub const TAIL_PAD: usize = 42;
pub const TAIL_LEN: usize = 46;
/// The three absent conditions' bytes: where `t` is on most blocks.
pub const BARE_TAIL: usize = CONDITIONS_AT + 3;
/// The offsets on a block with no condition.
pub const MIN_AT: usize = BARE_TAIL + TAIL_MIN;
pub const MAX_AT: usize = BARE_TAIL + TAIL_MAX;
pub const ITEM_TAIL_AT: usize = BARE_TAIL + TAIL_ITEM;
pub const PAD_TAIL_AT: usize = BARE_TAIL + TAIL_PAD;
/// The largest list count the detector accepts.
pub const MAX_COUNT: usize = 64;
/// The largest quantity the detector accepts.
pub const MAX_QTY: u64 = 100_000;

/// Which of the two block detectors a walk uses. A named choice, not a flag.
///
/// Both check the block's shape - flag byte 1 at `+0`, three conditions that
/// read, `FF FF` at `t+36`, a `u64` min/max pair at `t+20`/`t+28` inside
/// `1..=MAX_QTY` - and both require the two copies of the item id at
/// [`ITEM_AT`] and `t+38` to agree. They differ in one clause:
///
/// * `Shipped` also requires [`PAD_AT`] to equal the `u32` at `t+42`, exactly
///   as `desert_core::gimmick::block_ok` does. **This is the population the
///   plugin sees**, and the only one whose yields the gatherer multiplies.
/// * `Loose` drops that clause and keeps everything else. Blocks only it finds
///   carry a list-entry key at `t+42`, and the plugin never edits them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Detector {
    Shipped,
    Loose,
}

impl Detector {
    pub fn name(self) -> &'static str {
        match self {
            Detector::Shipped => "shipped",
            Detector::Loose => "loose",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Detector::Shipped => {
                "both equality clauses, exactly desert_core::gimmick::block_ok - the \
                 population the plugin sees and the gatherer multiplies"
            }
            Detector::Loose => {
                "the item-id clause only; the pad clause dropped. Finds everything the \
                 shipped detector finds plus 16 lists the mod cannot see"
            }
        }
    }

    /// Whether `+5` must equal `t+42`. The whole difference between the two.
    pub fn pad_clause(self) -> bool {
        matches!(self, Detector::Shipped)
    }
}

fn u32_at(buf: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(o..o.checked_add(4)?)?.try_into().ok()?))
}

fn u64_at(buf: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(o..o.checked_add(8)?)?.try_into().ok()?))
}

/// Where a block's tail starts, relative to the block: past its three
/// conditions. `None` when they do not read.
fn tail_of(buf: &[u8], at: usize) -> Option<usize> {
    if *buf.get(at + CONDITIONS_AT)? == 0 && *buf.get(at + CONDITIONS_AT + 1)? == 0 && *buf.get(at + CONDITIONS_AT + 2)? == 0 {
        return Some(BARE_TAIL);
    }
    let mut r = R::new(buf, at + CONDITIONS_AT);
    for _ in 0..3 {
        opt_cond(&mut r, 0).ok()?;
    }
    Some(r.o - at)
}

/// A block's tail offset `t` (relative to its start) when there is a
/// well-formed output block at `at`, per `d`: flag 1, three conditions that
/// read, `FF FF` at `t+36`, the item id equal at `+1` and `t+38`, (Shipped
/// only) the pads at `+5` and `t+42` equal, and `1 <= min <= max <= MAX_QTY`.
pub fn block_tail(buf: &[u8], at: usize, d: Detector) -> Option<usize> {
    if *buf.get(at)? != 1 {
        return None;
    }
    let t = tail_of(buf, at)?;
    let b = buf.get(at..at.checked_add(t + TAIL_LEN)?)?;
    if b[t + TAIL_FF] != 0xFF || b[t + TAIL_FF + 1] != 0xFF {
        return None;
    }
    if b[ITEM_AT..ITEM_AT + 4] != b[t + TAIL_ITEM..t + TAIL_ITEM + 4] {
        return None;
    }
    if d.pad_clause() && b[PAD_AT..PAD_AT + 4] != b[t + TAIL_PAD..t + TAIL_PAD + 4] {
        return None;
    }
    let (lo, hi) = (u64_at(b, t + TAIL_MIN)?, u64_at(b, t + TAIL_MAX)?);
    (1 <= lo && lo <= hi && hi <= MAX_QTY).then_some(t)
}

/// Whether there is a well-formed output block at `at`; see [`block_tail`].
pub fn block_ok(buf: &[u8], at: usize, d: Detector) -> bool {
    block_tail(buf, at, d).is_some()
}

/// The blocks of a list at `at` (`u32` count of 1..=[`MAX_COUNT`], then that
/// many valid blocks back to back): each block's start and tail offset.
fn list_at(buf: &[u8], at: usize, d: Detector) -> Option<Vec<(usize, usize)>> {
    let count = u32_at(buf, at)? as usize;
    if !(1..=MAX_COUNT).contains(&count) {
        return None;
    }
    let mut o = at + 4;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let t = block_tail(buf, o, d)?;
        out.push((o, t));
        o += t + TAIL_LEN;
    }
    Some(out)
}

/// Every resource-output list in `buf`, with its blocks, walked greedily and
/// non-overlapping, exactly as `desert_core::gimmick::output_lists`.
fn lists_with_blocks(buf: &[u8], d: Detector) -> Vec<(usize, Vec<(usize, usize)>)> {
    let mut lists = Vec::new();
    let mut i = 0usize;
    while i + 4 <= buf.len() {
        match list_at(buf, i, d) {
            Some(bs) => {
                let end = bs.last().map_or(i + 4, |&(o, t)| o + t + TAIL_LEN);
                lists.push((i, bs));
                i = end;
            }
            None => i += 1,
        }
    }
    lists
}

/// Every resource-output list in `buf`, as `(offset of its count, block
/// count)`.
pub fn output_lists(buf: &[u8], d: Detector) -> Vec<(usize, usize)> {
    lists_with_blocks(buf, d).into_iter().map(|(o, bs)| (o, bs.len())).collect()
}

/// One block of a record, located: which list and which block it is (both
/// 1-based, in walk order), where it starts in the buffer walked and where
/// its tail starts relative to that (past the conditions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub list: usize,
    pub block: usize,
    pub at: usize,
    pub tail: usize,
}

impl Block {
    pub fn min_at(&self) -> usize {
        self.at + self.tail + TAIL_MIN
    }

    pub fn max_at(&self) -> usize {
        self.at + self.tail + TAIL_MAX
    }

    pub fn item_at(&self) -> usize {
        self.at + ITEM_AT
    }

    pub fn pad_at(&self) -> usize {
        self.at + PAD_AT
    }

    /// The `u32` after the echo: the list entry's key field.
    pub fn entry_key_at(&self) -> usize {
        self.at + self.tail + TAIL_PAD
    }

    /// Bytes of condition trees in this block (0 when it has none).
    pub fn condition_bytes(&self) -> usize {
        self.tail - BARE_TAIL
    }

    /// The block's length in bytes: [`BLOCK`] plus its condition bytes.
    pub fn size(&self) -> usize {
        self.tail + TAIL_LEN
    }
}

/// Every block [`output_lists`] finds in `buf`, in order.
pub fn blocks(buf: &[u8], d: Detector) -> Vec<Block> {
    lists_with_blocks(buf, d)
        .into_iter()
        .enumerate()
        .flat_map(|(li, (_, bs))| {
            bs.into_iter().enumerate().map(move |(k, (at, tail))| Block { list: li + 1, block: k + 1, at, tail })
        })
        .collect()
}

/// The blocks of the list whose count is at `at`, when there is one there
/// (numbered as if it were the first list); `None` otherwise.
pub fn list_blocks(buf: &[u8], at: usize, d: Detector) -> Option<Vec<Block>> {
    let bs = list_at(buf, at, d)?;
    Some(bs.into_iter().enumerate().map(|(k, (o, tail))| Block { list: 1, block: k + 1, at: o, tail }).collect())
}

/// Every list with its blocks, as `(offset of its count, blocks)`.
pub fn lists(buf: &[u8], d: Detector) -> Vec<(usize, Vec<Block>)> {
    lists_with_blocks(buf, d)
        .into_iter()
        .enumerate()
        .map(|(li, (o, bs))| {
            let blocks = bs
                .into_iter()
                .enumerate()
                .map(|(k, (at, tail))| Block { list: li + 1, block: k + 1, at, tail })
                .collect();
            (o, blocks)
        })
        .collect()
}

/// What one record pays: its sorted, distinct item ids and how many lists
/// they came from.
pub fn record_pays(rec: &[u8], d: Detector) -> (Vec<u32>, usize) {
    let lists = lists(rec, d);
    let mut items: Vec<u32> =
        lists.iter().flat_map(|(_, bs)| bs.iter().map(|b| b.item_at())).filter_map(|o| u32_at(rec, o)).collect();
    items.sort_unstable();
    items.dedup();
    (items, lists.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One block paying `item` with `cond` as its middle condition's bytes
    /// (empty: absent).
    fn block(item: u32, cond: &[u8]) -> Vec<u8> {
        let mut b = vec![1u8];
        b.extend_from_slice(&item.to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        b.push(0); // kind
        b.push(0); // ownerCondition absent
        if cond.is_empty() {
            b.push(0);
        } else {
            b.extend_from_slice(cond);
        }
        b.push(0); // gimmickCachedTargetCondition absent
        b.extend_from_slice(&[0; 4]); // dropTagNameHash
        b.extend_from_slice(&1_000_000i64.to_le_bytes());
        b.extend_from_slice(&0i64.to_le_bytes());
        b.extend_from_slice(&5u64.to_le_bytes());
        b.extend_from_slice(&5u64.to_le_bytes());
        b.extend_from_slice(&[0xFF, 0xFF]);
        b.extend_from_slice(&item.to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        b
    }

    /// One synthetic output list: a `u32` count then `count` bare blocks
    /// paying `item`.
    fn list(count: usize, item: u32) -> Vec<u8> {
        let mut v = (count as u32).to_le_bytes().to_vec();
        for _ in 0..count {
            v.extend_from_slice(&block(item, &[]));
        }
        v
    }

    /// `u8 present, u8 present`, the leaf CompleteQuest(1000017) (subtype
    /// 0x46: a u32 and the shared +0x98 reader, absent), three tail bytes.
    const COND: [u8; 13] = [1, 1, 3, 0x46, 0, 0x11, 0x42, 0x0F, 0, 0, 0, 0, 1];

    #[test]
    fn a_bare_block_is_fifty_nine_bytes() {
        assert_eq!(block(1, &[]).len(), BLOCK);
        assert_eq!((MIN_AT, MAX_AT, ITEM_TAIL_AT, PAD_TAIL_AT), (33, 41, 51, 55));
    }

    #[test]
    fn a_block_with_a_condition_is_longer_by_its_tree() {
        let mut buf = (2u32).to_le_bytes().to_vec();
        buf.extend_from_slice(&block(1000231, &COND));
        let second = buf.len();
        buf.extend_from_slice(&block(1000231, &[]));
        let got = blocks(&buf, Detector::Shipped);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].at, got[0].tail, got[0].condition_bytes()), (4, BARE_TAIL + 12, 12));
        assert_eq!((got[1].at, got[1].tail), (second, BARE_TAIL));
        assert_eq!(u64_at(&buf, got[0].min_at()), Some(5));
        assert_eq!(got[0].size(), BLOCK + 12);
    }

    #[test]
    fn output_lists_are_greedy_and_non_overlapping() {
        let mut buf = vec![0u8; 16];
        buf.extend_from_slice(&list(2, 22008));
        buf.extend_from_slice(&[0u8; 8]);
        let found = output_lists(&buf, Detector::Shipped);
        assert_eq!(found, vec![(16, 2)]);
    }

    #[test]
    fn a_block_needs_its_flag_and_its_ff_ff() {
        let mut buf = vec![0u8; 8];
        buf.extend_from_slice(&list(1, 1));
        let at = 12;
        assert!(block_ok(&buf, at, Detector::Shipped));
        buf[at] = 0;
        assert!(!block_ok(&buf, at, Detector::Shipped), "flag byte is what makes the block selective");
        buf[at] = 1;
        buf[at + BARE_TAIL + TAIL_FF] = 0;
        assert!(!block_ok(&buf, at, Detector::Shipped));
    }

    #[test]
    fn a_block_needs_one_le_min_le_max_le_max_qty() {
        let mut buf = vec![0u8; 8];
        buf.extend_from_slice(&list(1, 1));
        let at = 12;
        buf[at + MIN_AT..at + MIN_AT + 8].copy_from_slice(&0u64.to_le_bytes());
        assert!(!block_ok(&buf, at, Detector::Shipped), "a minimum of 0 is not a payout");
        buf[at + MIN_AT..at + MIN_AT + 8].copy_from_slice(&9u64.to_le_bytes());
        assert!(!block_ok(&buf, at, Detector::Shipped), "min above max is not a range");
        buf[at + MAX_AT..at + MAX_AT + 8].copy_from_slice(&(MAX_QTY + 1).to_le_bytes());
        assert!(!block_ok(&buf, at, Detector::Shipped));
    }

    #[test]
    fn the_item_echo_and_the_pad_clause_are_what_the_plugin_checks() {
        let mut buf = vec![0u8; 8];
        buf.extend_from_slice(&list(1, 22008));
        let at = 12;
        buf[at + ITEM_TAIL_AT] ^= 1;
        assert!(!block_ok(&buf, at, Detector::Loose), "the item echo must agree");
        buf[at + ITEM_TAIL_AT] ^= 1;
        buf[at + PAD_TAIL_AT] = 7;
        assert!(!block_ok(&buf, at, Detector::Shipped), "a list-entry key is invisible to the plugin");
        assert!(block_ok(&buf, at, Detector::Loose));
    }

    #[test]
    fn a_condition_that_does_not_read_is_not_a_block() {
        let mut bad = COND;
        bad[3] = 0xFF; // a subtype no table has
        let mut buf = (1u32).to_le_bytes().to_vec();
        buf.extend_from_slice(&block(1, &bad));
        assert_eq!(output_lists(&buf, Detector::Loose), vec![]);
    }

    #[test]
    fn a_record_pays_its_distinct_items() {
        let mut rec = vec![0u8; 5];
        rec.extend_from_slice(&list(2, 9));
        rec.extend_from_slice(&[0u8; 3]);
        rec.extend_from_slice(&list(1, 4));
        assert_eq!(record_pays(&rec, Detector::Shipped), (vec![4, 9], 2));
        assert_eq!(record_pays(&[0u8; 10], Detector::Shipped), (vec![], 0));
    }

    #[test]
    fn blocks_are_numbered_by_list_then_block_from_one() {
        let mut rec = vec![0u8; 5];
        rec.extend_from_slice(&list(2, 9));
        rec.extend_from_slice(&[0u8; 3]);
        let second = rec.len();
        rec.extend_from_slice(&list(1, 4));
        let got = blocks(&rec, Detector::Shipped);
        assert_eq!(
            got,
            vec![
                Block { list: 1, block: 1, at: 9, tail: BARE_TAIL },
                Block { list: 1, block: 2, at: 9 + BLOCK, tail: BARE_TAIL },
                Block { list: 2, block: 1, at: second + 4, tail: BARE_TAIL },
            ]
        );
        assert_eq!((got[0].min_at(), got[0].max_at()), (9 + MIN_AT, 9 + MAX_AT));
    }
}
