//! Worker-side inventory checks. An accepted pickup carries the exact tab
//! and stacks for the sweep to revalidate immediately before sending.

use crate::looter::{actors, config::Config, events, game::{self, Scene}};
use crate::module::MainModule;

#[derive(Default)]
pub(super) struct Inventory {
    /// item key -> item record index, filled lazily (a table scan each).
    item_index_cache: Vec<(u32, u16)>,
    /// Logged once per fill so a full bag does not spam the log.
    bag_full_reported: bool,
    /// The last refusal reason logged at a full bag; a different one (a
    /// different node type in reach) is logged too, a repeat is not.
    bag_full_reason: String,
    /// Record indices whose declared outputs have been logged once, so the
    /// `[yield]` line appears the first time a node type is looked at.
    yield_logged: Vec<u16>,
}

impl Inventory {
    pub(super) fn reset_notice(&mut self) {
        self.bag_full_reported = false;
        self.bag_full_reason.clear();
    }

    fn item_index(&mut self, m: &MainModule, key: u32) -> Option<u16> {
        if let Some((_, i)) = self.item_index_cache.iter().find(|(k, _)| *k == key) {
            return Some(*i);
        }
        let i = crate::looter::tables::item_index_by_key(m, key)?;
        self.item_index_cache.push((key, i));
        Some(i)
    }

    /// What a node can pay out, as `(item key, count)` per distinct item.
    ///
    /// Require the current record when the bag is full. Learned observations
    /// can increase the margin but cannot establish the complete output set.
    fn node_yields(&mut self, m: &MainModule, target: &game::GatherTarget) -> Result<Vec<(u32, u32)>, String> {
        let drops = crate::looter::tables::gimmick_record(m, target.record)
            .and_then(crate::looter::tables::gimmick_record_drops)
            .filter(|drops| !drops.is_empty())
            .ok_or("yield unknown: record outputs unreadable")?;
        if !self.yield_logged.contains(&target.record) {
            self.yield_logged.push(target.record);
            let list: Vec<String> = drops
                .iter()
                .map(|d| format!("item {} x{}-{}", d.item, d.min, d.max))
                .collect();
            crate::log!(
                "[yield] record {} {} declares {} outputs: {}",
                target.record, target.name, drops.len(), list.join(", ")
            );
        }
        let mut out: Vec<(u32, u32)> = Vec::new();
        for d in &drops {
            let count = d.max.min(u32::MAX as u64) as u32;
            match out.iter_mut().find(|(item, _)| *item == d.item) {
                Some(e) => e.1 = e.1.max(count),
                None => out.push((d.item, count)),
            }
        }
        // A learned pair may only tighten the margin for a declared output.
        if let Some((item, count)) = target.record_key.and_then(events::yield_of) {
            match out.iter_mut().find(|(i, _)| *i == item) {
                Some(e) => e.1 = e.1.max(count),
                // Observations never add a new output to a different table revision.
                None => return Err("learned yield disagrees with the current record".into()),
            }
        }
        Ok(out)
    }

