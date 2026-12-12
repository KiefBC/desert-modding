//! Classify plain actor observations. The Windows reader supplies the values.
//! These rules also run in the native test suite.

#![forbid(unsafe_code)]

use desert_core::container_table::ContainerClass;
use desert_core::creature::{self, CatchClass, SpeciesClass};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn dist(&self, o: &Vec3) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2) + (self.z - o.z).powi(2)).sqrt()
    }
}

/// What a nearby actor is, by the reference mod's structural rules
/// (`FUN_180013f10`), names not required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Player,
    Character,
    /// A creature the game lets the player catch by hand: an insect, a fish,
    /// or something whose class is not yet known. See `actors::catch_class` for the
    /// rule, its evidence, and which classes are actually taken - this kind
    /// only says "the game shapes it like a catchable creature", which is why
    /// the survey lists all of them.
    Catchable,
    /// A dead animal the player can skin: the same actor shape as
    /// [`Kind::Catchable`] with the dead flag set. See
    /// `actors::is_skinnable_carcass` for the rule and the live readings behind it.
    /// Targeted only when `[Harvest] GatherCarcass=1`, which is off by
    /// default; the survey lists one either way.
    Carcass,
    /// A dead animal with nothing left to give: the drops were rolled and
    /// every row has been granted. Never a candidate, whatever `GatherCarcass`
    /// says, and kept as its own kind rather than folded into
    /// [`Kind::Character`] so that `review` retires it and no corpse can ever
    /// reach `catch_class`. See `actors::carcass_has_drops`.
    CarcassEmpty,
    /// A dead hostile person or monster with loot left: the species table
    /// files its `characterinfo` record as `SpeciesClass::Body` (not
    /// `Animal_*`, has `Dead_Loot`, in `CharacterGroup_Ally_Enemy`, or in no
    /// ally group with `isEnableFriendly` 0: bandits, criminals, monsters). Searched with the same dead-drop event as a carcass, and
    /// targeted only when `[Harvest] GatherBodies=1`, off by default. See
    /// [`corpse_kind`].
    Body,
    /// [`Kind::Body`] for a person who was not an enemy
    /// (`SpeciesClass::FriendlyBody`: `Ally_NPC`, `Ally_Guard` or
    /// `Ally_Mercenary`, or no ally group with `isEnableFriendly` 1: citizens,
    /// traders, named uniques, mercenaries). Targeted only when both
    /// `GatherBodies=1` and `GatherFriendlyBodies=1`.
    FriendlyBody,
    /// A dead body of either kind with nothing left on it. Never a candidate,
    /// retired by `review` exactly like [`Kind::CarcassEmpty`].
    BodyEmpty,
    /// Gimmick with the +0xE0 interaction object whose record is a known
    /// gather record (Foraging/Logging/Mining/Ore/Money).
    Gather,
    /// Gimmick with an interaction object but some other record (gate, puzzle...).
    Interactable,
    /// An item on the ground: the +0xC0 instance object, or an `item_*`
    /// gimmick record (ore chunks are `item_basic_onehand` with neither object).
    Item,
    /// Gimmick with an instance object that references the player: equipment.
    Equipment,
    /// Gimmick with neither object but a known gather record
    /// (Foraging/Logging/Mining/Ore/Money): a node the game has not armed
    /// with an interaction object (ore droppings beyond the one in focus).
    /// The reference mod's AutoArm exists for these.
    ///
    /// The placed coin props land here too, and only here: surveyed on
    /// 2026-09-13 they carry neither an interaction object nor an instance
    /// object, so before `Family::Money` existed they fell through to
    /// [`Kind::Inert`] for want of a family rather than for any structural
    /// reason. `Config::gather_money` is what decides whether one is
    /// actually targeted.
    Unarmed,
    /// Gimmick with neither object and no gather record: the empty twin of a
    /// node, scenery, or not yet loaded.
    Inert,
    Other,
}

impl Kind {
    /// All variants for the exhaustive selection tests.
    pub const ALL: [Kind; 15] = [
        Kind::Player,
        Kind::Character,
        Kind::Catchable,
        Kind::Carcass,
        Kind::CarcassEmpty,
        Kind::Body,
        Kind::FriendlyBody,
        Kind::BodyEmpty,
        Kind::Gather,
        Kind::Interactable,
        Kind::Item,
        Kind::Equipment,
        Kind::Unarmed,
        Kind::Inert,
        Kind::Other,
    ];

