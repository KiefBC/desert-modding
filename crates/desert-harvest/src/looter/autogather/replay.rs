//! Build 27311695. Reconstruct each logged target in owned memory and drive
//! the real worker and sweep. The game calls end at events::simulated.

use super::*;
use crate::looter::{entry, events::simulated, tables};
use crate::{gatherer, safe, telemetry};

const CAPTURE: &str = include_str!("../../../tests/fixtures/pickups-27311695.tsv");

// The fixture owns all allocations until the last sweep. Use literal offsets
// from the observed layout so changes to the production readers get tested.
#[derive(Default)]
struct Memory(Vec<Vec<u8>>);

impl Memory {
    fn block(&mut self, size: usize) -> usize {
        let mut bytes = vec![0; size];
        let addr = bytes.as_mut_ptr() as usize;
        self.0.push(bytes);
        addr
    }

    fn put<T: safe::Scalar>(&mut self, at: usize, value: T) {
        let bytes = value.encode();
        let len = bytes.as_ref().len();
        let dst = self.0.iter_mut().find_map(|buf| {
            let off = at.checked_sub(buf.as_ptr() as usize)?;
            buf.get_mut(off..off.checked_add(len)?)
        }).expect("fixture write outside owned storage");
        dst.copy_from_slice(bytes.as_ref());
    }

    fn link(&mut self, field: usize, size: usize) -> usize {
        let addr = self.block(size);
        self.put(field, addr);
        addr
    }

    fn table(&mut self, slot: usize, count: usize) -> usize {
        let mgr = self.link(slot, 0x28);
        self.put(mgr + 0x20, count as u32);
        self.link(mgr + 0x18, 48 * count)
    }

    fn record(&mut self, entries: usize, index: usize, key: u32, name: &str) {
        let entry = entries + 48 * index;
        self.put(entry, key);
        let obj = self.link(entry + 8, 8);
        let chars = self.link(obj, 128);
        for (i, byte) in name.bytes().enumerate() {
            self.put(chars + i, byte);
        }
    }
}

struct SceneFixture {
    mem: Memory,
    module: MainModule,
    world: World,
    player_tf: usize,
    inventory: usize,
    tab: usize,
    slot: usize,
    nodes: usize,
}

impl SceneFixture {
    fn new() -> Self {
        let mut mem = Memory::default();
        let base = mem.block(64);
        let mut module = MainModule::locate().unwrap();
        module.base = base;
        module.size = 64;
        let nodes = mem.table(base, 1);
        let species = mem.table(base + 8, 4032);
        mem.record(species, 101, 10, "Boss_Caliburn");
        mem.record(species, 102, 11, "NDEM_Citizen_14601");
        mem.record(species, 103, 12, "Kliff");
        mem.record(species, 3850, 1000812, "Animal_Baby_Hedgehog_Wild_1");
        mem.record(species, 3891, 1, "Animal_Insect_Camel_Cricket");
        mem.record(species, 4031, 2, "Animal_Small_Beyaz_Fish_Wild_1");
        tables::replay_slots(base);
        actors::use_native_components();
        crate::species::tick();
        assert!(crate::species::built());

        let client = mem.link(base + 16, 0x38);
        let manager = mem.link(client + 0x30, 0x498);
        let player = mem.link(manager + 0x50, 0x200);
        mem.put(player + 0x60, 0xA0100001u32);
        let sub = mem.link(player + 0x68, 0x1a8);
        let player_tf = mem.link(sub + 0x1a0, 0x538);
        let link = mem.link(player + 0xa0, 0xd8);
        mem.put(link + 0xd0, player);
        mem.link(sub + 0x120, 0x40);
        let inventory = mem.link(sub + 0xb8, 0x28);
        let tabs = mem.link(inventory + 0x18, 8);
        mem.put(inventory + 0x20, 1u32);
        let tab = mem.link(tabs, 0x18);
        mem.put(tab + 0x10, 1i16);
        mem.put(tab + 0x12, 144i16);
        mem.put(tab + 0x14, 145i16);
        let container = mem.link(manager + 8, 0xb0);
        let values = mem.link(container + 0xa0, 8);
        mem.put(container + 0x90, 1u32);
        mem.put(container + 0x94, 1u32);
        mem.put(container + 0x98, values);
        let slot = mem.link(values, 16);
        let anchors = game::Anchors { client_slot: Some(base + 16), ..Default::default() };
        let world = game::find_world(&module, &anchors).unwrap();

        mem.link(base + 24, 0x40);
        let event = mem.block(0x80);
        mem.link(event + 0x70, 20);
        let descriptor = mem.block(0x20);
        simulated::install(base + 24, event, descriptor);
        Self { mem, module, world, player_tf, inventory, tab, slot, nodes }
    }

