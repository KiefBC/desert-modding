//! Automatic gathering: pacing, a per-node cooldown list, and feedback on
//! whether a node went away after we sent for it. Runs on the plugin thread;
//! the only thing it hands to the game thread is a `PickupRequest`.

use std::time::{Duration, Instant};

use crate::looter::config::Config;
use crate::looter::events;
use crate::looter::game::{self, Scene, World};
use crate::module::MainModule;
use crate::looter::actors;

struct Done {
    eid: u32,
    name: String,
    sent: Instant,
}

pub struct Gatherer {
    pub auto: bool,
    /// The live ini, replaced wholesale by [`Gatherer::apply`] when the file
    /// changes. Every policy value is read from here rather than copied out,
    /// so a reload cannot leave one of them stale.
    cfg: Config,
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
    done: Vec<Done>,
    last_send: Option<Instant>,
    last_review: Option<Instant>,
    last_idle_log: Option<Instant>,
    queued: u32,
    disappeared: u32,
    /// Sends whose target was still standing when the cooldown ran out.
    consecutive_failures: u32,
}

/// A parked request older than this means the sweep hook is not firing.
pub(super) const STALE_REQUEST: Duration = Duration::from_secs(2);
/// How often auto mode says "nothing in range" while idle.
const IDLE_LOG_EVERY: Duration = Duration::from_secs(30);
/// While nodes are outstanding, check on them this often so the "gone after"
/// time is a measurement rather than the send interval.
const REVIEW_EVERY: Duration = Duration::from_millis(100);
/// This many expired sends in a row means the game is refusing pickups
/// (a full bag is the usual reason); auto mode stops rather than loop.
const MAX_CONSECUTIVE_FAILURES: u32 = 3;

impl Gatherer {
    pub fn new(cfg: &Config) -> Self {
        Gatherer {
            auto: cfg.auto_gather,
            cfg: cfg.clone(),
            item_index_cache: Vec::new(),
            bag_full_reported: false,
            bag_full_reason: String::new(),
            yield_logged: Vec::new(),
            done: Vec::new(),
            last_send: None,
            last_review: None,
            last_idle_log: None,
            queued: 0,
            disappeared: 0,
            consecutive_failures: 0,
        }
    }

