//! Read one scene and translate the selected action into worker data.
//! The selector only sees scene indices, values and settings.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use desert_core::creature;

use super::{category_text, owner_text, type_text, Scene};
use crate::looter::actors;
use crate::looter::classification::{Corpse, Kind};
use crate::looter::config::Config;
use crate::looter::payload::PickupMode;
use crate::looter::selection::{self, Action, Available, Detail, Nearby, Rejection};
use crate::module::MainModule;

/// Selected scene identity and pickup metadata for the worker.
#[derive(Debug, Clone)]
pub struct GatherTarget {
    pub eid: u32,
    pub record: u16,
    /// Character row of a catch, independent of the gimmick record.
    pub catch_row: Option<u16>,
    pub actor: usize,
    pub index: usize,
    pub dist: f32,
    pub name: String,
    /// Gather family, or "Item" for a ground item.
    pub family: String,
    /// `actors::interaction_category`, the species class byte, for a carcass;
    /// 0 for everything else. Carried so the skin/`[recv]` pairing can say
    /// which species a drop came from without re-reading the actor, which by
    /// then may be gone.
    pub cat: u8,
    pub mode: PickupMode,
    /// Carries the game's interaction object (`Gather`) rather than `Unarmed`.
    pub armed: bool,
    /// A dead person or monster (`Kind::Body`/`FriendlyBody`) rather than
    /// an animal carcass: the send re-checks the owner gate, and the `[skin]`
    /// line says "body".
    pub body: bool,
    pub record_key: Option<u32>,
}

/// One bit per [`actors::interaction_category`] value (256 of them in four
/// words), set the first time a catchable creature of that class is passed
/// over as unknown. A catch candidate is looked at every gather tick, so
/// without this the log would carry the same line several times a second;
/// with it each unrecognised class says its piece once per session. Four
/// atomics, no allocation and no lock on the path that reads it.
static UNKNOWN_CATCH_CATEGORIES: [AtomicU64; 4] =
    [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];

/// Eids already reported by [`note_passed_catchable`], and the cap on them.
static PASSED_CATCHABLE: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
const PASSED_CATCHABLE_CAP: usize = 40;

/// A creature in range whose category byte is a known bug or fish class but
/// which `classify` did not make a candidate: say so, once per eid, with what
/// decided it. 26361232 showed bugs the player walked up to and caught by
/// hand while auto-gather, on and in range, never aimed at them; a line
/// written after the catch is useless (the actor has left the map by then),
/// so this is written while the creature is still being passed over. The
/// suspects it separates: `catch_class`'s status-kind test (a startled or
/// fleeing bug may not read 0), the attached-to-player test that answers
/// `Equipment`, and a dead flag. Plugin thread only.
fn note_passed_catchable(m: &MainModule, a: usize, eid: u32, kind: actors::Kind, d: f32) {
    let Some(ty) = creature::type_byte(a) else { return };
    if !creature::CATCHABLE_TYPES.contains(&ty) {
        return;
    }
    let Some(cat) = actors::interaction_category(m, a) else { return };
    // The species decides when it is known: a raccoon on the insects' 0x80
    // is passed over on purpose and says nothing, and a critter, which no
    // class byte names, is reported like a bug.
    let species = actors::species_class(m, a);
    let known = match species {
        s if creature::is_never_a_catch(s) => false,
        Some(_) => true,
        None => creature::is_catch_class(cat),
    };
    if !known {
        return;
    }
    {
        let mut seen = PASSED_CATCHABLE.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() >= PASSED_CATCHABLE_CAP || seen.contains(&eid) {
            return;
        }
        seen.push(eid);
    }
    let st = actors::status_bytes(m, a);
    crate::log!(
        "[gather] known-class creature passed over: eid={eid:08X} type={ty:02X} cat={cat:02X} species={} at {d:.1} m kind={kind:?} status kind={} flag={} catch_class={:?}",
        crate::species::class_name(species),
        st.map_or_else(|| "?".to_string(), |s| format!("{:02X}", s.kind)),
        st.map_or_else(|| "?".to_string(), |s| format!("{:02X}", s.flag)),
        actors::catch_class(m, a)
    );
}

fn first_sighting_of(c: u8) -> bool {
    let bit = 1u64 << (c & 63);
    match UNKNOWN_CATCH_CATEGORIES.get(usize::from(c >> 6)) {
        Some(word) => word.fetch_or(bit, Ordering::Relaxed) & bit == 0,
        None => false,
    }
}