    fn target(&mut self, name: &str, eid: u32, metres: f32) -> usize {
        let mem = &mut self.mem;
        mem.put(self.slot + 4, eid);
        let actor = mem.link(self.slot + 8, 0x200);
        mem.put(actor + 0x60, eid);
        let sub = mem.link(actor + 0x68, 0x1a8);
        let tf = mem.link(sub + 0x1a0, 0x538);
        mem.put(tf + 0xb4, metres);
        let ty = mem.link(actor + 0x88, 8);
        let status = mem.link(sub + 0x20, 0x340);
        mem.put(status, self.module.base);
        let (kind, class, row) = match name {
            "bug" => (6u8, 0x80u8, 3891u16),
            "fish" => (6, 0x23, 4031),
            "hedgehog" | "carcass" => (3, 0x75, 3850),
            "body" => (3, 0x5a, 101),
            "friendly" | "guard" => (3, 0x5a, 102),
            "protected" => (3, 0x5a, 103),
            "dog" => (3, 0x75, 6506),
            "bear" => (3, 0x75, 3419),
            "goose" => (6, 0x2c, 6640),
            "wild_fish" => (6, 0x23, 4027),
            _ => {
                mem.put(ty + 1, 7u8);
                let comp = mem.link(sub + 0x30, 0x100);
                mem.put(comp, self.module.base);
                let key = match name {
                    "item_basic_onehand" => 18010001,
                    _ => crate::collect::COLLECT_RECORDS.iter().find(|r| r.1 == name).unwrap().0,
                };
                mem.record(self.nodes, 0, key, name);
                return actor;
            }
        };
        mem.put(ty + 1, kind);
        mem.put(status + 0x5a, class);
        mem.put(status + 0x30, row);
        let owner = mem.link(sub + 0x118, 0x30);
        let control = mem.link(sub + 0x40, 8);
        mem.put(control, self.module.base);
        if matches!(name, "carcass" | "body" | "friendly" | "protected") {
            mem.put(status + 0x293, 1u8);
            mem.put(owner + 0x20, u64::MAX);
            return mem.link(sub + 0xc8, 0x70);
        }
        // The grant handler sees a different object with the same entity ID.
        let grant = mem.block(0x200);
        mem.put(grant + 0x60, eid);
        mem.put(grant + 0x68, sub);
        mem.put(grant + 0x88, ty);
        grant
    }
}

fn settings(extra: &str) -> Config {
    let ini = format!("[Harvest]\nEnabled=1\nAutoGather=1\nGatherGear=1\nBugs=36\nFish=10\nCritters=26\n{extra}");
    let (cfg, warnings) = crate::config::parse(&ini);
    assert!(warnings.is_empty(), "{warnings:?}");
    gatherer::config::LIVE.publish(&cfg.gatherer);
    cfg.looter
}

