//! Automatic gathering: pacing, a per-node cooldown list, and feedback on
//! whether a node went away after we sent for it. Runs on the plugin thread;
//! the only thing it hands to the game thread is a `PickupRequest`.

mod inventory;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use crate::looter::config::Config;
use crate::looter::events;
use crate::looter::game::{self, Scene, World};
use crate::module::MainModule;
use crate::looter::{actors, item_limits::{Filter, Plan}, selection};
use crate::looter::tracking::{Ack, Pickup, Review, MAX_ATTEMPTS, RETRY_PAUSE};

// The scene and the grant handler can hold different objects for the same
// entity. Match their entity ID and character row. Compare client addresses
// only within the scene, where they protect against a reused entity ID.
#[derive(Clone, Copy)]
struct CatchGrant {
    eid: u32,
    row: u16,
    at: Instant,
}

// One lock per observation. A grant arriving while the worker reads a
// slot can use the next one without waiting or allocating on the game thread.
static CATCHES: [Mutex<Option<CatchGrant>>; 64] = [const { Mutex::new(None) }; 64];
static NEXT_CATCH: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn note_catch(eid: u32, row: u16, at: Instant) {
    for _ in 0..CATCHES.len() {
        let index = NEXT_CATCH.fetch_add(1, Ordering::Relaxed) % CATCHES.len();
        let Some(slot) = CATCHES.get(index) else { return };
        if let Ok(mut entry) = slot.try_lock() {
            *entry = Some(CatchGrant { eid, row, at });
            return;
        }
    }
}

fn catch_granted(eid: u32, row: u16, since: Instant) -> bool {
    CATCHES.iter().any(|slot| {
        slot.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|grant| {
            grant.eid == eid && grant.row == row && grant.at >= since
        })
    })
}

enum Trigger { Manual, Auto }

pub struct Gatherer {
    pub auto: bool,
    /// The live ini, replaced wholesale by [`Gatherer::apply`] when the file
    /// changes. Every policy value is read from here rather than copied out,
    /// so a reload cannot leave one of them stale.
    cfg: Config,
    inventory: inventory::Inventory,
    /// One entry per live entity. The actor address guards against reused IDs.
    pickups: HashMap<u32, Pickup>,
    last_send: Option<Instant>,
    last_review: Option<Instant>,
    last_idle_log: Option<Instant>,
    queued: u32,
    disappeared: u32,
}

/// How often auto mode says "nothing in range" while idle.
const IDLE_LOG_EVERY: Duration = Duration::from_secs(30);
/// While nodes are outstanding, check on them this often so the "gone after"
/// time is a measurement rather than the send interval.
const REVIEW_EVERY: Duration = Duration::from_millis(100);
impl Gatherer {
    pub fn new(cfg: &Config) -> Self {
        Gatherer {
            auto: cfg.auto_gather,
            cfg: cfg.clone(),
            inventory: inventory::Inventory::default(),
            pickups: HashMap::new(),
            last_send: None,
            last_review: None,
            last_idle_log: None,
            queued: 0,
            disappeared: 0,
        }
    }

    /// Take a freshly read ini. Called from the plugin thread only, after the
    /// file changed on disk. The per-node cooldown list is kept, so nodes
    /// already sent for are still reviewed, under the new timings.
    ///
    /// `AutoGather` is followed only when its value actually moved: it is also
    /// the hotkey's state, and a reload that changed some other key must not
    /// undo a KeyToggle press.
    pub fn apply(&mut self, cfg: &Config) {
        if cfg.auto_gather != self.cfg.auto_gather {
            self.auto = cfg.auto_gather;
        }
        self.cfg = cfg.clone();
        // The next full bag re-reports under whatever the new rules say.
        self.inventory.reset_notice();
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
        if let Some(r) = events::drop_stale() {
            crate::log!(
                "[gather] request for eid={:08X} dropped: sweep hook did not drain it in {:?} (sweep calls {})",
                r.target_eid, events::STALE_REQUEST, events::sweep_calls()
            );
            // Dropping the sender tells review_at to preserve any earlier attempts.
        }
    }

    pub(crate) fn clear_world(&mut self) {
        self.pickups.clear();
        crate::looter::item_limits::clear();
        desert_core::limits::publish_counts(None);
    }

    fn skip(&self, eid: u32) -> bool {
        self.pickups.get(&eid).is_some_and(Pickup::blocks_pickup)
    }

