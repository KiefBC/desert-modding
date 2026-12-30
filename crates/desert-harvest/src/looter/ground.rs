//! Policy for fresh loose-item grants. A pickup can be retried, so scale only
//! the disposable grant copy and always calculate from the world instance.
use super::config::GROUND_RANGE;
use super::ground_items::{STACK_50, STACK_100};

#[cfg(windows)]
mod live;
#[cfg(windows)]
pub(crate) use live::{install, publish, stack};
#[cfg(all(windows, test))]
pub(crate) use live::on_pickup;

/// The original world item, independent of its generic carrier. Keep only
/// values between the worker, sweep and grant. The game moves the item.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stack {
    pub key: u32,
    pub index: u16,
    pub uid: u64,
    pub count: u32,
}

#[cfg(any(windows, test))]
impl Stack {
    /// A pickup consumes the whole object. Only bonus units on fresh loot
    /// may be trimmed. Never multiply or truncate a discarded stack.
    pub fn grant(self, rate: u32, room: u32) -> u32 {
        if self.uid != u64::MAX { return self.count; }
        scaled(self.key, self.count, rate).unwrap_or(self.count).min(room).max(self.count)
    }
}

/// Both automatic and manual pickups use this setting. GatherItems only
/// controls whether the looter initiates a pickup.
pub fn multiplier(cfg: &crate::config::Config) -> u32 {
    if cfg.enabled() && !cfg.gatherer.dry_run { cfg.looter.ground_items } else { 1 }
}

pub fn scaled(key: u32, count: u32, rate: u32) -> Option<u32> {
    if count == 0 || !(2..=GROUND_RANGE.1).contains(&rate) || desert_core::quest_items::contains(key) {
        return None;
    }
    let cap = if STACK_50.binary_search(&key).is_ok() {
        50
    } else if STACK_100.binary_search(&key).is_ok() {
        100
    } else {
        return None;
    };
    (count < cap).then_some(count.checked_mul(rate)?.min(cap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{parse, schema};

    #[test]
    fn trim_only_the_bonus_on_fresh_loot() {
        let stack = Stack { key: 757006, index: 1298, uid: u64::MAX, count: 3 };
        assert_eq!(stack.grant(10, 25), 25);
        assert_eq!(stack.grant(10, u32::MAX), 30);
        assert_eq!(stack.grant(1, 25), 3);
        assert_eq!(stack.grant(10, 3), 3);
        assert_eq!(stack.grant(10, 1), 3, "never destroy original units");
        assert_eq!(Stack { uid: 1234, ..stack }.grant(10, 25), 3);
    }

    #[test]
    fn ground_slider_is_independent_and_defaults_to_vanilla() {
        let section = schema();
        let field = section.field("GroundItems").unwrap();
        assert!(matches!(field.kind, crate::schema::Kind::Int {
            default: 1, min: 1, max: 100, step: 1, slider: true, ..
        }));
        assert!(section.presets.iter().all(|p| p.set.iter().all(|(k, _)| k != "GroundItems")));
        for (extra, expected) in [("", 10), ("Enabled=0", 1), ("DryRun=1", 1), ("GatherItems=0", 10)] {
            let (cfg, w) = parse(&format!("[Harvest]\nGroundItems=10\n{extra}\n"));
            assert!(w.is_empty(), "{w:?}");
            assert_eq!(multiplier(&cfg), expected);
            assert_eq!(cfg.looter.hunting, 1);
        }
        assert_eq!(multiplier(&parse("").0), 1);
        for bad in ["0", "101", "-1", "ten"] {
            let (cfg, w) = parse(&format!("[Harvest]\nGroundItems={bad}"));
            assert_eq!(w.len(), 1);
            assert_eq!(multiplier(&cfg), 1);
        }
    }

    #[test]
    fn recorded_world_pickups_scale_within_their_own_limits() {
        for key in [1001957, 750003, 751103, 751107, 710001, 720004, 756512] {
            assert_eq!(scaled(key, 1, 10), Some(10));
            assert_eq!(scaled(key, 1, 1), None);
        }
        assert_eq!(scaled(1001957, 3, 20), Some(50));
        assert_eq!(scaled(750003, 3, 40), Some(100));
        for n in [0, 50, 51, u32::MAX] { assert_eq!(scaled(1001957, n, 100), None); }
        for n in [0, 101, u32::MAX] { assert_eq!(scaled(750003, 1, n), None); }
        for key in [0, 1, 11001, 310018, 1001784, u32::MAX] {
            assert_eq!(scaled(key, 1, 10), None);
        }
        for list in [STACK_50, STACK_100] {
            assert!(list.windows(2).all(|w| w[0] < w[1]));
            assert!(list.iter().all(|k| !desert_core::quest_items::contains(*k)));
        }
        assert!(STACK_50.iter().all(|k| STACK_100.binary_search(k).is_err()));
    }
}