fn captured_pickups(f: &mut SceneFixture, debug: bool) {
    use std::sync::atomic::Ordering;
    let before = events::sent_count();
    let dumps = simulated::PAYLOAD_DUMPS.load(Ordering::Relaxed);
    let mut g = Gatherer::new(&settings(if debug { "Debug=1" } else { "" }));
    for (index, line) in CAPTURE.lines().skip(1).enumerate() {
        let parts: Vec<_> = line.split('\t').collect();
        let [name, id, metres, payload] = parts[..] else { panic!("bad fixture {line}") };
        let eid = u32::from_str_radix(id, 16).unwrap();
        let grant = f.target(name, eid, metres.parse().unwrap());
        g.last_send = None; // advance past the pacing interval without sleeping
        g.tick(&f.module, &f.world);
        assert!(events::has_pending(), "request #{} {line}", index + 1);
        assert_eq!(simulated::sweep(false).as_deref(), Some(payload), "{line}");
        if matches!(name, "bug" | "fish") {
            // SAFETY: the grant object and its components belong to the fixture.
            let mult = unsafe { gatherer::catch::on_catch_count(grant) };
            assert_eq!(mult, if name == "bug" { 36 } else { 10 });
            let actor = g.pickups[&eid].actor;
            g.review_at(Instant::now() + g.cooldown(), |id| (id == eid).then_some(actor), |_| true);
            assert!(g.pickups[&eid].granted());
        }
    }
    assert_eq!((g.queued, events::sent_count() - before), (23, 23));
    assert_eq!(simulated::PAYLOAD_DUMPS.load(Ordering::Relaxed) - dumps, if debug { 23 } else { 0 });
    eprintln!("Debug={debug}: 23 recorded requests matched byte for byte, including bug and fish grants");
}

fn item_notifications(f: &mut SceneFixture) {
    use crate::looter::{itemlog, logfilter, notices};
    let inbox = notices::listen().unwrap();
    let items = f.mem.table(f.module.base + 32, 1298);
    // Recorded Marigold index, key and source. Quantities are synthetic.
    f.mem.record(items, 1297, 757002, "Marigold");
    f.mem.record(items, 1296, 756901, "Other");
    let grant = f.mem.block(24);
    let cfg = settings("Debug=0");
    logfilter::LIVE.publish(&cfg);
    let mut g = Gatherer::new(&cfg);
    f.target("marigold_01", 0xB0100A11, 1.0);
    let key = tables::gimmick_key(&f.module, 0).unwrap();
    let block = desert_core::gimmick::OutputBlock { offset: 0, min_at: 0, item: 757002, min: 1, max: 1 };
    assert!(gatherer::remember::remember(key, 0, &[block]));
    let notify = |f: &mut SceneFixture, index: u16, amount: i64, source: usize| {
        f.mem.put(grant + 8, index);
        f.mem.put(grant + 16, amount);
        // SAFETY: the fixture owns the grant and the synthetic item manager.
        assert_eq!(unsafe { itemlog::on_item_log(0, grant, source, 1) }, 1);
    };
    let send = |g: &mut Gatherer, f: &SceneFixture| {
        g.manual(&f.module, &f.world);
        assert!(simulated::sweep(false).is_some());
    };
    notices::enable(true);
    notify(f, 1297, 100, 0x1c); // worker sees this only after the send
    send(&mut g, f);
    notify(f, 1297, 36, 0xd); // a catch
    notify(f, 1296, 5, 0x1c); // another plant
    notify(f, 1297, -1, 0x1c);
    notify(f, 1298, 8, 0x1c); // past the last item
    notify(f, 1297, 5, 7); // ignored by the game
    inbox.drain();
    assert_eq!(events::yield_of(key), None);
    notify(f, 1297, 31, 0x1c);
    f.mem.put(grant + 16, 0i64); // callback copied the count
    inbox.drain();
    assert_eq!(events::yield_of(key), Some((757002, 31)));
    assert!(events::take_yield_dirty());
    notify(f, 1297, 55, 0x1c);
    inbox.drain();
    assert!(!events::take_yield_dirty(), "one observation per send");
    for (eid, amount, expected) in [(1, 5, 31), (2, 44, 44)] {
        f.target("marigold_01", 0xB0100A11 + eid, 1.0);
        send(&mut g, f);
        notify(f, 1297, amount, 0x1c);
        inbox.drain();
        assert_eq!(events::yield_of(key), Some((757002, expected)));
    }
    f.target("marigold_01", 0xB0100A14, 1.0);
    send(&mut g, f);
    notify(f, 1297, 60, 0x1c);
    events::cancel_pending();
    inbox.drain();
    assert_eq!(events::yield_of(key), Some((757002, 44)), "world change cancels pairing");
    notices::enable(false);
    eprintln!("Item notification source, timestamp, output key, grant quantity and yield cache passed");
}