/// Set the first time a skinnable carcass is passed over only because
/// `GatherCarcass=0`, so the log says once per session that there is a switch
/// for what the player just walked past.
///
/// One line, not one per tick: a corpse stays in the world for a while, the
/// gather tick looks at it several times a second, and `GatherCarcass` is off
/// by default - so anything chattier would be noise in every log of every
/// player who has never asked for skinning. This is the same argument
/// `UNKNOWN_CATCH_CATEGORIES` makes, and it needs no table behind it because
/// there is nothing to say per carcass: the switch is the whole reason.
static CARCASS_PASSED_WITH_SWITCH_OFF: AtomicBool = AtomicBool::new(false);
/// [`CARCASS_PASSED_WITH_SWITCH_OFF`] for a body passed over only because
/// `GatherBodies=0`.
static BODY_PASSED_WITH_SWITCH_OFF: AtomicBool = AtomicBool::new(false);
/// The same, for a friendly body passed over only because
/// `GatherFriendlyBodies=0` while `GatherBodies=1`.
static FRIENDLY_BODY_PASSED_WITH_SWITCH_OFF: AtomicBool = AtomicBool::new(false);

/// Bodies refused by the owner gate (`actors::corpse_owner`), each logged
/// once. Capped like `PASSED_CATCHABLE`: past the cap a refusal is still a
/// refusal, it just is not logged again.
static BODY_OWNED_LOGGED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
const BODY_OWNED_LOGGED_CAP: usize = 200;

/// Log a body the owner gate refused, once per eid.
fn note_owned_body(eid: u32, owner: actors::Owner) {
    {
        let mut seen = BODY_OWNED_LOGGED.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() >= BODY_OWNED_LOGGED_CAP || seen.contains(&eid) {
            return;
        }
        seen.push(eid);
    }
    crate::log!("[gather] body eid={eid:08X} has an owner/trigger (id={}); skipped", owner_text(owner));
}

/// Stream observations into the selector so rejected actors never occupy
/// space in the vector that gets sorted.
fn nearby<'a>(m: &'a MainModule, sc: &'a Scene, range: f32) -> impl Iterator<Item = Nearby> + 'a {
    sc.entries.iter().enumerate().filter_map(move |(slot, &(_, eid, actor))| {
        if actor == sc.player { return None; }
        let pos = actors::actor_position(actor)?;
        let distance = pos.dist(&sc.ppos);
        if !selection::in_range(distance, range) { return None; }
        let kind = actors::classify(m, actor, sc.player);
        let item_status = if kind == Kind::Item { actors::status_bytes(m, actor) } else { None };
        Some(Nearby { slot, eid, pos, distance, kind, item_status })
    })
}

fn details(m: &MainModule, sc: &Scene, candidate: &Nearby) -> Option<Detail> {
    let &(_, _, actor) = sc.entries.get(candidate.slot)?;
    match candidate.kind {
        Kind::Catchable => actors::catch_details(m, actor).map(|(class, row)| Detail::Catch(class, row)),
        Kind::Body | Kind::FriendlyBody => Some(Detail::Body(actors::corpse_owner(actor))),
        Kind::Item | Kind::Unarmed | Kind::Gather => actors::node_identity(m, actor).map(Detail::Node),
        _ => None,
    }
}

fn target(m: &MainModule, sc: &Scene, candidate: Nearby, action: Action) -> Option<GatherTarget> {
    let &(index, eid, actor) = sc.entries.get(candidate.slot)?;
    if eid != candidate.eid { return None; }
    let describe = |what: &str| format!("{what} cat={} type={}", category_text(m, actor), type_text(actor));
    let mut target = GatherTarget {
        index, eid, actor, dist: candidate.distance,
        record: u16::MAX, record_key: None, catch_row: None, cat: 0,
        armed: !matches!(candidate.kind, Kind::Unarmed | Kind::Item),
        body: false, name: String::new(), family: String::new(), mode: action.mode(),
    };
    match action {
        Action::Gather(node, family) => {
            target.record = node.index;
            target.record_key = crate::looter::tables::gimmick_key(m, node.index);
            target.name = node.name.unwrap_or_else(|| format!("rec{}", node.index));
            target.family = format!("{family:?}");
        }
        Action::Item(node) => {
            target.record = node.index;
            target.name = node.name?;
            target.family = "Item".into();
        }
        Action::Catch(class, row) => {
            target.name = describe(class.name());
            target.family = format!("{class:?}");
            target.catch_row = row;
        }
        Action::Skin(corpse) => {
            let (what, family) = match corpse {
                Corpse::FriendlyBody => ("friendly body", "FriendlyBody"),
                Corpse::Body => ("body", "Body"),
                Corpse::Animal => ("carcass", "Carcass"),
            };
            target.name = describe(what);
            target.family = family.into();
            target.body = corpse != Corpse::Animal;
            target.cat = actors::interaction_category(m, actor).unwrap_or(0);
        }
    }
    Some(target)
}