    /// The game's own interaction UI refuses when the bag is full, but the
    /// forged event bypasses that UI and the gather path does not check on
    /// the server side (133/132 was observed). So we check first. A full bag
    /// still accepts a pickup that stacks onto an existing stack, which the
    /// game allows: we take that only when the node's yields are known
    /// ([`Self::node_yields`]) and *every* item it can pay out is already in
    /// the bag as a real stack (count >= 2 proves it stacks) whose result
    /// fits both the item ceiling and `StackLimit`.
    ///
    /// **`Skin` stays on the free-slot side of that line**, with ground items
    /// and catches, and it is not a default - it is the only answer the
    /// stacking test can be given. That test is `Gather`-only because it
    /// needs [`Self::node_yields`], which reads the *gimmick* record's
    /// declared output blocks; a carcass has `record: 0xFFFF` and no gimmick
    /// record at all, because its drops are rows on its `characterinfo`
    /// record (`docs/findings/2026-09-15-skinning.md` section 4), a different
    /// table behind a different accessor that nothing here reads. With no
    /// yields there is no margin to compute and the stacking argument cannot
    /// even be attempted. It would also be a harder argument than a gather
    /// node's if it could: a gather pays out **one** output block, while one
    /// dead-drop grants every row at once - the live capture shows four
    /// distinct item ids arriving within 3 ms of one event (section 1) - so
    /// every one of them would have to stack, simultaneously.
    ///
    /// A full-bag skinning would in fact be *recoverable* in game: the grant
    /// puts rows the inventory add refused back on the carcass rather than
    /// losing them (section 2), so the corpse could be skinned again later.
    /// That is a reason not to fear the case, not a reason to fire into it -
    /// when the mod can tell the bag is full it declines, which is the same
    /// rule every other mode follows and costs the player nothing.
    pub(super) fn check(
        &mut self,
        m: &MainModule,
        sc: &Scene,
        target: &game::GatherTarget,
        cfg: &Config,
        why: &str,
        limit: Option<&super::Plan>,
    ) -> Option<actors::BagCheck> {
        let Some(tabs) = sc.tabs.as_ref() else {
            if !self.bag_full_reported {
                crate::log!("[gather] {why}: inventory unreadable; pickup skipped");
            }
            self.bag_full_reported = true;
            return None;
        };
        let Some(bag) = actors::bag_tab(tabs, cfg.bag_tab) else {
            if !self.bag_full_reported {
                crate::log!("[gather] {why}: no bag tab among [{}]; pickup skipped", game::tabs_summary(tabs));
            }
            self.bag_full_reported = true;
            return None;
        };
        if !bag.valid() {
            if !self.bag_full_reported || self.bag_full_reason != "invalid" {
                crate::log!("[gather] {why}: invalid or over-capacity bag ({}/{}), pickup skipped", bag.used, bag.max);
                self.bag_full_reported = true;
                self.bag_full_reason = "invalid".into();
            }
            return None;
        }
        let mut check = actors::BagCheck { tab: bag, stacks: Vec::new() };
        if bag.free() > 0 {
            if self.bag_full_reported {
                crate::log!("[gather] bag has room again ({}/{} in tab {})", bag.used, bag.max, bag.id);
                self.bag_full_reported = false;
            }
            return Some(check);
        }
        // Full: can it stack?
        let verdict: Result<String, String> = (|| {
            if target.mode != crate::looter::payload::PickupMode::Gather {
                return Err("ground items, creatures and carcasses need a free slot".into());
            }
            let yields = self.node_yields(m, target)?;
            let slots = actors::tab_slots(&bag).ok_or("bag slots unreadable")?;
            let mut notes: Vec<String> = Vec::new();
            for (item, count) in yields {
                let count = limit.map_or(count, |plan| plan.clip(item, count));
                let idx = self.item_index(m, item).ok_or_else(|| format!("item {item} not in the item table"))?;
                let stack = slots
                    .iter()
                    .filter(|s| s.item_index == idx)
                    .max_by_key(|s| s.count)
                    .ok_or_else(|| format!("no stack of item {item} in the bag"))?;
                let after = desert_core::inventory::stacked_count(item, stack.count, count, cfg.stack_limit)
                    .ok_or_else(|| format!("cannot verify stack space for item {item} ({} + {count})", stack.count))?;
                check.stacks.push(*stack);
                notes.push(format!("stacks onto item {item} ({} -> {after})", stack.count));
            }
            Ok(notes.join(", "))
        })();
        match verdict {
            Ok(note) => {
                crate::log!("[gather] {why}: bag full ({}/{}) but {note}", bag.used, bag.max);
                Some(check)
            }
            Err(reason) => {
                if !self.bag_full_reported || self.bag_full_reason != reason {
                    self.bag_full_reported = true;
                    crate::log!(
                        "[gather] {why}: bag full ({}/{} in tab {}): {} {reason}; not sending",
                        bag.used, bag.max, bag.id, target.name
                    );
                    self.bag_full_reason = reason;
                }
                None
            }
        }
    }
}