// Freshwater Clam _03 was surveyed at 2.1 m without a prompt or loose item.
// Simulate that shape for both families of variants. Tumbleweed has no live
// capture yet. The expected payload follows the standard gather protocol.
fn foraging_pickups_without_a_prompt(f: &mut SceneFixture) {
    for name in [
        "Item_Rare_Collect_RazorClam_02",
        "Item_Rare_Collect_RazorClam_03",
        "Item_Rare_Collect_RazorClam_04",
        "gimmick_tumbleweed_0001",
        "gimmick_tumbleweed_0002",
        "gimmick_tumbleweed_0003",
    ] {
        f.target(name, 0xB0100310, 2.1);
        let mut g = Gatherer::new(&settings("GatherForaging=0\nGatherItems=1"));
        g.tick(&f.module, &f.world);
        assert!(!events::has_pending(), "{name} must respect Foraging");
        g.apply(&settings("GatherForaging=1\nGatherItems=0\nGatherFish=0"));
        g.last_send = None; // A scan with no eligible target also consumes the interval.
        g.tick(&f.module, &f.world);
        assert_eq!(simulated::sweep(false).as_deref(), Some("0E 08 FF 05 10 03 10 B0 00 00 01 FF 00"), "{name}");
    }
}

fn bag_and_ownership(f: &mut SceneFixture) {
    let mut g = Gatherer::new(&settings("GatherForaging=0"));
    f.target("marigold_01", 0xB010017A, 1.0);
    g.tick(&f.module, &f.world);
    assert!(!events::has_pending(), "foraging switched off");
    g.apply(&settings("GatherForaging=1"));
    f.mem.put(f.inventory + 0x20, 0u32);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "missing inventory");
    f.mem.put(f.inventory + 0x20, 1u32);
    for used in [146i16, 145] {
        f.mem.put(f.tab + 0x12, used);
        g.manual(&f.module, &f.world);
        assert!(!events::has_pending(), "no verified stack at {used}/145");
    }
    f.mem.put(f.tab + 0x12, 144i16);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    f.mem.put(f.tab + 0x12, 145i16);
    assert_eq!(simulated::sweep(false), None, "bag filled after selection");
    f.mem.put(f.tab + 0x12, 144i16);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    assert_eq!(simulated::sweep(false).as_deref(), Some("0E 08 FF 05 7A 01 10 B0 00 00 01 FF 00"));
    let eid = 0xB0100789;
    f.target("item_basic_onehand", eid, 2.0);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    assert_eq!(simulated::sweep(true), None);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "owned target selected again");
    assert_eq!(g.pickups[&eid].attempts(), 0);
    let old_actor = g.pickups[&eid].actor;
    let new_actor = f.target("marigold_01", eid, 1.5);
    assert_ne!(old_actor, new_actor);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending(), "a replacement actor must get its own ownership check");
    assert!(simulated::sweep(false).is_some(), "an unowned replacement is eligible");
    f.target("item_basic_onehand", eid, 1.5);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    assert_eq!(simulated::sweep(true), None);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "confirmed ownership must still block this actor");
    g.clear_world();
    g.manual(&f.module, &f.world);
    assert!(simulated::sweep(false).is_some(), "a world reset releases even an identical actor token");

    let actor = f.target("marigold_01", eid + 1, 1.0);
    let ty = safe::read_ptr(actor + 0x88).unwrap();
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    f.mem.put(actor + 0x88, 0usize);
    assert_eq!(simulated::sweep(false), None, "cannot safely ask the ownership question");
    f.mem.put(actor + 0x88, ty);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "unreadable ownership pauses this actor");
    g.review_at(Instant::now() + Duration::from_secs(31), |_| Some(actor), |_| panic!());
    g.manual(&f.module, &f.world);
    assert!(simulated::sweep(false).is_some(), "retry after the temporary refusal");
    eprintln!("Category changes, bag rechecks, ownership, reused IDs and world reset passed");
}