    /// Whether the gatherer may aim an event at this kind. The one definition:
    /// `game::nearest_gather` picks targets with it and `autogather::review` asks
    /// whether a target it already sent at is still one, and the two drifting
    /// apart is how a target gets sent at and then never retired.
    pub fn is_gather_candidate(self, corpses: CorpseSwitches) -> bool {
        match self {
            Kind::Gather | Kind::Unarmed | Kind::Item | Kind::Catchable => true,
            Kind::Carcass => corpses.carcass,
            Kind::Body => corpses.bodies,
            // "Also": a friendly body needs both switches.
            Kind::FriendlyBody => corpses.bodies && corpses.friendly_bodies,
            // An emptied carcass or body is never a target. Firing at one
            // grants nothing, and counting the refusal is what used to switch
            // auto-gather off after three corpses.
            Kind::CarcassEmpty | Kind::BodyEmpty => false,
            Kind::Player
            | Kind::Character
            | Kind::Interactable
            | Kind::Equipment
            | Kind::Inert
            | Kind::Other => false,
        }
    }
}

/// The three corpse switches [`Kind::is_gather_candidate`] takes:
/// `[Harvest] GatherCarcass`, `GatherBodies` and `GatherFriendlyBodies`.
/// Plain values rather than the ini's `Config`, because this module knows
/// nothing about the ini and should not start to; `selection::corpse_switches`
/// builds one from the live config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CorpseSwitches {
    pub carcass: bool,
    pub bodies: bool,
    pub friendly_bodies: bool,
}

/// What a dead actor is, before asking whether anything is left on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corpse {
    /// An animal: skinned as a carcass.
    Animal,
    /// A hostile person or monster (`SpeciesClass::Body`).
    Body,
    /// A person who was not an enemy (`SpeciesClass::FriendlyBody`).
    FriendlyBody,
}

/// The actor types a body is accepted on: every type `events::creature_preflight`
/// knows how to check (3, and the 4/5/6 branch whose owner record it also
/// proves readable). The bodies seen in game on 26361232 (bandits, the
/// Wandering Freesword) all read type 3.
pub const BODY_TYPES: [u8; 4] = [3, 4, 5, 6];

/// Decide what a dead actor is, from its type byte, its species class and its
/// interaction category byte. Pure, so the rule is tested without the game.
///
/// - A **body species** decides on its own: `Body` / `FriendlyBody` on any of
///   [`BODY_TYPES`].
/// - A **protected species** (`SpeciesClass::Protected`: the player's own
///   characters and their doubles) is `None` on every type: never searched,
///   and never skinned as an animal either. This is what keeps bandits on class 0x5A, which
///   `creature::NPC_CLASSES` does not list, from being skinned as animals.
/// - An **animal species** (Bug, Fish, Critter, NotHandCatchable) is an
///   animal on a catchable type, whatever its class byte: the species table
///   decides, not the class blacklist.
/// - An **unknown species** (the table not read yet, or a name it does not
///   hold) is the old rule exactly: a catchable type and a class byte not on
///   `creature::NPC_CLASSES`.
///
/// `None` means "not a corpse this module acts on": `classify` falls through
/// to `catch_class` as it always has.
pub fn corpse_kind(ty: u8, species: Option<SpeciesClass>, category: Option<u8>) -> Option<Corpse> {
    match species {
        Some(SpeciesClass::Body) => BODY_TYPES.contains(&ty).then_some(Corpse::Body),
        Some(SpeciesClass::FriendlyBody) => BODY_TYPES.contains(&ty).then_some(Corpse::FriendlyBody),
        Some(SpeciesClass::Protected) => None,
        Some(SpeciesClass::Bug | SpeciesClass::Fish | SpeciesClass::Critter | SpeciesClass::NotHandCatchable) => {
            creature::CATCHABLE_TYPES.contains(&ty).then_some(Corpse::Animal)
        }
        None => (creature::CATCHABLE_TYPES.contains(&ty) && !category.is_some_and(creature::is_npc_class))
            .then_some(Corpse::Animal),
    }
}

