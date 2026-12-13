//! Mission resource policy shared by the loader and the live pass.
//! Keys 12..15 are camp food, timber, stone and weapons on build 27311695.
//! Key 11 (Camp Funds) is part of list identity but never a write target.
use desert_core::dispatch_walk::{Cost, MAX_COSTS};
use crate::config::MATERIAL_MAX;

pub(crate) const FUNDS: u32 = 11;

pub(crate) fn supported(costs: &[Cost]) -> bool {
    let mut seen = 0u32;
    !costs.is_empty() && costs.len() <= MAX_COSTS && costs.iter().all(|c| {
        if !(FUNDS..=15).contains(&c.item) || !(1..=i64::from(u32::MAX)).contains(&c.count.value) {
            return false;
        }
        let bit = 1u32 << c.item;
        let fresh = seen & bit == 0;
        seen |= bit;
        fresh
    })
}

/// Round the remaining requirement up by rounding the discount down.
pub(crate) fn amount(item: u32, original: i64, percent: u32) -> i64 {
    if !(12..=15).contains(&item) || original <= 0 || percent > MATERIAL_MAX {
        return original;
    }
    let discount = i128::from(original) * i128::from(percent) / 100;
    original - discount as i64
}

/// One validated scalar. Offsets are relative to the record on load and to
/// the parsed material vector on the live path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub item: u32,
    pub at: usize,
    pub old: i64,
    pub new: i64,
}

#[cfg(any(windows, test))]
use desert_core::range::Outcome;

/// Check every planned value before the first store. If a later one fails,
/// restore only values we wrote and still own, in reverse order.
#[cfg(any(windows, test))]
pub(crate) fn commit(
    changes: &[Change],
    read: impl Fn(&Change) -> Option<i64>,
    write: impl Fn(&Change, i64) -> bool,
) -> Outcome {
    if !changes.iter().all(|c| (12..=15).contains(&c.item) && c.new > 0 && read(c) == Some(c.old)) {
        return Outcome::Refused;
    }
    for (i, c) in changes.iter().enumerate() {
        let wrote = read(c) == Some(c.old) && write(c, c.new);
        if wrote && read(c) == Some(c.new) { continue; }
        // Never undo a value another writer installed before our store.
        let mut restored = wrote || read(c) == Some(c.old);
        for prior in changes.iter().take(i + usize::from(wrote)).rev() {
            match read(prior) {
                Some(v) if v == prior.old => {}
                Some(v) if v == prior.new => {
                    restored &= write(prior, prior.old) && read(prior) == Some(prior.old);
                }
                _ => restored = false,
            }
        }
        return if restored { Outcome::Restored } else { Outcome::Partial };
    }
    Outcome::Complete
}

#[cfg(windows)]
/// # Safety
/// Each offset must refer to an owned, walked material amount. The owner
/// check must reject changed identity before every access, including rollback.
pub(crate) unsafe fn write_costs(base: usize, changes: &[Change], owned: impl Fn(&Change) -> bool) -> Outcome {
    use crate::safe;
    commit(changes, |c| {
        if !owned(c) { return None; }
        safe::read(base.checked_add(c.at)?)
    }, |c, value| {
        let Some(addr) = base.checked_add(c.at) else { return false };
        let expected = if value == c.new { c.old } else { c.new };
        if !owned(c) || safe::read::<i64>(addr) != Some(expected) { return false; }
        // SAFETY: the caller established this exact field and ownership still holds.
        unsafe { safe::write(addr, value) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn percentages_preserve_funds_and_round_remaining_cost_up() {
        for pct in 0..=99 {
            assert_eq!(amount(FUNDS, 1_900_000, pct), 1_900_000);
            assert_eq!(amount(16, 9, pct), 9);
            for k in 12..=15 {
                assert_eq!(amount(k, 1, pct), 1);
                assert_eq!(amount(k, 100, pct), 100 - i64::from(pct));
                assert!(amount(k, i64::MAX, pct) > 0);
            }
        }
        assert_eq!(amount(12, 225, 50), 113);
        assert_eq!(amount(13, 88, 100), 88);
    }

    #[test]
    fn partial_list_failure_recovers_only_owned_values() {
        let changes = [Change { item: 12, at: 0, old: 225, new: 113 },
                       Change { item: 14, at: 1, old: 120, new: 60 }];
        let slots = [Cell::new(225), Cell::new(120)];
        let read = |c: &Change| Some(slots[c.at].get());
        for foreign in [false, true] {
            let outcome = commit(&changes, read, |c, v| {
                if c.at == 1 {
                    if foreign { slots[0].set(999); }
                    return false;
                }
                slots[c.at].set(v);
                true
            });
            assert_eq!(outcome, if foreign { Outcome::Partial } else { Outcome::Restored });
            assert_eq!(slots[0].get(), if foreign { 999 } else { 225 });
            assert_eq!(slots[1].get(), 120);
        }
        assert_eq!(commit(&changes, read, |_, _| panic!("stale list")), Outcome::Refused);
    }
}