fn corpse_pickups(f: &mut SceneFixture) {
    use crate::looter::hunting;
    let mut g = Gatherer::new(&settings(""));
    let eid = 0xB0100511;
    let comp = f.target("carcass", eid, 1.0);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "carcasses default off");
    let enabled = "GatherCarcass=1\nGatherBodies=1\nHunting=4";
    g.apply(&settings(enabled));
    f.mem.put(f.tab + 0x12, 145i16);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "a carcass needs a free slot");
    f.mem.put(f.tab + 0x12, 144i16);
    g.tick(&f.module, &f.world);
    assert_eq!(simulated::sweep(false).as_deref(), Some("EA 07 FF 11 05 10 B0"));
    assert_eq!(simulated::skin_window(), Some((eid, false, 0x75)));

    // The game rolls both kinds of rows after receiving the request.
    f.mem.put(comp + 0x6c, 1u8);
    let item = f.mem.link(comp + 0x48, 0x18);
    f.mem.put(comp + 0x50, 1u32);
    f.mem.put(item, 1u32);
    f.mem.put(item + 0x10, 3i64);
    let set = f.mem.link(comp + 0x58, 0x40);
    f.mem.put(comp + 0x60, 1u32);
    f.mem.put(set, 1u32);
    let stack = f.mem.link(set + 0x38, 0x18);
    f.mem.put(stack + 0x10, 5i64);
    let mask = f.mem.block(4);
    hunting::set_multiplier(g.cfg.hunting);
    for (method, expected) in [(2u32, (3, 5)), (1, (12, 20)), (1, (12, 20))] {
        f.mem.put(mask, method);
        // SAFETY: the fixture owns the grant component, both row arrays,
        // stack and mask for the duration of this simulated callback.
        unsafe { hunting::on_grant(comp, mask, 0, 0) };
        assert_eq!((safe::read::<i64>(item + 0x10).unwrap(), safe::read::<i64>(stack + 0x10).unwrap()), expected);
    }
    hunting::set_multiplier(1);
    f.mem.put(comp + 0x50, 0u32);
    f.mem.put(set, 2u32); // only a different loot method remains
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending() && !g.pickups.contains_key(&eid), "empty carcass retired");

    f.target("body", eid + 1, 1.0);
    let actor = safe::read_ptr(f.slot + 8).unwrap();
    let sub = safe::read_ptr(actor + 0x68).unwrap();
    let owner = safe::read_ptr(sub + 0x118).unwrap();
    f.mem.put(owner + 0x20, 42u64);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "owned body rejected during selection");
    f.mem.put(owner + 0x20, u64::MAX);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    f.mem.put(owner + 0x20, 42u64);
    assert_eq!(simulated::sweep(false), None, "ownership changed before the sweep");
    assert_eq!(simulated::skin_window(), None, "no receipts expected after refusal");
    f.mem.put(owner + 0x20, u64::MAX);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "refusal belongs to this actor");
    f.target("body", eid + 1, 1.0);
    g.manual(&f.module, &f.world);
    assert_eq!(simulated::sweep(false).as_deref(), Some("EA 07 FF 12 05 10 B0"));
    assert_eq!(simulated::skin_window(), Some((eid + 1, true, 0x5a)));

    f.target("friendly", eid + 2, 1.0);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "friendly bodies need a separate opt-in");
    g.apply(&settings(&format!("{enabled}\nGatherFriendlyBodies=1")));
    g.manual(&f.module, &f.world);
    assert_eq!(simulated::sweep(false).as_deref(), Some("EA 07 FF 13 05 10 B0"));
    f.target("protected", eid + 3, 1.0);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "protected characters stay untouched");
    eprintln!("Carcass and body events, grant multipliers, ownership changes and protected characters passed");
}

fn hedgehog(f: &mut SceneFixture) {
    let mut g = Gatherer::new(&settings(""));
    for (eid, expected) in [(0xB0100126, "04 08 FF 26 01 10 B0 03"), (0xB0100127, "04 08 FF 27 01 10 B0 03")] {
        let grant = f.target("hedgehog", eid, 1.0);
        g.manual(&f.module, &f.world);
        assert_eq!(simulated::sweep(false).as_deref(), Some(expected));
        let client = g.pickups[&eid].actor;
        assert_ne!(client, grant);
        // SAFETY: same synthetic component chain as in captured_pickups.
        assert_eq!(unsafe { gatherer::catch::on_catch_count(grant) }, 26);
        g.review_at(Instant::now() + Duration::from_secs(9), |_| Some(client), |_| true);
        assert!(g.pickups[&eid].granted());
        g.manual(&f.module, &f.world);
        assert!(!events::has_pending(), "a lingering hedgehog was caught twice");
    }
    eprintln!("Two distinct hedgehogs at 26x, no retry while visible");
}