/// The owner id of a corpse nobody owns: `-1` as a `u64`.
pub const NO_OWNER: u64 = u64::MAX;

/// What `actors::corpse_owner` read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The game's own reading is `-1`: free to loot.
    Unowned,
    /// Owned, or carrying a quest trigger: the game refuses its own loot
    /// interaction here.
    Id(u64),
    /// A read failed: refused, because the plugin cannot tell.
    Unreadable,
}

/// The game's own corpse-loot gate, as a pure function of what was read:
/// `rec` is the `u64` at `sub+0x118` (`None` when the read failed), `id` the
/// `u64` at `rec+0x20` (`None` when that read failed or was not made).
///
/// On 26361232 the catch/carcass function holding the catch-count site
/// (`0x2DD61E0`) reads, at `+0x2DD65B7`:
///
/// ```text
/// rcx = [r15+0x68]; rbx = [rcx+0x118]
/// test rbx,rbx; jne -> rbx = [rbx+0x20]      ; owner id
///               else  rbx = -1                ; no record: unowned
/// cmp byte [[rcx+0x20]+0x293], 0; je -> alive branch
/// cmp rbx, -1; je -> loot                    ; else error, nothing granted
/// ```
///
/// so a **null** record is unowned to the game, and so it is here; only a
/// failed read is refused. The same gate was read statically on 25116796 /
/// 25246367 (`FUN_142a73c20` / `FUN_142a75360`, `docs/reference-internals.md`
/// section 17.3, `docs/findings/2026-09-15-skinning.md` section 3) with the
/// dead flag at `+0x273`.
pub fn owner_verdict(rec: Option<u64>, id: Option<u64>) -> Owner {
    match (rec, id) {
        (None, _) => Owner::Unreadable,
        (Some(0), _) => Owner::Unowned,
        (Some(_), None) => Owner::Unreadable,
        (Some(_), Some(NO_OWNER)) => Owner::Unowned,
        (Some(_), Some(x)) => Owner::Id(x),
    }
}

/// The take-able container class of a gimmick record key, `None` for every
/// other record (`desert_core::container_table`). Read by the F11 survey's
/// `container=` label only: nothing targets these records.
pub fn container_class(key: u32) -> Option<ContainerClass> {
    desert_core::container_table::container_class(key)
}

/// Gimmick records that stand for a physical item lying on the ground.
pub fn is_ground_item_record(name: &str) -> bool {
    name.starts_with("item_")
}

/// The subset we are willing to pick up: generic drops such as ore chunks,
/// never quest or special items.
pub fn is_basic_item_record(name: &str) -> bool {
    name.starts_with("item_basic")
}