    fn on_cooldown(&self) -> usize {
        self.pickups.values().filter(|p| p.on_cooldown()).count()
    }

    fn track(&mut self, eid: u32, actor: usize, name: &str, catch_row: Option<u16>, ack: mpsc::Receiver<Ack>) {
        self.pickups.entry(eid).or_insert_with(|| Pickup::new(actor, name, catch_row)).queued(ack);
    }

    fn review(&mut self, m: &MainModule, sc: &Scene) {
        let corpses = selection::corpse_switches(&self.cfg);
        self.review_at(Instant::now(), |eid| sc.actor(eid), |actor| {
            actors::classify(m, actor, sc.player).is_gather_candidate(corpses)
        });
    }

    /// Disappearance is a cooldown signal, never proof of a received item.
    /// Review before selecting a target, including on F9. Only pending pickups
    /// need the expensive classification pass.
    fn review_at(
        &mut self,
        now: Instant,
        actor_for: impl Fn(u32) -> Option<usize>,
        candidate: impl Fn(usize) -> bool,
    ) {
        let cooldown = self.cooldown();
        self.pickups.retain(|&eid, p| {
            let current = actor_for(eid);
            let outcome = p.review(
                now, cooldown, current,
                |row, sent| catch_granted(eid, row, sent),
                &candidate,
            );
            match outcome {
                Review::Keep => {}
                Review::Forget => return false,
                Review::Granted => {
                    crate::log!("[gather] {} eid={eid:08X} catch grant observed", p.name);
                    return current.is_some();
                }
                Review::Gone(age) => {
                    self.disappeared += 1;
                    crate::log!(
                        "[gather] {} eid={:08X} gone after {:.1} s ({} disappeared, {} queued, {} enqueued)",
                        p.name, eid, age.as_secs_f64(), self.disappeared, self.queued, events::sent_count()
                    );
                    return false;
                }
                Review::Paused => crate::log!(
                    "[gather] {} eid={eid:08X} still present after {MAX_ATTEMPTS} attempts, skipping this target for {} s",
                    p.name, RETRY_PAUSE.as_secs()
                ),
                Review::Retry(age) => crate::log!(
                    "[gather] {} eid={eid:08X} still there after {:.1} s, eligible again (attempt {}/{MAX_ATTEMPTS})",
                    p.name, age.as_secs_f64(), p.attempts()
                ),
            }
            true
        });
    }

    fn nearest(&self, m: &MainModule, sc: &Scene, limits: &mut Filter) -> Result<game::GatherTarget, game::NoTarget> {
        let available = selection::Available {
            catch: events::catch_descriptor().is_some(),
            skin: events::skin_descriptor().is_some(),
        };
        game::nearest_gather(m, sc, &self.cfg, available, |eid| self.skip(eid), limits)
    }