pub(crate) fn nearest_gather(
    m: &MainModule,
    sc: &Scene,
    cfg: &Config,
    available: Available,
    skip: impl Fn(u32) -> bool,
    limits: &mut crate::looter::item_limits::Filter,
) -> Result<GatherTarget, NoTarget> {
    let range = cfg.gather_range;
    let mut unreadable = 0usize;
    let mut family_off_seen = 0usize;
    let mut refused_seen = 0usize;
    let report = |candidate: &Nearby, reason: Rejection| {
        let Some(&(_, eid, a)) = sc.entries.get(candidate.slot) else { return };
        let kind = candidate.kind;
        let d = candidate.distance;
        match reason {
            Rejection::Filtered => {}
            Rejection::Unreadable => unreadable += 1,
            Rejection::Disabled => family_off_seen += 1,
            Rejection::Well => refused_seen += 1,
            Rejection::OwnedBody(owner) => note_owned_body(eid, owner),
            Rejection::UnknownCatch(c) => {
                if first_sighting_of(c) {
                    crate::log!(
                        "[gather] catchable creature cat={c:02X} type={} at {d:.0} m is not a known bug/fish class on this type; skipped (catch one by hand with F7 recording to add it)",
                        type_text(a)
                    );
                }
            }
            Rejection::Ineligible => {
                note_passed_catchable(m, a, eid, kind, d);
                // An interactable gimmick whose record names nothing: a gather
                // node `classify` could not give a family because the record did
                // not read, which is the shape of a moved layout.
                if kind == actors::Kind::Interactable
                    && actors::node_identity(m, a).is_none_or(|id| id.key.is_none() || id.name.is_none())
                {
                    unreadable += 1;
                }
                // A carcass in reach with the switch off is the one non-candidate
                // worth a word, and it gets exactly one per session.
                if kind == actors::Kind::Carcass && !CARCASS_PASSED_WITH_SWITCH_OFF.swap(true, Ordering::Relaxed) {
                    crate::log!(
                        "[gather] a skinnable carcass is {d:.0} m away and GatherCarcass=0, so it is not a target; set [Harvest] GatherCarcass=1 to skin carcasses (said once per session)"
                    );
                }
                // The same once-per-session word for a body, and a separate one
                // for a friendly body passed over only by its own switch.
                if matches!(kind, actors::Kind::Body | actors::Kind::FriendlyBody) {
                    family_off_seen += 1;
                    if !cfg.gather_bodies {
                        if !BODY_PASSED_WITH_SWITCH_OFF.swap(true, Ordering::Relaxed) {
                            crate::log!(
                                "[gather] a body with loot is {d:.0} m away and GatherBodies=0, so it is not a target; set [Harvest] GatherBodies=1 to search bodies (said once per session)"
                            );
                        }
                    } else if kind == actors::Kind::FriendlyBody
                        && !FRIENDLY_BODY_PASSED_WITH_SWITCH_OFF.swap(true, Ordering::Relaxed)
                    {
                        crate::log!(
                            "[gather] a friendly body (citizen, trader, mercenary) with loot is {d:.0} m away and GatherFriendlyBodies=0, so it is not a target; set [Harvest] GatherFriendlyBodies=1 to search those too (said once per session)"
                        );
                    }
                }
            }
        }
    };
    let bag = sc.tabs.as_ref().and_then(|tabs| actors::bag_tab(tabs, cfg.bag_tab));
    if let Some((candidate, action)) = selection::nearest(
        nearby(m, sc, range), cfg, available, skip,
        |a, action| sc.entries.get(a.slot).is_some_and(|&(_, eid, actor)| {
            eid == a.eid && limits.accepts(action, actor, eid, bag)
        }), |a| details(m, sc, a), report,
    ) {
        if let Some(t) = target(m, sc, candidate, action) { return Ok(t); }
        unreadable += 1;
    }
    let why = if family_off_seen > 0 {
        format!("no Gather node within {range:.1} m ({family_off_seen} skipped by the Gather<Family>/GatherBugs/GatherFish/GatherCritters/GatherBodies/GatherFriendlyBodies switches)")
    } else if refused_seen > 0 {
        format!("no Gather node within {range:.1} m ({refused_seen} water well bucket refused: the plugin never takes it, crank and take it yourself)")
    } else {
        format!("no Gather node within {range:.1} m")
    };
    Err(NoTarget { why, unreadable })
}

/// Why [`nearest_gather`] found nothing: the line to log, and how many nodes
/// or ground items in range were passed over because their gimmick record
/// would not read. A nonzero `unreadable` is a fault rather than an empty
/// field, and `autogather::Gatherer::tick` says so even with nothing on
/// cooldown.
#[derive(Debug, Clone)]
pub struct NoTarget {
    pub why: String,
    pub unreadable: usize,
}

impl std::fmt::Display for NoTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)?;
        if self.unreadable > 0 {
            write!(f, " ({} with an unreadable gimmick record)", self.unreadable)?;
        }
        Ok(())
    }
}