/// Dropped gear (`item_basic_equip_*`, e.g. a sword lying in the grass).
/// Outside the gathering scope; taken only when `GatherGear=1`.
pub fn is_gear_item_record(name: &str) -> bool {
    GEAR_RECORD_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// The `item_basic_*` carrier records that hand over armour or jewellery, by
/// prefix. `item_basic_equip` and `_equip_offset` were the only two matched
/// until 2026-09-21; the other thirteen (`_fabric_*`, `_leather_*`, `_steel_*`
/// armour/boots/gloves, and the four jewellery pieces) carried gear past
/// `GatherGear=0` unnoticed. The list is the `catch_equip`-tagged rows of
/// `docs/findings/2026-09-12-drop-carriers.md` section 1; weapons
/// (`item_basic_onehand`, `_twohand`) and horse tack are deliberately not here,
/// they were never "gear" in the ini's sense.
pub const GEAR_RECORD_PREFIXES: [&str; 8] = [
    "item_basic_equip",
    "item_basic_fabric_",
    "item_basic_leather_",
    "item_basic_steel_",
    "item_basic_necklace",
    "item_basic_ring",
    "item_basic_earring",
    "item_basic_belt",
];

/// What the node is, by its gimmick record.
#[derive(Debug, Clone)]
pub struct NodeIdentity {
    pub index: u16,
    pub key: Option<u32>,
    pub name: Option<String>,
    pub family: Option<crate::collect::Family>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusBytes {
    pub kind: u8,
    pub flag: u8,
}

/// Shop goods, quest items and decoration are never picked up.
pub fn is_owned_or_special(st: StatusBytes) -> bool {
    matches!(st.kind, 1 | 0x0F | 0x11)
}

/// What this plugin makes of a would-be [`Kind::Character`] that the build
/// says is a creature the player can catch by hand.
///
/// `Unknown(c)` is a creature that passes the type-and-status gate but whose
/// `actors::interaction_category` byte has never been seen on a creature we have
/// actually caught, on that type (`desert_core::creature` holds the two lists
/// and the evidence for them; a class-0x23 deer on type 3 is one). It is **never targeted**, and it is a variant rather
/// than a `None` because the looter has something to say about it: the class
/// is reported once per value per session so the lists can be grown from a
/// real log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Catchable {
    Known(CatchClass),
    Unknown(u8),
}

impl Catchable {
    /// The looter's view of a type byte and an `actors::interaction_category`
    /// byte: the shared class when it is one a recorded catch has shown on
    /// that type, `Unknown` otherwise. Nothing here may invent a class - see
    /// `desert_core::creature`, and its `FISH_TYPES` for why the type is
    /// asked (0x23 is a fish on type 6 and a deer on type 3).
    ///
    /// `species` is `crate::species::class` for the actor's species row. A
    /// known species decides on its own (`creature::catch_class_by_species`):
    /// a Bug, Fish or Critter species is `Known` whatever the class byte, and
    /// a `NotHandCatchable` one (a duck, a raccoon) is `None` - not a catch
    /// candidate at all, so it is never `Kind::Catchable` and never reported
    /// as an unknown class either. An unknown species is the class bytes.
    pub fn of(ty: u8, cat: u8, species: Option<SpeciesClass>) -> Option<Self> {
        // A person or monster (`Body`, `FriendlyBody`) is no more a catch
        // than a duck is.
        if creature::is_never_a_catch(species) {
            return None;
        }
        Some(match creature::catch_class_by_species(ty, cat, species) {
            Some(c) => Catchable::Known(c),
            None => Catchable::Unknown(cat),
        })
    }
}


impl Corpse {
    pub fn kind(self, has_drops: bool) -> Kind {
        match (self, has_drops) {
            (Self::Animal, true) => Kind::Carcass,
            (Self::Animal, false) => Kind::CarcassEmpty,
            (Self::Body, true) => Kind::Body,
            (Self::FriendlyBody, true) => Kind::FriendlyBody,
            (Self::Body | Self::FriendlyBody, false) => Kind::BodyEmpty,
        }
    }
}

/// An interaction alone does not prove a node is gatherable. A recognized
/// family can also identify a plant with no interaction object.
pub fn gimmick_kind(interaction: bool, instance: bool, node: Option<&NodeIdentity>) -> Kind {
    match (interaction, instance, node) {
        (true, _, Some(n)) if n.family.is_some() => Kind::Gather,
        (true, _, _) => Kind::Interactable,
        (false, true, _) => Kind::Item,
        (_, _, Some(n)) if n.family.is_some() => Kind::Unarmed,
        (_, _, Some(n)) if n.name.as_deref().is_some_and(is_ground_item_record) => Kind::Item,
        _ => Kind::Inert,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GatherGear=0` is a promise about every armour and jewellery carrier,
    /// not just the two `item_basic_equip*` records it used to match.
    #[test]
    fn gather_gear_covers_every_armour_and_jewellery_carrier() {
        for gear in [
            "item_basic_equip", "item_basic_equip_offset",
            "item_basic_fabric_armor", "item_basic_fabric_boots", "item_basic_fabric_gloves",
            "item_basic_leather_armor", "item_basic_leather_boots", "item_basic_leather_gloves",
            "item_basic_steel_armor", "item_basic_steel_boots", "item_basic_steel_gloves",
            "item_basic_necklace", "item_basic_ring", "item_basic_earring", "item_basic_belt",
        ] {
            assert!(is_gear_item_record(gear), "{gear}");
        }
        for not_gear in [
            "item_basic_onehand", "item_basic_twohand", "item_basic_arrow", "item_basic_dish",
            "item_basic_horse_armor", "item_basic_backpack", "item_basic_kuku_money", "item_basic_metal",
        ] {
            assert!(!is_gear_item_record(not_gear), "{not_gear}");
        }
    }

    /// What the *shared* class bytes are, and that no other byte maps to one,
    /// is asserted in `desert_core::creature` next to the lists themselves.
    /// What this file owes is the other half of the rule: a category byte the
    /// core does not recognise must come back as `Unknown`, never as a class,
    /// because `game::nearest_gather` targets `Known` and only reports
    /// `Unknown`. A creature we have never watched being caught is not taken.
    #[test]
    fn an_unrecognised_category_is_never_a_class() {
        // 0x20 is the birds-in-flight class of section 15.5; the rest are the
        // unidentified species the same surveys turned up, plus the ends.
        for cat in [0x00, 0x20, 0x2C, 0xFF] {
            for ty in [3u8, 6] {
                assert_eq!(Catchable::of(ty, cat, None), Some(Catchable::Unknown(cat)), "type {ty} 0x{cat:02X}");
            }
        }
        // A fish class on the deer's type is not a fish, and that holds for
        // 0x44 (a fish on type 6 since 26361232) as for 0x23.
        assert_eq!(Catchable::of(3, 0x23, None), Some(Catchable::Unknown(0x23)));
        assert_eq!(Catchable::of(3, 0x44, None), Some(Catchable::Unknown(0x44)));
    }

    /// The candidate set is the one thing `game::nearest_gather` and
    /// `autogather::Gatherer::review` must agree on, and it is pure logic, so
    /// it is the part of the skinning change that can honestly be tested
    /// without the game. What matters is the two edges: a `Carcass` is a
    /// candidate exactly when `GatherCarcass` is on, and nothing else in the
    /// enum changes answer when that switch moves.
    #[test]
    fn a_carcass_is_a_candidate_only_while_gathercarcass_is_on() {
        assert!(Kind::Carcass.is_gather_candidate(sw(true, false, false)));
        assert!(!Kind::Carcass.is_gather_candidate(sw(false, true, true)));
        for k in [Kind::Gather, Kind::Unarmed, Kind::Item, Kind::Catchable] {
            for s in every_switch() {
                assert!(k.is_gather_candidate(s), "{k:?} is a candidate regardless of the switches");
            }
        }
        // Scenery, the player, live characters, his own equipment and the
        // interactables are never aimed at, and turning skinning on must not
        // sweep any of them in.
        // An emptied carcass belongs in this list and not beside `Carcass`:
        // firing at one grants nothing, and it was counting those refusals
        // that switched auto-gather off after three corpses. `GatherCarcass=1`
        // must not bring it back.
        for k in [
            Kind::Inert,
            Kind::Player,
            Kind::Character,
            Kind::Equipment,
            Kind::Interactable,
            Kind::Other,
            Kind::CarcassEmpty,
            Kind::BodyEmpty,
        ] {
            for s in every_switch() {
                assert!(!k.is_gather_candidate(s), "{k:?} must never be a candidate");
            }
        }
    }

    fn sw(carcass: bool, bodies: bool, friendly_bodies: bool) -> CorpseSwitches {
        CorpseSwitches { carcass, bodies, friendly_bodies }
    }

    fn every_switch() -> Vec<CorpseSwitches> {
        let mut v = Vec::new();
        for c in [false, true] {
            for b in [false, true] {
                for f in [false, true] {
                    v.push(sw(c, b, f));
                }
            }
        }
        v
    }

    /// A hostile body needs `GatherBodies`, a friendly one needs that and
    /// `GatherFriendlyBodies` ("also"), and neither follows `GatherCarcass`.
    #[test]
    fn bodies_follow_their_own_switches() {
        for s in every_switch() {
            assert_eq!(Kind::Body.is_gather_candidate(s), s.bodies, "{s:?}");
            assert_eq!(Kind::FriendlyBody.is_gather_candidate(s), s.bodies && s.friendly_bodies, "{s:?}");
            assert_eq!(Kind::Carcass.is_gather_candidate(s), s.carcass, "{s:?}");
        }
    }

    /// The take-able containers are found by gimmick key; ground items,
    /// chests and furniture doors are not containers.
    #[test]
    fn containers_are_found_by_key() {
        assert_eq!(container_class(1005717), Some(ContainerClass::ItemContainer)); // donation box
        assert_eq!(container_class(1004116), Some(ContainerClass::ItemContainer)); // breakable sack 06
        assert_eq!(container_class(1004949), Some(ContainerClass::FurnitureDrop)); // cabinet drop
        assert_eq!(container_class(1000425), None); // treasurebox_small_01, a chest
        assert_eq!(container_class(1006143), None); // a cabinet door
        assert_eq!(container_class(1000022), None); // a ground item
    }

    /// No container can become a `GatherItems` target: that path takes only
    /// `item_basic*` records, and no row of the generated table is named like
    /// one (the names are the row comments). In game these are broken apart,
    /// never taken.
    #[test]
    fn no_container_is_a_ground_item_target() {
        let src = include_str!("../../../desert-core/src/container_table.rs");
        let names: Vec<&str> = src
            .lines()
            .filter(|l| l.contains(", ContainerClass::") && l.trim_start().starts_with('('))
            .filter_map(|l| l.split_once("// ").map(|(_, n)| n.trim()))
            .collect();
        assert_eq!(names.len(), desert_core::container_table::CONTAINERS.len());
        for name in names {
            assert!(!is_ground_item_record(name) && !is_basic_item_record(name), "{name}");
        }
    }

    /// The species decides what a corpse is once the table is read; the
    /// class blacklist only answers for an unknown species.
    #[test]
    fn the_species_decides_what_a_corpse_is() {
        // The 0x5A bandit: unknown species passes the blacklist (the bug the
        // table fixes); a Body species is a body.
        assert_eq!(corpse_kind(3, None, Some(0x5A)), Some(Corpse::Animal));
        assert_eq!(corpse_kind(3, Some(SpeciesClass::Body), Some(0x5A)), Some(Corpse::Body));
        // 0x66 / 0x71 bodies: refused by the blacklist when unknown, bodies
        // by species - the Freesword (class 0x66) is a friendly one.
        for cat in [0x66u8, 0x71, 0x21, 0x33] {
            assert_eq!(corpse_kind(3, None, Some(cat)), None, "0x{cat:02X}");
            assert_eq!(corpse_kind(3, Some(SpeciesClass::Body), Some(cat)), Some(Corpse::Body));
            assert_eq!(corpse_kind(3, Some(SpeciesClass::FriendlyBody), Some(cat)), Some(Corpse::FriendlyBody));
        }
        // Every body type, and nothing outside them.
        for ty in BODY_TYPES {
            assert_eq!(corpse_kind(ty, Some(SpeciesClass::Body), None), Some(Corpse::Body), "type {ty}");
        }
        for ty in [0u8, 1, 2, 7, 8] {
            assert_eq!(corpse_kind(ty, Some(SpeciesClass::Body), None), None, "type {ty}");
            assert_eq!(corpse_kind(ty, Some(SpeciesClass::FriendlyBody), None), None, "type {ty}");
        }
        // A protected species is never a corpse this module acts on, on any
        // type and class: not a body, and not an animal either.
        for ty in 0u8..=255 {
            for cat in [None, Some(0x5Au8), Some(0x66), Some(0xD9), Some(0x80)] {
                assert_eq!(corpse_kind(ty, Some(SpeciesClass::Protected), cat), None, "type {ty} {cat:?}");
            }
        }
        // An animal species is a carcass whatever its class byte, even one on
        // the NPC list, and only on a catchable type.
        for sp in [SpeciesClass::Bug, SpeciesClass::Fish, SpeciesClass::Critter, SpeciesClass::NotHandCatchable] {
            assert_eq!(corpse_kind(6, Some(sp), Some(0x66)), Some(Corpse::Animal), "{sp:?}");
            assert_eq!(corpse_kind(3, Some(sp), None), Some(Corpse::Animal), "{sp:?}");
            assert_eq!(corpse_kind(4, Some(sp), Some(0xD9)), None, "{sp:?}");
        }
        // Unknown species: the old rule, an unreadable class included.
        assert_eq!(corpse_kind(6, None, Some(0xD9)), Some(Corpse::Animal));
        assert_eq!(corpse_kind(6, None, None), Some(Corpse::Animal));
        assert_eq!(corpse_kind(4, None, Some(0xD9)), None);
    }

    /// The owner gate reads as the game's does: a null record and an id of
    /// -1 are unowned, any other id is owned, and a failed read refuses.
    #[test]
    fn the_owner_gate_matches_the_game() {
        assert_eq!(owner_verdict(None, None), Owner::Unreadable);
        assert_eq!(owner_verdict(None, Some(NO_OWNER)), Owner::Unreadable);
        assert_eq!(owner_verdict(Some(0), None), Owner::Unowned);
        assert_eq!(owner_verdict(Some(0x1_0000), None), Owner::Unreadable);
        assert_eq!(owner_verdict(Some(0x1_0000), Some(NO_OWNER)), Owner::Unowned);
        assert_eq!(owner_verdict(Some(0x1_0000), Some(0)), Owner::Id(0));
        assert_eq!(owner_verdict(Some(0x1_0000), Some(0xB000_0123)), Owner::Id(0xB000_0123));
    }

    /// Every `Kind` has to appear in the test above, or a variant added later
    /// gets no decision recorded for it. `is_gather_candidate` is exhaustive so
    /// the compiler forces the *match* arm; nothing forces the assertion, and
    /// the arm without the assertion is how a wrong default ships quietly.
    #[test]
    fn every_kind_is_covered_by_the_candidate_test() {
        let covered = [
            Kind::Gather,
            Kind::Unarmed,
            Kind::Item,
            Kind::Catchable,
            Kind::Carcass,
            Kind::CarcassEmpty,
            Kind::Body,
            Kind::FriendlyBody,
            Kind::BodyEmpty,
            Kind::Inert,
            Kind::Player,
            Kind::Character,
            Kind::Equipment,
            Kind::Interactable,
            Kind::Other,
        ];
        assert_eq!(covered.len(), Kind::ALL.len());
        for k in Kind::ALL {
            assert!(covered.contains(&k), "{k:?} is not named in the candidate test");
        }
    }

    #[test]
    fn the_recorded_categories_carry_the_core_class_through() {
        let known = |c| Some(Catchable::Known(c));
        assert_eq!(Catchable::of(6, 0x80, None), known(CatchClass::Bug));
        assert_eq!(Catchable::of(3, 0x80, None), known(CatchClass::Bug));
        assert_eq!(Catchable::of(6, 0x23, None), known(CatchClass::Fish));
        assert_eq!(Catchable::of(6, 0x65, None), known(CatchClass::Fish));
        assert_eq!(Catchable::of(6, 0x83, None), known(CatchClass::Fish));
        // The Rice Fish: the insects' class on type 6, a fish by its species.
        assert_eq!(Catchable::of(6, 0x80, Some(SpeciesClass::Fish)), known(CatchClass::Fish));
        assert_eq!(Catchable::of(3, 0x80, Some(SpeciesClass::Bug)), known(CatchClass::Bug));
        // A critter only ever comes from its species.
        assert_eq!(Catchable::of(6, 0x20, Some(SpeciesClass::Critter)), known(CatchClass::Critter));
        // The raccoon (row 6684 on 26361232) reads the insects' 0x80 and is
        // carried and skinned: not a catch candidate at all, on either type.
        for ty in [6u8, 3] {
            assert_eq!(Catchable::of(ty, 0x80, Some(SpeciesClass::NotHandCatchable)), None, "type {ty}");
            assert_eq!(Catchable::of(ty, 0x23, Some(SpeciesClass::NotHandCatchable)), None, "type {ty}");
            // A living bandit or citizen is never a catch candidate either.
            assert_eq!(Catchable::of(ty, 0x66, Some(SpeciesClass::Body)), None, "type {ty}");
            assert_eq!(Catchable::of(ty, 0x80, Some(SpeciesClass::FriendlyBody)), None, "type {ty}");
            assert_eq!(Catchable::of(ty, 0x80, Some(SpeciesClass::Protected)), None, "type {ty}");
            assert_eq!(Catchable::of(ty, 0x23, Some(SpeciesClass::Protected)), None, "type {ty}");
        }
    }
}