fn stuck_item(f: &mut SceneFixture) {
    let mut g = Gatherer::new(&settings(""));
    let eid = 0xB010040D;
    let actor = f.target("item_basic_onehand", eid, 2.0);
    let mut now = Instant::now();
    for attempt in 1..=3 {
        g.manual(&f.module, &f.world);
        assert_eq!(simulated::sweep(false).as_deref(), Some("0E 08 FF 00 0D 04 10 B0 01 01 00 FF 00"));
        now = Instant::now() + Duration::from_secs(8);
        g.review_at(now, |_| Some(actor), |_| true);
        assert_eq!(g.skip(eid), attempt == 3);
    }
    assert!(g.auto);
    // Keep both actors in the scene. The paused one must not starve the second.
    let second = 0xB010040E;
    let other = f.target("item_basic_onehand", second, 3.0);
    let actors = |id| Some(if id == eid { actor } else { other });
    g.review_at(now + Duration::from_millis(29_999), actors, |_| true);
    assert!(g.skip(eid));
    let mut scene = game::scene(&f.module, &f.world).unwrap();
    scene.entries.push((1, eid, actor));
    let nearest = |g: &Gatherer| g.nearest(&f.module, &scene).unwrap().eid;
    assert_eq!(nearest(&g), second);
    g.review_at(now + Duration::from_secs(30), actors, |_| true);
    assert_eq!(nearest(&g), eid);
    eprintln!("Three failed attempts, other loot remains eligible, retry at exactly 30 seconds");
}

fn stale_requests_and_coordinates(f: &mut SceneFixture) {
    let mut g = Gatherer::new(&settings(""));
    f.target("bug", 0xB0100990, 6.1);
    g.manual(&f.module, &f.world);
    assert!(!events::has_pending(), "outside the 6 m range");
    f.target("bug", 0xB0100990, 2.0);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    f.target("bug", 0xB0100990, 2.0); // same ID, replacement actor
    assert_eq!(simulated::sweep(false), None);
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    assert!(!g.toggle());
    assert_eq!(simulated::sweep(false), None);
    assert!(g.toggle());
    g.manual(&f.module, &f.world);
    assert!(events::has_pending());
    for x in [12.5f32, -8.25] {
        f.mem.put(f.player_tf + 0xb4, x);
        entry::publish_position(Some(&f.world));
        assert_eq!(telemetry::read(), Some(telemetry::Position { x, y: 0.0, z: 0.0 }));
    }
    f.mem.put(f.world.manager_slot, 0usize);
    entry::publish_position(Some(&f.world));
    assert!(telemetry::read().is_none());
    assert_eq!(simulated::sweep(false), None, "world unloaded");
    f.mem.put(f.world.manager_slot, f.world.manager);
    entry::publish_position(Some(&f.world));
    assert_eq!(telemetry::read().unwrap().x, -8.25);
    eprintln!("Range, replaced actor, disabled auto-loot, movement, world loss and recovery passed");
}

#[test]
#[ignore = "just replay runs the mock game API in an isolated Windows test process"]
fn gameplay() {
    crate::log::disable();
    let mut fixture = SceneFixture::new();
    captured_pickups(&mut fixture, false);
    captured_pickups(&mut fixture, true);
    item_notifications(&mut fixture);
    foraging_pickups_without_a_prompt(&mut fixture);
    bag_and_ownership(&mut fixture);
    corpse_pickups(&mut fixture);
    hedgehog(&mut fixture);
    stuck_item(&mut fixture);
    stale_requests_and_coordinates(&mut fixture);
    nearby_trust(&mut fixture);
}

