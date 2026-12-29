//! Pickup policy shared by F9 and automatic gathering. Scene indices are
//! opaque to this module. Only the reader knows how to reach an actor.

#![forbid(unsafe_code)]

use super::classification::{
    is_basic_item_record, is_gear_item_record, is_owned_or_special, Catchable, Corpse, CorpseSwitches,
    Kind, NodeIdentity, Owner, StatusBytes, Vec3,
};
use super::config::{never_forge_pickup, Config};
use super::payload::PickupMode;
use desert_core::{collect::Family, creature::CatchClass};

pub fn corpse_switches(cfg: &Config) -> CorpseSwitches {
    CorpseSwitches {
        carcass: cfg.gather_carcass,
        bodies: cfg.gather_bodies,
        friendly_bodies: cfg.gather_friendly_bodies,
    }
}

#[derive(Clone, Copy, Default)]
pub struct Available {
    pub catch: bool,
    pub skin: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Nearby {
    pub slot: usize,
    pub eid: u32,
    pub pos: Vec3,
    pub distance: f32,
    pub kind: Kind,
    pub item_status: Option<StatusBytes>,
}

/// Read these only for a candidate that can still win.
pub enum Detail {
    Node(NodeIdentity),
    Catch(Catchable, Option<u16>),
    Body(Owner),
}

#[derive(Debug)]
pub enum Action {
    Gather(NodeIdentity, Family),
    Item(NodeIdentity),
    Catch(CatchClass, Option<u16>),
    Skin(Corpse),
}

impl Action {
    pub fn mode(&self) -> PickupMode {
        match self {
            Self::Gather(..) => PickupMode::Gather,
            Self::Item(_) => PickupMode::Item,
            Self::Catch(..) => PickupMode::Catch,
            Self::Skin(_) => PickupMode::Skin,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    Ineligible,
    Filtered,
    Unreadable,
    Disabled,
    Well,
    UnknownCatch(u8),
    OwnedBody(Owner),
}

/// Check range before the reader does an expensive component walk.
pub fn in_range(distance: f32, range: f32) -> bool {
    distance.is_finite() && distance <= range
}

/// Keep equal-distance targets in scene order. An armed twin still occupies
/// its spot during cooldown, so test for twins before discarding skipped IDs.
pub fn nearest(
    nearby: impl IntoIterator<Item = Nearby>,
    cfg: &Config,
    available: Available,
    skip: impl Fn(u32) -> bool,
    mut accept: impl FnMut(&Nearby, &Action) -> bool,
    mut read: impl FnMut(&Nearby) -> Option<Detail>,
    mut report: impl FnMut(&Nearby, Rejection),
) -> Option<(Nearby, Action)> {
    let corpses = corpse_switches(cfg);
    let mut actors: Vec<_> = nearby.into_iter().filter(|a| {
        if !in_range(a.distance, cfg.gather_range) {
            return false;
        }
        match a.kind {
            Kind::Catchable if !available.catch => return false,
            Kind::Carcass | Kind::Body | Kind::FriendlyBody if !available.skin => return false,
            _ => {}
        }
        if !a.kind.is_gather_candidate(corpses) {
            report(a, Rejection::Ineligible);
            return false;
        }
        a.kind != Kind::Item || a.item_status.is_some_and(|s| !is_owned_or_special(s))
    }).collect();
    actors.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    for a in &actors {
        if a.kind == Kind::Unarmed && actors.iter().any(|b| b.kind == Kind::Gather && b.pos.dist(&a.pos) < 0.1) {
            continue;
        }
        // Unknown and disabled catches have diagnostics even during cooldown.
        if a.kind != Kind::Catchable && skip(a.eid) {
            continue;
        }
        let action = match a.kind {
            Kind::Catchable => {
                let Some(Detail::Catch(class, row)) = read(a) else { continue };
                let class = match class {
                    Catchable::Unknown(c) => {
                        report(a, Rejection::UnknownCatch(c));
                        continue;
                    }
                    Catchable::Known(class) => class,
                };
                let enabled = match class {
                    CatchClass::Bug => cfg.gather_bugs,
                    CatchClass::Fish => cfg.gather_fish,
                    CatchClass::Critter => cfg.gather_critters,
                };
                if !enabled {
                    report(a, Rejection::Disabled);
                    continue;
                }
                if skip(a.eid) { continue; }
                Action::Catch(class, row)
            }
            Kind::Carcass => Action::Skin(Corpse::Animal),
            Kind::Body | Kind::FriendlyBody => {
                let owner = match read(a) {
                    Some(Detail::Body(owner)) => owner,
                    _ => Owner::Unreadable,
                };
                if owner != Owner::Unowned {
                    report(a, Rejection::OwnedBody(owner));
                    continue;
                }
                Action::Skin(if a.kind == Kind::FriendlyBody { Corpse::FriendlyBody } else { Corpse::Body })
            }
            Kind::Gather | Kind::Unarmed | Kind::Item => {
                let Some(Detail::Node(node)) = read(a) else {
                    report(a, Rejection::Unreadable);
                    continue;
                };
                match node_action(a.kind, node, cfg) {
                    Ok(action) => action,
                    Err(reason) => {
                        report(a, reason);
                        continue;
                    }
                }
            }
            _ => continue,
        };
        if accept(a, &action) { return Some((*a, action)); }
    }
    None
}

fn node_action(kind: Kind, node: NodeIdentity, cfg: &Config) -> Result<Action, Rejection> {
    if kind == Kind::Item {
        let name = node.name.as_deref().ok_or(Rejection::Unreadable)?;
        if !cfg.gather_items || !is_basic_item_record(name) || (!cfg.gather_gear && is_gear_item_record(name)) {
            return Err(Rejection::Filtered);
        }
        return Ok(Action::Item(node));
    }
    let Some(family) = node.family else {
        return Err(if node.key.is_none() || node.name.is_none() { Rejection::Unreadable } else { Rejection::Filtered });
    };
    if never_forge_pickup(node.key, node.name.as_deref()) {
        return Err(Rejection::Well);
    }
    if !cfg.allows_family(family) {
        return Err(Rejection::Disabled);
    }
    Ok(Action::Gather(node, family))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looter::classification::gimmick_kind;
    use crate::looter::config::{WELL_BUCKET_RECORD_KEY, WELL_BUCKET_RECORD_NAME};

    const ALL: Available = Available { catch: true, skin: true };

    fn actor(eid: u32, x: f32, kind: Kind) -> Nearby {
        Nearby {
            slot: eid as usize,
            eid,
            pos: Vec3 { x, y: 0.0, z: 0.0 },
            distance: x.abs(),
            kind,
            item_status: Some(StatusBytes { kind: 0, flag: 0 }),
        }
    }

    fn plant() -> NodeIdentity {
        NodeIdentity { index: 5, key: None, name: Some("marigold_01".into()), family: Some(Family::Foraging) }
    }

    #[test]
    fn plants_need_no_prompt_but_an_armed_twin_takes_precedence_even_on_cooldown() {
        let cfg = Config::default();
        let plant_kind = |armed| gimmick_kind(armed, false, Some(&plant()));
        let unarmed = actor(1, 1.0, plant_kind(false));
        let armed = actor(2, 1.05, plant_kind(true));
        let other = actor(3, 1.2, Kind::Unarmed);
        let pick = |nodes, blocked| {
            let (a, action) = nearest(nodes, &cfg, ALL, |id| id == blocked, |_, _| true,
                |_| Some(Detail::Node(plant())), |_, _| panic!()).unwrap();
            assert!(matches!(action, Action::Gather(_, Family::Foraging)));
            a.eid
        };
        assert_eq!(pick(vec![other, unarmed], 0), 1);
        assert_eq!(pick(vec![other, armed, unarmed], 0), 2);
        assert_eq!(pick(vec![other, armed, unarmed], 2), 3);
    }

    #[test]
    fn missing_events_and_invalid_distances_never_block_a_valid_plant() {
        let cfg = Config { gather_carcass: true, ..Config::default() };
        let candidates = vec![
            actor(1, 1.0, Kind::Catchable), actor(2, 2.0, Kind::Carcass),
            actor(3, f32::NAN, Kind::Gather), actor(4, 6.01, Kind::Gather),
            actor(5, 6.0, Kind::Gather), actor(6, -6.0, Kind::Gather),
        ];
        let mut reads = Vec::new();
        let (winner, _) = nearest(candidates, &cfg, Available::default(), |_| false, |_, _| true, |a| {
            reads.push(a.eid);
            Some(Detail::Node(plant()))
        }, |_, _| panic!()).unwrap();
        assert_eq!(winner.eid, 5);
        assert_eq!(reads, [5], "stable ties, lazy reads, inclusive range");
    }

    #[test]
    fn reject_both_well_identifiers_and_report_unreadable_or_disabled_records() {
        let cfg = Config { gather_foraging: false, ..Config::default() };
        let mut reasons = Vec::new();
        let result = nearest((1..=4).map(|id| actor(id, id as f32, Kind::Gather)),
            &cfg, ALL, |_| false, |_, _| true, |a| {
                let mut node = plant();
                match a.eid {
                    1 => node.key = Some(WELL_BUCKET_RECORD_KEY),
                    2 => node.name = Some(WELL_BUCKET_RECORD_NAME.into()),
                    3 => return None,
                    _ => {}
                }
                Some(Detail::Node(node))
            }, |_, reason| reasons.push(reason));
        assert!(result.is_none());
        assert_eq!(reasons, [Rejection::Well, Rejection::Well, Rejection::Unreadable, Rejection::Disabled]);
    }

    #[test]
    fn item_status_and_gear_filters_run_before_taking_a_ground_drop() {
        let mut nodes = vec![Nearby { item_status: None, ..actor(1, 0.5, Kind::Item) }];
        for kind in [1, 0x0f, 0x11] {
            nodes.push(Nearby { item_status: Some(StatusBytes { kind, flag: 0 }), ..actor(2, 1.0, Kind::Item) });
        }
        nodes.extend([actor(3, 2.0, Kind::Item), actor(4, 3.0, Kind::Item), actor(5, 4.0, Kind::Item)]);
        for gear in [false, true] {
            let cfg = Config { gather_gear: gear, ..Config::default() };
            let (target, action) = nearest(nodes.clone(), &cfg, ALL, |_| false, |_, _| true, |a| {
                let name = match a.eid {
                    3 => "item_quest",
                    4 => "item_basic_ring",
                    5 => "item_basic_onehand",
                    _ => panic!("owned or unreadable status"),
                };
                Some(Detail::Node(NodeIdentity { index: 1, key: None, name: Some(name.into()), family: None }))
            }, |_, _| {}).unwrap();
            assert_eq!(target.eid, if gear { 4 } else { 5 });
            assert!(matches!(action, Action::Item(_)));
        }
    }

    #[test]
    fn body_ownership_fails_closed_and_a_carcass_needs_no_owner_read() {
        let cfg = Config { gather_bodies: true, gather_carcass: true, ..Config::default() };
        let nodes = vec![
            actor(1, 1.0, Kind::FriendlyBody), actor(2, 2.0, Kind::Body),
            actor(3, 3.0, Kind::Body), actor(4, 4.0, Kind::Carcass),
        ];
        let mut reasons = Vec::new();
        let (_, action) = nearest(nodes, &cfg, ALL, |_| false, |_, _| true, |a| match a.eid {
            2 => Some(Detail::Body(Owner::Id(0))),
            3 => None,
            _ => panic!("unexpected owner read"),
        }, |_, reason| reasons.push(reason)).unwrap();
        assert!(matches!(action, Action::Skin(Corpse::Animal)));
        assert_eq!(reasons, [
            Rejection::Ineligible, Rejection::OwnedBody(Owner::Id(0)), Rejection::OwnedBody(Owner::Unreadable),
        ]);
        let cfg = Config { gather_friendly_bodies: true, ..cfg };
        let (_, action) = nearest(vec![actor(1, 1.0, Kind::FriendlyBody)], &cfg, ALL, |_| false, |_, _| true,
            |_| Some(Detail::Body(Owner::Unowned)), |_, _| panic!()).unwrap();
        assert!(matches!(action, Action::Skin(Corpse::FriendlyBody)));
    }

    #[test]
    fn unknown_and_disabled_catches_yield_to_an_eligible_species() {
        let cfg = Config { gather_fish: false, gather_bugs: false, ..Config::default() };
        let nodes = (1..=4).map(|id| actor(id, id as f32, Kind::Catchable));
        let mut reasons = Vec::new();
        let (_, action) = nearest(nodes, &cfg, ALL, |_| false, |_, _| true, |a| {
            let class = match a.eid {
                1 => Catchable::Unknown(0xfa),
                2 => Catchable::Known(CatchClass::Bug),
                3 => Catchable::Known(CatchClass::Fish),
                _ => Catchable::Known(CatchClass::Critter),
            };
            Some(Detail::Catch(class, Some(3850)))
        }, |_, reason| reasons.push(reason)).unwrap();
        assert_eq!(reasons, [Rejection::UnknownCatch(0xfa), Rejection::Disabled, Rejection::Disabled]);
        assert!(matches!(action, Action::Catch(CatchClass::Critter, Some(3850))));
    }
}
