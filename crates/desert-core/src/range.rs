//! Ordered changes to a minimum and maximum. A pair can be observed between
//! writes. Only revert our own intermediate state while its owner is valid.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Refused,
    Restored,
    /// The pair changed unexpectedly or could no longer be verified.
    Partial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Min,
    Max,
}

/// The reader must refuse a replaced owner. The writer must check ownership
/// again before each store, including recovery.
pub fn update<T: Copy + Ord>(
    old: (T, T),
    new: (T, T),
    read: impl Fn() -> Option<(T, T)>,
    mut put: impl FnMut(Bound, T) -> bool,
) -> Outcome {
    use Bound::{Max, Min};
    use Outcome::*;
    if old.0 > old.1 || new.0 > new.1 || read() != Some(old) {
        return Refused;
    }
    if old == new {
        return Complete;
    }
    let (first, second, mid, undo) = if new.1 > old.1 {
        ((Max, new.1), (Min, new.0), (old.0, new.1), old.1)
    } else {
        ((Min, new.0), (Max, new.1), (new.0, old.1), old.0)
    };
    if mid != old {
        let stored = put(first.0, first.1);
        let observed = read();
        if observed == Some(old) { return Refused; }
        if observed != Some(mid) { return Partial; }
        if mid == new { return Complete; }
        if !stored {
            return restore(first.0, undo, old, &read, &mut put);
        }
    }
    let _ = put(second.0, second.1);
    match read() {
        Some(pair) if pair == new => Complete,
        Some(pair) if pair == old => Refused,
        Some(pair) if pair == mid => restore(first.0, undo, old, &read, &mut put),
        _ => Partial,
    }
}

fn restore<T: Copy + Eq>(
    bound: Bound,
    value: T,
    old: (T, T),
    read: impl Fn() -> Option<(T, T)>,
    mut put: impl FnMut(Bound, T) -> bool,
) -> Outcome {
    let _ = put(bound, value);
    if read() == Some(old) { Outcome::Restored } else { Outcome::Partial }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn either_direction_preserves_order_and_recovers_a_refused_second_store() {
        for (old, new) in [((1, 2), (5, 10)), ((5, 10), (1, 2)), ((2, 6), (3, 5))] {
            for fail in [0, 1, 2, 3] {
                let pair = Cell::new(old);
                let mut calls = 0;
                let result = update(old, new, || Some(pair.get()), |b, v| {
                    calls += 1;
                    if calls == fail || (fail == 3 && calls >= 2) { return false; }
                    let (lo, hi) = pair.get();
                    pair.set(if b == Bound::Min { (v, hi) } else { (lo, v) });
                    assert!(pair.get().0 <= pair.get().1);
                    true
                });
                match fail {
                    0 => assert_eq!((result, pair.get()), (Outcome::Complete, new)),
                    1 => assert_eq!((result, pair.get(), calls), (Outcome::Refused, old, 1)),
                    2 => assert_eq!((result, pair.get(), calls), (Outcome::Restored, old, 3)),
                    _ => assert_eq!(result, Outcome::Partial),
                }
            }
        }
    }

    #[test]
    fn lost_owner_or_foreign_change_prevents_recovery() {
        for replacement in [None, Some((3, 7))] {
            let pair = Cell::new(Some((1, 2)));
            let mut calls = 0;
            let result = update((1, 2), (5, 10), || pair.get(), |_, _| {
                calls += 1;
                pair.set(if calls == 1 { Some((1, 10)) } else { replacement });
                true
            });
            assert_eq!((result, calls), (Outcome::Partial, 2));
        }
        assert_eq!(update((1, 2), (5, 10), || Some((1, 3)), |_, _| panic!()), Outcome::Refused);
    }
}