/// Synthetic Trust scene, isolated with the pickup replay because both use
/// the process-wide sweep and simulated event API. The change itself is
/// supplied by the fixture, so an enqueue cannot masquerade as confirmation.
fn nearby_trust(f: &mut SceneFixture) {
    use desert_core::trust;
    use crate::looter::trust::Worker;
    let mut worker = Worker::replay();
    let player = actors::player_actor(f.world.manager).unwrap();
    let ptr = |p| safe::read_ptr(p).unwrap();
    let entries = ptr(ptr(f.module.base + 8) + 0x18);
    let entry = entries + 102 * 48;
    let key = 53214u32;
    f.mem.put(entry, key);
    let info = f.mem.link(entry + 0x20, 0x50);
    f.mem.put(info, key);
    f.mem.put(info+4, 102u32);
    f.mem.put(info+0x2f, 1u8);
    f.mem.put(f.player_tf+0xb4, 0f32);
    let mgr = f.mem.link(ptr(player+0x68)+0x140, 0x38);
    let config = f.mem.block(0x100);
    f.module.base = config - 0x7022d38;
    f.module.size = 0x7022e38;
    f.mem.put(config, -100i32);
    f.mem.put(config+0xa0, 100i32);
    let desc = config+0xc0;
    f.mem.put(desc, config);
    f.mem.put(desc+0x18, 20u16);
    f.mem.put(desc+0x1c, 1u32);
    simulated::trust_descriptor(desc);
    events::set_module(f.module.clone());
    let eid = 0xb0100385;
    let guard = f.target("guard", eid, 4.);
    let tf = ptr(ptr(guard+0x68)+0x1a0);
    let refresh = |w: &mut Worker, dry| {
        let _ = trust::view(8);
        w.replay_tick(&f.module, &f.world, dry);
        trust::view(8).unwrap()
    };
    let view = refresh(&mut worker, true);
    assert!(!view.editable);
    assert_eq!(view.rows.len(), 1);
    let row = view.rows[0];
    assert_eq!((row.name, row.distance), ("Hernandian Guard", 4.));
    let score = row.score.unwrap();
    assert!(score.new);
    assert!(!trust::apply(row.id, score, -20, 8));
    assert!(refresh(&mut worker, false).editable);
    assert!(trust::apply(row.id, score, -20, 8));
    assert!(!refresh(&mut worker, false).editable);
    f.mem.put(tf+0xb4, 9f32);
    assert_eq!(simulated::trust_sweep(), None, "walked out of range before the sweep");
    assert!(refresh(&mut worker, false).rows.is_empty());
    f.mem.put(tf+0xb4, 4f32);
    let id = refresh(&mut worker, false).rows[0].id;
    assert_ne!(id, row.id);
    assert!(!trust::apply(row.id, score, -20, 8));
    assert!(trust::apply(id, score, -20, 8));
    refresh(&mut worker, false);
    let payload = simulated::trust_sweep().unwrap();
    assert_eq!(&payload[7..11], &eid.to_le_bytes());
    assert_eq!(&payload[11..19], &(-20i64).to_le_bytes());
    assert_eq!(simulated::trust_sweep(), None);
    assert!(!refresh(&mut worker, false).editable, "waiting for actual score");
    f.mem.put(mgr+0x18, 1u32);
    f.mem.put(mgr+0x1c, 1u32);
    let bucket = f.mem.link(mgr+0x28, 256);
    f.mem.put(bucket, 1u32);
    f.mem.put(bucket+8, key);
    let slots = f.mem.link(mgr+0x30, 8);
    let slot = f.mem.link(slots, 24);
    f.mem.put(slot+4, key);
    f.mem.put(slot+16, 1u32);
    let record = f.mem.link(slot+8, 0x78);
    f.mem.put(record+0x60, eid);
    f.mem.put(record+8, -20i64);
    let confirmed = refresh(&mut worker, false);
    assert!(confirmed.editable && confirmed.message.contains("-20"));
    let current = confirmed.rows[0].score.unwrap();
    assert!(trust::apply(id, current, 30, 8));
    refresh(&mut worker, false);
    f.mem.put(record+8, -19i64);
    assert_eq!(simulated::trust_sweep(), None, "score changed before the sweep");
    let score = refresh(&mut worker, false).rows[0].score.unwrap();
    assert!(trust::apply(id, score, 30, 8));
    refresh(&mut worker, false);
    assert_eq!(&simulated::trust_sweep().unwrap()[11..19], &49i64.to_le_bytes());
    f.mem.put(record+8, 30i64);
    assert!(refresh(&mut worker, false).editable);
    let score = refresh(&mut worker, false).rows[0].score.unwrap();
    assert!(trust::apply(id, score, 60, 8));
    refresh(&mut worker, false);
    let actor = ptr(f.slot+8);
    f.mem.put(f.slot+8, guard); // A different actor with the same eid and sub-object.
    assert_eq!(simulated::trust_sweep(), None, "actor replaced before the sweep");
    f.mem.put(f.slot+8, actor);
    assert!(refresh(&mut worker, false).editable);
    f.mem.put(info+0x2f, 0u8);
    assert!(refresh(&mut worker, false).rows.is_empty());
    eprintln!("Nearby NPC Trust, dry run, range, score conflicts, signed changes and readback passed");
    animal_trust(f, &mut worker, bucket, slot);
}