    /// Take a freshly read ini. Called from the plugin thread only, after the
    /// file changed on disk. The per-node cooldown list is kept, so nodes
    /// already sent for are still reviewed, under the new timings.
    ///
    /// `AutoGather` is followed only when its value actually moved: it is also
    /// the hotkey's state, and a reload that changed some other key must not
    /// undo a KeyToggle press (or the auto-off that three refused pickups in a
    /// row causes).
    pub fn apply(&mut self, cfg: &Config) {
        if cfg.auto_gather != self.cfg.auto_gather {
            self.auto = cfg.auto_gather;
        }
        self.cfg = cfg.clone();
        // The next full bag re-reports under whatever the new rules say.
        self.bag_full_reported = false;
        self.bag_full_reason.clear();
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.cfg.gather_interval_ms as u64)
    }

    fn cooldown(&self) -> Duration {
        Duration::from_millis(self.cfg.node_cooldown_ms as u64)
    }

    pub fn toggle(&mut self) -> bool {
        self.auto = !self.auto;
        if !self.auto { events::cancel_pending(); }
        self.auto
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
        // A learned pair refines the margin; one the record does not list is
        // kept as well, so a disagreement makes the rule stricter, not looser.
        if let Some((item, count)) = super::tables::gimmick_key(m, target.record).and_then(events::yield_of) {
            match out.iter_mut().find(|(i, _)| *i == item) {
                Some(e) => e.1 = e.1.max(count),
                None => out.push((item, count)),
            }
        }
        if out.is_empty() {
            return Err("yield unknown: record outputs unreadable and not learned yet".into());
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
    /// stays under `StackLimit`.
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
    fn bag_has_room(&mut self, m: &MainModule, sc: &Scene, target: &game::GatherTarget, why: &str) -> bool {
        let Some(tabs) = sc.tabs.as_ref() else {
            if !self.bag_full_reported {
                crate::log!("[gather] {why}: inventory unreadable; pickup skipped");
            }
            self.bag_full_reported = true;
            return false;
        };
        let Some(bag) = actors::bag_tab(tabs, self.cfg.bag_tab) else {
            if !self.bag_full_reported {
                crate::log!("[gather] {why}: no bag tab among [{}]; pickup skipped", game::tabs_summary(tabs));
            }
            self.bag_full_reported = true;
            return false;
        };
        if bag.free() > 0 {
            if self.bag_full_reported {
                crate::log!("[gather] bag has room again ({}/{} in tab {})", bag.used, bag.max, bag.id);
                self.bag_full_reported = false;
            }
            return true;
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
                let idx = self.item_index(m, item).ok_or_else(|| format!("item {item} not in the item table"))?;
                let stack = slots
                    .iter()
                    .filter(|s| s.item_index == idx)
                    .max_by_key(|s| s.count)
                    .ok_or_else(|| format!("no stack of item {item} in the bag"))?;
                if stack.count < 2 {
                    return Err(format!("item {item} is in the bag as a single, not proven stackable"));
                }
                let after = stack.count.checked_add(i64::from(count)).ok_or("stack count overflow")?;
                if after > self.cfg.stack_limit as i64 {
                    return Err(format!("stack of item {item} is {} and +{count} would pass StackLimit {}", stack.count, self.cfg.stack_limit));
                }
                notes.push(format!("stacks onto item {item} ({} -> {after})", stack.count));
            }
            Ok(notes.join(", "))
        })();
        match verdict {
            Ok(note) => {
                crate::log!("[gather] {why}: bag full ({}/{}) but {note}", bag.used, bag.max);
                true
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
                false
            }
        }
    }

    fn ready_to_send(&self) -> Result<(), &'static str> {
        if events::descriptor().is_none() {
            return Err("descriptor not resolved");
        }
        if events::game_thread_id() == 0 {
            return Err("sweep hook has not fired yet");
        }
        if events::has_pending() {
            return Err("previous request still pending");
        }
        Ok(())
    }

    /// Drop a request the hook never drained, so auto mode does not stall.
    fn reap_stale(&mut self) {
        if let Some(r) = events::drop_stale(STALE_REQUEST) {
            crate::log!(
                "[gather] request for eid={:08X} dropped: sweep hook did not drain it in {:?} (sweep calls {})",
                r.target_eid, STALE_REQUEST, events::sweep_calls()
            );
            self.done.retain(|d| d.eid != r.target_eid);
        }
    }

    /// Disappearance is a cooldown signal, never proof of a received item.
    fn review(&mut self, m: &MainModule, sc: &Scene) {
        let mut i = 0;
        while i < self.done.len() {
            // `i < self.done.len()` holds, but reach for the element rather
            // than index it: a miss just ends the review pass.
            let Some(d) = self.done.get(i) else { break };
            let age = d.sent.elapsed();
            // Literally the same candidate set `nearest_gather` builds, not a
            // second copy of it: this used to repeat the `matches!` and the
            // two had to be kept in step by hand, which is how a skinned
            // carcass would have gone uncounted forever - a kind aimed at
            // there and not recognised here is a target that is never done.
            // `actors::Kind::is_gather_candidate` is the one definition and
            // takes `GatherCarcass` for the same reason `nearest_gather`
            // passes it: a caught insect leaves the world (or stops
            // classifying as `Catchable`), and that going-away is what "gone
            // after" measures.
            let still_gather = sc.actor(d.eid).is_some_and(|a| {
                actors::classify(m, a, sc.player).is_gather_candidate(game::corpse_switches(&self.cfg))
            });
            if !still_gather {
                self.disappeared += 1;
                self.consecutive_failures = 0;
                crate::log!(
                    "[gather] {} eid={:08X} gone after {:.1} s ({} disappeared, {} queued, {} enqueued)",
                    d.name, d.eid, age.as_secs_f64(), self.disappeared, self.queued, events::sent_count()
                );
                self.done.swap_remove(i);
            } else if events::is_owned(d.eid) {
                self.done.swap_remove(i);
            } else if age > self.cooldown() {
                self.consecutive_failures += 1;
                crate::log!(
                    "[gather] {} eid={:08X} still there after {:.1} s; eligible again ({} failed in a row)",
                    d.name, d.eid, age.as_secs_f64(), self.consecutive_failures
                );
                self.done.swap_remove(i);
                if self.auto && self.consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    self.auto = false;
                    events::cancel_pending();
                    self.consecutive_failures = 0;
                    crate::log!(
                        "[gather] {MAX_CONSECUTIVE_FAILURES} pickups in a row were refused: bag full? auto-gather OFF; press KeyToggle to resume"
                    );
                }
            } else {
                i += 1;
            }
        }
    }

    fn send(&mut self, m: &MainModule, sc: &Scene, target: &game::GatherTarget, why: &str) {
        let Some(&(index, _, _)) = sc.entries.iter().find(|&&(_, eid, actor)| {
            eid == target.eid && actor == target.actor
        }) else { return };
        let req = events::PickupRequest {
            world: sc.world,
            index,
            target_eid: target.eid,
            record_key: super::tables::gimmick_key(m, target.record),
            mode: target.mode,
            target_actor: target.actor,
            player_actor: target.player_actor,
            player_eid: target.player_eid,
            route: target.route,
            flag: 0,
            cat: target.cat,
            body: target.body,
        };
        if events::request(req) {
            self.queued += 1;
            self.last_send = Some(Instant::now());
            self.done.push(Done { eid: target.eid, name: target.name.clone(), sent: Instant::now() });
            crate::log!(
                "[gather] {why}: {} ({}{}) eid={:08X} at {:.1} m -> request #{} parked",
                target.name, target.family, if target.armed { "" } else { ", UNARMED" }, target.eid, target.dist, self.queued
            );
        } else {
            crate::log!("[gather] {why}: a request is still pending; ignored");
        }
    }

    /// F9: one node per press, whatever the auto state.
    pub fn manual(&mut self, m: &MainModule, w: &World) {
        self.reap_stale();
        let sc = match game::scene(m, w) {
            Ok(s) => s,
            Err(e) => {
                crate::log!("[gather] manual: {e}");
                return;
            }
        };
        self.last_review = Some(Instant::now());
        self.review(m, &sc);
        if let Err(e) = self.ready_to_send() {
            crate::log!("[gather] manual: {e}; not sending");
            return;
        }
        let skip = |eid: u32| self.done.iter().any(|d| d.eid == eid) || events::is_owned(eid);
        match game::nearest_gather(m, &sc, &self.cfg, &skip) {
            Ok(t) => {
                if self.bag_has_room(m, &sc, &t, "manual") {
                    self.send(m, &sc, &t, "manual");
                }
            }
            Err(e) => crate::log!("[gather] manual: {e} (excluding {} on cooldown)", self.done.len()),
        }
    }

    /// Called every loop iteration; does nothing unless auto mode is on and
    /// the interval has elapsed.
    pub fn tick(&mut self, m: &MainModule, w: &World) {
        // Above the due checks on purpose: they early-return when nothing is
        // pending, and the moment nothing is pending is exactly when the last
        // carcass's window has closed and its line is still unprinted.
        events::flush_skin_yield();
        let send_due = self.auto && !self.last_send.is_some_and(|t| t.elapsed() < self.interval());
        let review_due = !self.done.is_empty() && !self.last_review.is_some_and(|t| t.elapsed() < REVIEW_EVERY);
        if !send_due && !review_due {
            return;
        }
        self.reap_stale();
        if send_due && self.ready_to_send().is_err() && !review_due {
            return;
        }
        let sc = match game::scene(m, w) {
            Ok(sc) => sc,
            Err(e) => {
                // Not silent: an actor-manager field that moved in a game
                // update fails here on every tick, and without a line the
                // whole looter just looks idle (26949954, first launch).
                if self.last_idle_log.is_none_or(|t| t.elapsed() > IDLE_LOG_EVERY) {
                    self.last_idle_log = Some(Instant::now());
                    crate::log!("[gather] auto: no scene: {e}");
                }
                return;
            }
        };
        self.last_review = Some(Instant::now());
        self.review(m, &sc);
        if !self.auto || !send_due || self.ready_to_send().is_err() {
            return;
        }
        let skip = |eid: u32| self.done.iter().any(|d| d.eid == eid) || events::is_owned(eid);
        match game::nearest_gather(m, &sc, &self.cfg, &skip) {
            Ok(t) => {
                if self.bag_has_room(m, &sc, &t, "auto") {
                    self.send(m, &sc, &t, "auto");
                } else {
                    // Keep the cadence; the "room again" line shows when it clears.
                    self.last_send = Some(Instant::now());
                }
            }
            Err(e) => {
                // Nothing eligible: keep the cadence but stay quiet - unless
                // something in range was skipped because its gimmick record
                // would not read, which is a fault (a moved record layout)
                // and not an empty field, so it is said with nothing on
                // cooldown too.
                self.last_send = Some(Instant::now());
                if self.last_idle_log.is_none_or(|t| t.elapsed() > IDLE_LOG_EVERY)
                    && (!self.done.is_empty() || e.unreadable > 0 || self.cfg.debug)
                {
                    self.last_idle_log = Some(Instant::now());
                    if e.unreadable > 0 {
                        crate::log!("[gather] auto: {e} ({} on cooldown)", self.done.len());
                    } else {
                        crate::log!(
                            "[gather] auto: nothing eligible in {:.1} m ({} on cooldown): {e}; {} actors in the scene",
                            self.cfg.gather_range,
                            self.done.len(),
                            sc.entries.len()
                        );
                    }
                }
            }
        }
    }
}
