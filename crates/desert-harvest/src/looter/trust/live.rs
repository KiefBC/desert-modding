//! Only the worker scans. The game thread re-resolves one parked target,
//! once, immediately before building the game's own signed change event.
use super::{definition, distance, lookup, Bounds};
use crate::looter::{actors, events, game, native, payload, tables};
use crate::module::{MainModule, ScanImage};
use crate::safe;
use desert_core::{
    manager,
    trust::{self, Edit, Row, Score, View, FRESH},
};
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Mutex, OnceLock,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Player {
    world: game::World,
    actor: usize,
    eid: u32,
    route: u32,
    trust: usize,
}

fn trust_manager(actor: usize) -> Option<usize> {
    safe::read_ptr(safe::read_ptr(actor + 0x68)? + 0x140)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    player: Player,
    actor: usize,
    eid: u32,
    key: u32,
    unique: bool,
}

fn bounds(m: &MainModule) -> Option<Bounds> {
    Bounds::checked(
        safe::read(m.base + 0x7022d38)?,
        safe::read(m.base + 0x7022d88)?,
        safe::read(m.base + 0x7022dd8)?,
    )
}

impl Target {
    /// Same native character component checks as the survey. Never force a
    /// lazy record to load. A missing object can be listed but cannot be edited.
    fn identify(
        m: &MainModule,
        player: Player,
        table: (u32, usize),
        actor: usize,
        eid: u32,
    ) -> Option<(Self, &'static str, bool)> {
        if actor == player.actor
            || actors::is_player_eid(eid)
            || matches!(eid, 0 | u32::MAX)
            || actors::actor_eid(actor)? != eid
            || desert_core::creature::type_byte(actor)? == 7
            || actors::attached_to(actor) == Some(player.eid)
            || actors::status_bytes_at(actor, 0x20)?.flag != 0
        {
            return None;
        }
        let sub = safe::read_ptr(actor + 0x68)?;
        for offset in [0x20, 0x40] {
            if !m.contains(safe::read_ptr(safe::read_ptr(sub + offset)?)?) {
                return None;
            }
        }
        let index = actors::species_at(actor, 0x20)?;
        if u32::from(index) >= table.0 {
            return None;
        }
        let entry = manager::entry(table.1, usize::from(index))?;
        let key = entry.key;
        let (name, unique) = definition(key)?;
        let rec = entry.object;
        if rec != 0
            && (!manager::plausible(rec)
                || safe::read::<u32>(rec)? != key
                || safe::read::<u32>(rec + 4)? != u32::from(index)
                || safe::read::<u8>(rec + 0x2f)? != 1
                || safe::read::<u8>(rec + 0x44)? != u8::from(unique))
        {
            return None;
        }
        Some((Self { player, actor, eid, key, unique }, name, rec != 0))
    }

    fn score(self, bounds: Bounds) -> Option<Score> {
        lookup(safe::read_into, self.player.trust, self.key, self.eid, self.unique, bounds)
    }

    fn current(self, m: &MainModule, slot: usize, radius: u8) -> Option<Score> {
        let p = self.player;
        let manager = actors::find_manager_current(&p.world)?;
        let map = actors::eid_map(safe::read_ptr(manager + actors::CONTAINER_OFF)?)?;
        if actors::player_actor(manager)? != p.actor
            || actors::actor_eid(p.actor)? != p.eid
            || game::player_route(p.actor)? != p.route
            || trust_manager(p.actor)? != p.trust
            || map.at(slot)? != (self.eid, self.actor)
        {
            return None;
        }
        distance(actors::actor_position(p.actor)?, actors::actor_position(self.actor)?, radius)?;
        let table = manager::view(tables::character_slot_addr()?)?;
        let (now, _, loaded) = Self::identify(m, p, table, self.actor, self.eid)?;
        if !loaded || now != self {
            return None;
        }
        self.score(bounds(m)?)
    }
}

#[derive(Clone, Copy)]
struct Candidate {
    target: Target,
    slot: usize,
    row: Row,
}

struct Request {
    candidate: Candidate,
    edit: Edit,
    ack: mpsc::SyncSender<Result<(), String>>,
}

static PARKED: Mutex<Option<Request>> = Mutex::new(None);
static READY: AtomicBool = AtomicBool::new(false);
static DESCRIPTOR: OnceLock<events::Descriptor> = OnceLock::new();