    fn send(&mut self, sc: &Scene, target: &game::GatherTarget, bag: actors::BagCheck, limit: Option<Plan>, why: &str) {
        let req = events::PickupRequest {
            debug: self.cfg.debug,
            world: sc.world,
            bag,
            limit,
            index: target.index,
            target_eid: target.eid,
            record_key: target.record_key,
            mode: target.mode,
            target_actor: target.actor,
            player_actor: sc.player,
            player_eid: sc.player_eid,
            route: sc.route,
            flag: 0,
            cat: target.cat,
            body: target.body,
        };
        if let Some(ack) = events::request(req) {
            self.queued += 1;
            let now = Instant::now();
            self.last_send = Some(now);
            if self.cfg.debug && target.mode == crate::looter::payload::PickupMode::Catch {
                crate::log!(
                    "[gather] catch request #{} eid={:08X} client=0x{:X} chr={:?}",
                    self.queued, target.eid, target.actor, target.catch_row
                );
            }
            self.track(target.eid, target.actor, &target.name, target.catch_row, ack);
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
        self.pickup(m, &sc, Trigger::Manual);
    }

    /// Called every loop iteration; does nothing unless auto mode is on and
    /// the interval has elapsed.
    pub fn tick(&mut self, m: &MainModule, w: &World) {
        // Above the due checks on purpose: they early-return when nothing is
        // pending, and the moment nothing is pending is exactly when the last
        // carcass's window has closed and its line is still unprinted.
        events::flush_skin_yield();
        let send_due = self.auto && !self.last_send.is_some_and(|t| t.elapsed() < self.interval());
        let review_due = !self.last_review.is_some_and(|t| t.elapsed() < REVIEW_EVERY)
            && self.pickups.values().any(Pickup::needs_review);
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
        self.pickup(m, &sc, Trigger::Auto);
    }

    /// Both triggers use the same selection, inventory check and event queue.
    /// Only automatic attempts consume the interval on a miss or a full bag.
    fn pickup(&mut self, m: &MainModule, sc: &Scene, trigger: Trigger) {
        let (why, mut limits) = match trigger {
            Trigger::Manual => ("manual", Filter::manual()),
            Trigger::Auto => ("auto", Filter::automatic()),
        };
        match self.nearest(m, sc, &mut limits) {
            Ok(t) => {
                if let Some(bag) = self.inventory.check(m, sc, &t, &self.cfg, why, limits.selected.as_ref()) {
                    self.send(sc, &t, bag, limits.selected, why);
                } else if matches!(trigger, Trigger::Auto) {
                    self.last_send = Some(Instant::now());
                }
            }
            Err(e) if matches!(trigger, Trigger::Manual) => {
                crate::log!("[gather] manual: {e} (excluding {} on cooldown)", self.on_cooldown());
            }
            Err(e) => {
                // Nothing eligible: keep the cadence but stay quiet - unless
                // something in range was skipped because its gimmick record
                // would not read, which is a fault (a moved record layout)
                // and not an empty field, so it is said with nothing on
                // cooldown too.
                self.last_send = Some(Instant::now());
                if self.last_idle_log.is_none_or(|t| t.elapsed() > IDLE_LOG_EVERY)
                    && (self.on_cooldown() > 0 || e.unreadable > 0 || self.cfg.debug)
                {
                    self.last_idle_log = Some(Instant::now());
                    if e.unreadable > 0 {
                        crate::log!("[gather] auto: {e} ({} on cooldown)", self.on_cooldown());
                    } else {
                        crate::log!(
                            "[gather] auto: nothing eligible in {:.1} m ({} on cooldown): {e}; {} actors in the scene",
                            self.cfg.gather_range,
                            self.on_cooldown(),
                            sc.entries.len()
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(at: Instant) -> mpsc::Receiver<Ack> {
        let (tx, rx) = mpsc::sync_channel(1);
        tx.try_send(Ack::Sent(at)).unwrap();
        rx
    }

    #[test]
    fn a_grant_can_use_a_different_object_from_the_client_scene() {
        let mut g = automatic();
        let now = Instant::now();
        let eid = 0xB0100126;
        let mut status = [0u8; 0x60];
        status[0x30..0x32].copy_from_slice(&3897u16.to_le_bytes());
        status[0x5a] = 0x80;
        let mut sub = [0usize; 5];
        sub[4] = status.as_ptr() as usize;
        let ty = [0u8, 6];
        let mut grant = [0usize; 18];
        grant[0x60 / 8] = eid as usize;
        grant[0x68 / 8] = sub.as_ptr() as usize;
        grant[0x88 / 8] = ty.as_ptr() as usize;
        let client = grant;
        let actor = client.as_ptr() as usize;
        assert_ne!(actor, grant.as_ptr() as usize);
        g.track(eid, actor, "bug", Some(3897), sent(now));
        // SAFETY: the synthetic actor and its complete component chain live through the call.
        unsafe { crate::gatherer::catch::on_catch_count(grant.as_ptr() as usize) };
        g.review_at(now + g.cooldown(), |_| Some(actor), |_| true);
        assert!(g.pickups[&eid].granted());
        std::hint::black_box((&ty, &sub, &status, &grant, &client));
    }

    #[test]
    fn a_granted_critter_that_remains_visible_is_never_retried() {
        let mut g = automatic();
        let now = Instant::now();
        g.track(101, 121, "critter", Some(3850), sent(now));
        g.track(102, 122, "critter", Some(3850), sent(now));
        note_catch(101, 3850, now);
        note_catch(102, 999, now);
        let actors = |id: u32| Some(id as usize + 20);
        g.review_at(now + g.cooldown(), actors, |_| true);
        assert!(g.pickups[&101].granted());
        assert!(!g.skip(102));
        g.review_at(now + Duration::from_secs(60), actors, |_| true);
        assert!(g.skip(101));
        g.review_at(now + Duration::from_secs(61), |_| None, |_| true);
        assert!(!g.skip(101));
    }

    #[test]
    fn a_second_hedgehog_or_an_older_grant_cannot_settle_the_first_request() {
        let mut g = automatic();
        let now = Instant::now();
        let first = 0xB0100126;
        let second = 0xB0100127;
        g.track(first, 11, "hedgehog", Some(3850), sent(now));
        g.track(second, 12, "hedgehog", Some(3850), sent(now));
        note_catch(first, 3850, now - Duration::from_millis(1));
        note_catch(second, 3850, now);
        g.review_at(now + g.cooldown(), |id| Some(if id == first { 11 } else { 12 }), |_| true);
        assert!(!g.skip(first));
        assert!(g.pickups[&second].granted());
        // Reusing the ID on a different client actor releases the old suppression.
        g.review_at(now + g.cooldown(), |_| Some(13), |_| true);
        assert!(!g.skip(second));
    }

    #[test]
    fn a_busy_observation_slot_does_not_drop_a_grant() {
        let now = Instant::now();
        let busy = CATCHES[NEXT_CATCH.load(Ordering::Relaxed) % CATCHES.len()].lock().unwrap();
        note_catch(555, 3850, now);
        drop(busy);
        assert!(catch_granted(555, 3850, now));
    }

    #[test]
    fn undrained_and_cancelled_requests_never_count_as_timeouts() {
        let mut g = automatic();
        let (tx, rx) = mpsc::sync_channel(1);
        g.track(1, 11, "drop", None, rx);
        let now = Instant::now() + g.cooldown();
        g.review_at(now, |_| Some(11), |_| true);
        assert_eq!(g.pickups[&1].attempts(), 0);
        drop(tx);
        g.review_at(now, |_| Some(11), |_| true);
        assert!(g.pickups.is_empty());
    }

    fn automatic() -> Gatherer {
        Gatherer::new(&Config { auto_gather: true, ..Config::default() })
    }

    #[test]
    fn stubborn_item_pauses_only_itself_and_retries_fresh_after_thirty_seconds() {
        let mut g = automatic();
        let mut now = Instant::now();
        // Two nearby drops of the same kind. Success on the second does not
        // erase the first one's timeouts or inherit its pause.
        for attempt in 1..=3 {
            assert!(!g.skip(1));
            g.track(1, 11, "item_basic_onehand_quickpickup", None, sent(now));
            g.track(2, 22, "item_basic_onehand_quickpickup", None, sent(now));
            g.review_at(now + REVIEW_EVERY, |id| (id == 1).then_some(11), |_| true);
            assert!(g.skip(1));
            assert!(!g.skip(2));
            now += g.cooldown();
            g.review_at(now, |_| Some(11), |_| true);
            assert_eq!(g.skip(1), attempt == 3);
            assert!(!g.skip(2));
            assert!(g.auto);
        }
        assert_eq!(g.on_cooldown(), 1);
        g.apply(&g.cfg.clone());
        g.review_at(now + Duration::from_millis(29_999), |_| Some(11), |_| panic!("paused"));
        assert!(g.skip(1));
        g.review_at(now + Duration::from_secs(30), |_| Some(11), |_| panic!("paused"));
        assert!(!g.skip(1));
        now += Duration::from_secs(30);
        g.track(1, 11, "drop", None, sent(now));
        g.review_at(now + g.cooldown(), |_| Some(11), |_| true);
        assert!(!g.skip(1));
        assert_eq!(g.on_cooldown(), 0);
    }

    #[test]
    fn different_items_do_not_pool_failures_and_reused_ids_start_clean() {
        let mut g = automatic();
        let now = Instant::now();
        for eid in 1..=3 {
            g.track(eid, eid as usize, "drop", None, sent(now));
        }
        g.review_at(now + g.cooldown(), |eid| Some(eid as usize), |_| true);
        assert!(g.auto);
        assert!((1..=3).all(|eid| !g.skip(eid)));
        // One disappears, one ID is reused, and the third stops being lootable.
        g.track(3, 3, "drop", None, sent(now + g.cooldown()));
        g.review_at(now + g.cooldown() + REVIEW_EVERY, |eid| match eid {
            1 => None,
            2 => Some(20),
            _ => Some(3),
        }, |_| false);
        assert!(g.pickups.is_empty());
        g.track(2, 20, "drop", None, sent(now));
        g.clear_world();
        assert!(!g.skip(2));
    }
}

#[cfg(test)]
mod replay;