/// Two dogs share a CharacterInfo key. Put them in reverse order in the
/// per-actor score array and move the selected dog during an edit.
fn animal_trust(f: &mut SceneFixture, worker: &mut crate::looter::trust::Worker, bucket: usize, slot: usize) {
    use desert_core::trust;
    let entries = f.mem.table(tables::character_slot_addr().unwrap(), 6641);
    let container = safe::read_ptr(f.world.manager + 8).unwrap();
    let values = f.mem.link(container + 0xa0, 5 * 8);
    f.mem.put(container + 0x90, 5u32);
    f.mem.put(container + 0x94, 5u32);
    f.mem.put(container + 0x98, values);
    let dog = 1000368u32;
    let first = 0xb0100401u32;
    let second = first + 1;
    let mut positions = Vec::new();
    for (i, (kind, index, key)) in [
        ("dog", 6506, dog),
        ("dog", 6506, dog),
        ("bear", 3419, 30048),
        ("goose", 6640, 30072),
        ("wild_fish", 4027, 1000389),
    ].into_iter().enumerate() {
        let entry = entries + index * 48;
        f.mem.put(entry, key);
        let info = f.mem.link(entry + 0x20, 0x50);
        f.mem.put(info, key);
        f.mem.put(info + 4, index as u32);
        f.mem.put(info + 0x2f, 1u8);
        f.slot = f.mem.link(values + i * 8, 16);
        let actor = f.target(kind, first + i as u32, 2. + i as f32);
        let sub = safe::read_ptr(actor + 0x68).unwrap();
        positions.push(safe::read_ptr(sub + 0x1a0).unwrap() + 0xb4);
    }
    f.mem.put(bucket + 8, dog);
    f.mem.put(slot + 4, dog);
    f.mem.put(slot + 16, 2u32);
    let records = f.mem.link(slot + 8, 2 * 0x78);
    f.mem.put(records + 0x60, second);
    f.mem.put(records + 8, 48i64);
    f.mem.put(records + 0x78 + 0x60, first);
    f.mem.put(records + 0x78 + 8, 25i64);
    let mut scan = || {
        let _ = trust::view(8);
        worker.replay_tick(&f.module, &f.world, false);
        trust::view(8).unwrap()
    };
    let before = scan();
    let names: Vec<_> = before.rows.iter().map(|r| r.name).collect();
    assert_eq!(names, ["Brown Dog", "Brown Dog", "Bear", "Goose"]);
    let selected = before.rows[1];
    assert_eq!(selected.score.unwrap().value, 48);
    assert!(trust::apply(selected.id, selected.score.unwrap(), 100, 8));
    f.mem.put(positions[1], 1f32);
    assert_eq!(scan().rows[0].id, selected.id);
    let payload = simulated::trust_sweep().unwrap();
    assert_eq!(&payload[7..11], &second.to_le_bytes());
    assert_eq!(&payload[11..19], &52i64.to_le_bytes());
    assert!(!scan().editable);
    f.mem.put(records + 8, 100i64);
    let after = scan();
    assert!(after.editable && after.message.contains("100 Trust"));
    assert_eq!(after.rows[1].eid, first);
    assert_eq!(after.rows[1].score.unwrap().value, 25);
    assert_eq!(simulated::trust_sweep(), None);
    eprintln!("Nearby Trust includes pets and mounts, excludes fish and follows each dog's own entity ID");
}