/// # Safety
/// Only called by the installed game-thread sweep hook.
pub(crate) unsafe fn on_sweep(m: Option<&MainModule>) {
    if !READY.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut parked) = PARKED.try_lock() else { return };
    let req = parked.take();
    READY.store(false, Ordering::Release);
    drop(parked);
    let Some(Request { candidate, edit, ack }) = req else { return };
    let target = candidate.target;
    let result = (|| {
        let m = m.ok_or("Game module unavailable")?;
        let api = events::api().ok_or("Trust event unavailable")?;
        let desc = DESCRIPTOR.get().ok_or("Trust event unavailable")?;
        let header = events::Header {
            player_eid: target.player.eid,
            route: target.player.route,
            flag: 0,
            debug: false,
        };
        let delta = i64::from(edit.desired) - i64::from(edit.expected.value);
        let bytes = payload::trust_payload(desc.id, target.eid, delta);
        let validate = || {
            if crate::gatherer::config::LIVE.load().dry_run || edit.at.elapsed() >= FRESH {
                return Err("Trust request expired or disabled".into());
            }
            if safe::read::<u16>(desc.ptr + 0x18) != Some(desc.payload_size)
                || safe::read::<u32>(desc.ptr + 0x1c) != Some(1)
                || !edit.expected.allows(edit.desired)
                || target.current(m, candidate.slot, edit.radius) != Some(edit.expected)
            {
                return Err("NPC, range or Trust changed. No event sent.".into());
            }
            Ok(())
        };
        // SAFETY: verified native builder and live descriptor, on the sweep
        // thread. Only the freshly allocated event's fields are written.
        unsafe { events::enqueue_event(&api, desc, header, &bytes, validate) }.map(|_| ())
    })();
    let _ = ack.try_send(result);
}

struct Waiting {
    edit: Edit,
    ack: mpsc::Receiver<Result<(), String>>,
    sent: bool,
}

impl Waiting {
    fn result(&mut self, rows: &[Candidate]) -> Option<String> {
        if !self.sent {
            match self.ack.try_recv() {
                Ok(Ok(())) => self.sent = true,
                Ok(Err(e)) => return Some(e),
                Err(mpsc::TryRecvError::Disconnected) => return Some("Trust request interrupted.".into()),
                Err(mpsc::TryRecvError::Empty) => {
                    if self.edit.at.elapsed() >= FRESH {
                        let mut parked = PARKED.lock().ok()?;
                        if parked.take().is_some() {
                            READY.store(false, Ordering::Release);
                            return Some("Game busy. Trust request expired.".into());
                        }
                    }
                    return None;
                }
            }
        }
        let row = rows.iter().find(|r| r.row.id == self.edit.id).map(|r| r.row);
        if let Some(row) = row {
            if row.score.is_some_and(|s| !s.new && s.value == self.edit.desired) {
                return Some(format!("{} #{:08X} now has {} Trust.", row.name, row.eid, self.edit.desired));
            }
        }
        (self.edit.at.elapsed() >= Duration::from_secs(3))
            .then(|| "Change unconfirmed. Check the NPC and any daily limits.".into())
    }
}

pub(crate) struct Worker {
    supported: bool,
    can_send: bool,
    next: Instant,
    next_id: u64,
    log_next_view: bool,
    rows: Vec<Candidate>,
    waiting: Option<Waiting>,
    message: Option<(Instant, String)>,
    retry: Instant,
}

impl Worker {
    pub(crate) fn new(m: &ScanImage, can_send: bool) -> Self {
        let supported =
            tables::character_slot_addr().is_some_and(|slot| native::trust_layout(m.bytes(), m.rva(slot)));
        crate::log!("[trust] layout={supported}, queue={can_send}, roster={}", super::names::NPCS.len());
        Self::init(supported, can_send)
    }

    fn init(supported: bool, can_send: bool) -> Self {
        Self {
            supported,
            can_send,
            next: Instant::now(),
            next_id: 0,
            log_next_view: true,
            rows: Vec::new(),
            waiting: None,
            message: None,
            retry: Instant::now(),
        }
    }

    #[cfg(test)]
    pub(crate) fn replay() -> Self {
        Self::init(true, true)
    }

    #[cfg(test)]
    pub(crate) fn replay_tick(&mut self, m: &MainModule, w: &game::World, dry_run: bool) {
        self.next = Instant::now();
        self.tick(m, Some(w), dry_run, true);
    }

    fn scan(&mut self, m: &MainModule, world: Option<&game::World>, radius: u8) -> Option<Vec<Candidate>> {
        let table = manager::view(tables::character_slot_addr()?)?;
        let scene = game::scene(m, world?).ok()?;
        let player = Player {
            world: scene.world,
            actor: scene.player,
            eid: scene.player_eid,
            route: scene.route,
            trust: trust_manager(scene.player)?,
        };
        let limits = bounds(m);
        let mut rows = Vec::new();
        for (slot, eid, actor) in scene.entries {
            if actor == player.actor || actors::is_player_eid(eid) {
                continue;
            }
            let Some(d) = actors::actor_position(actor).and_then(|pos| distance(scene.ppos, pos, radius))
            else {
                continue;
            };
            let Some((target, name, loaded)) = Target::identify(m, player, table, actor, eid) else {
                continue;
            };
            let id = match self.rows.iter().find(|r| r.target == target) {
                Some(c) => c.row.id,
                None => {
                    self.next_id = self.next_id.wrapping_add(1);
                    self.next_id
                }
            };
            let score = limits.filter(|_| loaded).and_then(|b| target.score(b));
            let row = Row { id, eid, name, distance: d, score };
            rows.push(Candidate { target, slot, row });
        }
        rows.sort_by(|a, b| a.row.distance.total_cmp(&b.row.distance).then(a.row.eid.cmp(&b.row.eid)));
        let mut seen = HashSet::new();
        rows.retain(|c| seen.insert((c.target.key, if c.target.unique { 0 } else { c.target.eid })));
        Some(rows)
    }

    fn queue(&mut self, edit: Edit) -> Result<(), &'static str> {
        let c = self
            .rows
            .iter()
            .find(|c| {
                c.row.id == edit.id
                    && c.row.score == Some(edit.expected)
                    && c.row.distance <= f32::from(edit.radius)
                    && edit.at.elapsed() < FRESH
            })
            .ok_or("NPC, range or Trust changed. No event sent.")?;
        let mut parked = PARKED.lock().map_err(|_| "Trust queue unavailable.")?;
        if parked.is_some() || self.waiting.is_some() {
            return Err("Trust queue busy.");
        }
        let (tx, ack) = mpsc::sync_channel(1);
        crate::log!(
            "[trust] {} key={} eid={:08X} {} -> {}",
            c.row.name,
            c.target.key,
            c.row.eid,
            edit.expected.value,
            edit.desired
        );
        *parked = Some(Request { candidate: *c, edit, ack: tx });
        READY.store(true, Ordering::Release);
        self.waiting = Some(Waiting { edit, ack, sent: false });
        Ok(())
    }

    // Log the first snapshot and changes. Movement alone shouldn't flood
    // the log at five scans per second.
    fn log_changes(&self, radius: u8, rows: &[Candidate]) {
        if self.log_next_view {
            crate::log!("[trust] radius={radius}m, {} nearby", rows.len());
        }
        for c in rows {
            let r = c.row;
            if !self.log_next_view
                && self.rows.iter().any(|old| old.row.id == r.id && old.row.score == r.score)
            {
                continue;
            }
            let score = match r.score {
                None => "unavailable".into(),
                Some(s) if s.new => "0 (new)".into(),
                Some(s) => s.value.to_string(),
            };
            crate::log!(
                "[trust] nearby {} key={} eid={:08X} {:.1}m score={score}",
                r.name,
                c.target.key,
                r.eid,
                r.distance
            );
        }
    }

    pub(crate) fn tick(&mut self, m: &MainModule, world: Option<&game::World>, dry_run: bool, debug: bool) {
        let now = Instant::now();
        if now < self.next {
            return;
        }
        self.next = now + Duration::from_millis(200);
        let Some((radius, edit)) = trust::poll() else {
            self.log_next_view = true;
            return;
        };
        if !self.supported {
            trust::publish(
                View { message: "Trust unavailable on this game build.".into(), ..View::default() },
                false,
            );
            return;
        }
        let rows = self.scan(m, world, radius);
        let ready = rows.is_some();
        if let Some(rows) = rows.as_ref().filter(|_| debug) {
            self.log_changes(radius, rows);
        }
        self.log_next_view = !ready || !debug;
        self.rows = rows.unwrap_or_default();
        if ready && self.can_send && DESCRIPTOR.get().is_none() && now >= self.retry {
            self.retry = now + Duration::from_secs(10);
            if let Some(api) = events::api() {
                match events::find_descriptor(m, &api, payload::TRUST_DESCRIPTOR) {
                    Ok(d) => {
                        crate::log!("[trust] verified live event id={} size={}", d.id, d.payload_size);
                        let _ = DESCRIPTOR.set(d);
                    }
                    Err(e) => crate::log!("[trust] {e}"),
                }
            }
        }
        let editable = ready && !dry_run && DESCRIPTOR.get().is_some();
        if let Some(edit) = edit {
            self.message = None;
            let queued = if editable { self.queue(edit) } else { Err("Trust editing unavailable.") };
            if let Err(reason) = queued {
                self.message = Some((now, reason.into()));
            }
        }
        if let Some(message) = self.waiting.as_mut().and_then(|w| w.result(&self.rows)) {
            crate::log!("[trust] {message}");
            self.message = Some((now, message));
            self.waiting = None;
        }
        let busy = self.waiting.is_some();
        let message = if busy {
            "Waiting for the game to confirm Trust...".into()
        } else if let Some((_, text)) =
            self.message.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(6))
        {
            text.clone()
        } else if !ready {
            "Waiting for the player and Trust data...".into()
        } else if dry_run {
            "Read only while DryRun is on.".into()
        } else if !editable {
            "Read only. Trust event unavailable.".into()
        } else if self.rows.is_empty() {
            "No eligible NPCs in range.".into()
        } else {
            "Move a slider, then select Apply. The game may limit changes.".into()
        };
        trust::publish(
            View { rows: self.rows.iter().map(|c| c.row).collect(), editable: editable && !busy, message },
            busy,
        );
    }
}
