//! Build 27311695. Reconstruct each logged target in owned memory and drive
//! the real worker and sweep. The game calls end at events::simulated.

use super::*;
use crate::looter::{entry, events::simulated, ground, item_limits, tables};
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
        mem.record(species, 3891, 1000856, "Animal_Insect_Camel_Cricket");
        mem.record(species, 4031, 2, "Animal_Small_Beyaz_Fish_Wild_1");
        let items = mem.table(base + 32, 1299);
        mem.record(items, 1298, 757006, "Peony");
        mem.record(items, 1297, 757002, "Marigold");
        mem.record(items, 1296, 756901, "Other");
        mem.record(items, 1295, 1001198, "Camel Cricket");
        mem.record(items, 1294, 1000689, "Stone");
        mem.record(items, 1293, 1000555, "Fine Stone");
        mem.record(items, 1292, 1000610, "Flawless Stone");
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
                    "item_basic_onehand_quickpickup" => 1001755,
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

    /// A single rolled gather output, just before it enters the bag. Supply
    /// the game's result independently of the transmitted pickup request.
    fn gather_grant(&mut self, actor: usize, index: u16, rolled: i64) -> i64 {
        self.gather_rows(actor, &[(index, rolled)])[0]
    }

    fn gather_rows(&mut self, actor: usize, rows: &[(u16, i64)]) -> Vec<i64> {
        let sub = safe::read_ptr(actor + 0x68).unwrap();
        let component = safe::read_ptr(sub + 0x30).unwrap();
        self.mem.put(component + 8, actor);
        self.mem.put(component + 0x48, 0u16);
        let frame = self.mem.block(0x400);
        self.mem.put(frame + 0x28, actor);
        self.mem.put(frame + 0x3b0, component);
        let data = if rows.len() == 1 { frame + 0xf0 } else { self.mem.block(0x38 * rows.len()) };
        self.mem.put(frame + 0xe0, data);
        self.mem.put(frame + 0xe8, rows.len() as u32);
        self.mem.put(frame + 0xec, rows.len() as u32);
        let mut items = vec![];
        for (i, &(index, rolled)) in rows.iter().enumerate() {
            let row = data + 0x38 * i;
            self.mem.put(row, 0u8);
            let item = self.mem.link(row + 0x30, 200);
            self.mem.put(item, u64::MAX);
            self.mem.put(item + 8, index);
            self.mem.put(item + 0x10, rolled);
            items.push(item);
        }
        // SAFETY: the fixture owns the frame, rolled items, actor and component.
        unsafe { item_limits::on_gather(frame) };
        items.iter().map(|item| safe::read(item + 0x10).unwrap()).collect()
    }

    fn loose(&mut self, eid: u32, metres: f32, index: u16, uid: u64, count: i64) -> (usize, usize) {
        let actor = self.target("item_basic_onehand_quickpickup", eid, metres);
        let sub = safe::read_ptr(actor + 0x68).unwrap();
        let component = safe::read_ptr(sub + 0x30).unwrap();
        self.mem.put(component + 8, actor);
        let item = self.mem.link(component + 0xc0, 200);
        self.mem.put(item, uid);
        self.mem.put(item + 8, index);
        self.mem.put(item + 0x10, count);
        (actor, item)
    }

    fn loose_grant(&mut self, actor: usize) -> i64 {
        let sub = safe::read_ptr(actor + 0x68).unwrap();
        let component = safe::read_ptr(sub + 0x30).unwrap();
        let original = safe::read_ptr(component + 0xc0).unwrap();
        let count = safe::read::<i64>(original + 0x10).unwrap();
        // The caller has already moved the object to the local owner.
        self.mem.put(component + 0xc0, 0usize);
        let frame = self.mem.block(0x400);
        self.mem.put(frame + 0x28, actor);
        self.mem.put(frame + 0x40, 1u8);
        self.mem.put(frame + 0x130, frame + 0x140);
        self.mem.put(frame + 0x138, 1u32);
        self.mem.put(frame + 0x13c, 2u32);
        let owner = self.mem.link(frame + 0x3c8, 8);
        self.mem.put(owner, original);
        let copy = self.mem.link(frame + 0x170, 200);
        self.mem.put(copy, u64::MAX);
        self.mem.put(copy + 8, safe::read::<u16>(original + 8).unwrap());
        self.mem.put(copy + 0x10, count);
        // SAFETY: the frame, owner, actor, item and copy are fixture-owned.
        unsafe { ground::on_pickup(frame) };
        assert_eq!(safe::read::<i64>(original + 0x10), Some(count));
        safe::read(copy + 0x10).unwrap()
    }
}

fn settings(extra: &str) -> Config {
    let ini = format!("[Harvest]\nEnabled=1\nAutoGather=1\nGatherGear=1\nBugs=36\nFish=10\nCritters=26\n{extra}");
    let (cfg, warnings) = crate::config::parse(&ini);
    assert!(warnings.is_empty(), "{warnings:?}");
    gatherer::config::LIVE.publish(&cfg.gatherer);
    ground::publish(&cfg);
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
    // Recorded Marigold index, key and source. Quantities are synthetic.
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

fn automatic_limits(f: &mut SceneFixture) {
    use desert_core::limits;
    let dir = std::env::temp_dir().join(format!("desert-replay-limits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    limits::init(&dir);
    limits::set_limit(757002, Some(100)).unwrap();
    limits::set_limit(1001198, Some(50)).unwrap();
    item_limits::enable_for_replay();
    let mut g = Gatherer::new(&settings("Foraging=61"));
    let tick = |g: &mut Gatherer, f: &SceneFixture| {
        g.last_send = None; // advance the pacing interval without sleeping
        g.tick(&f.module, &f.world);
    };

    // Two flower stacks, a cricket stack and a free slot. Only the
    // synthetic game below changes slots, never the grant hook itself.
    let bag = f.mem.link(f.tab, 4 * 200);
    f.mem.put(f.tab + 8, 4i16);
    f.mem.put(f.tab + 0x12, 3i16);
    f.mem.put(f.tab + 0x14, 4i16);
    for (slot, idx, count) in [(0, 1297u16, 64i64), (1, 1297, 35), (2, 1295, 49), (3, u16::MAX, 0)] {
        f.mem.put(bag + slot * 200 + 8, idx);
        f.mem.put(bag + slot * 200 + 0x10, count);
    }
    let flowers = bag + 200 + 0x10;
    let crickets = bag + 400 + 0x10;
    let mut menu = item_limits::MenuBag::default();
    assert!(limits::counts().is_none());
    menu.tick(Some(&f.world), g.cfg.bag_tab);
    let display = limits::counts().unwrap();
    assert_eq!(display.get(&757002), Some(&99));
    assert_eq!(display.get(&1001198), Some(&49));
    menu.tick(None, g.cfg.bag_tab);
    assert!(limits::counts().is_none(), "a lost world clears the display immediately");

    let eid = 0xb0100760;
    let flower = f.target("marigold_01", eid, 1.);
    limits::set_limit(757002, None).unwrap();
    tick(&mut g, f);
    assert!(events::has_pending());
    limits::set_limit(757002, Some(100)).unwrap();
    assert_eq!(simulated::sweep(false), None, "an unrestricted request gained a limit");
    limits::publish_counts(Some(Default::default())); // stale display, the actual bag wins
    tick(&mut g, f);
    assert!(events::has_pending());
    limits::set_limit(757002, Some(99)).unwrap();
    assert_eq!(simulated::sweep(false), None, "limit tightened after selection");
    limits::set_limit(757002, Some(100)).unwrap();
    tick(&mut g, f);
    assert!(events::has_pending());
    f.mem.put(flowers, 36i64);
    assert_eq!(simulated::sweep(false), None, "recheck both stacks before enqueue even with a free slot");
    tick(&mut g, f);
    assert!(!events::has_pending(), "64 + 36 marigolds already in the bag");

    // A capped plant cannot starve a more distant bug. Like a real catch,
    // the grant goes to a separate object with the same entity ID.
    let container = safe::read_ptr(f.world.manager + 8).unwrap();
    let values = f.mem.link(container + 0xa0, 16);
    f.mem.put(container + 0x90, 2u32);
    f.mem.put(container + 0x94, 2u32);
    f.mem.put(container + 0x98, values);
    f.mem.put(values, f.slot);
    let first = f.slot;
    f.slot = f.mem.link(values + 8, 16);
    let bug = f.target("bug", eid + 1, 2.);
    tick(&mut g, f);
    assert_eq!(simulated::sweep(false).as_deref(), Some("04 08 FF 61 07 10 B0 03"));
    f.target("bug", eid + 2, 2.);
    tick(&mut g, f);
    assert!(!events::has_pending(), "no second limited catch while the first grant is pending");
    // SAFETY: both grant and client actors belong to the scene fixture.
    assert_eq!(unsafe { gatherer::catch::on_catch_count(bug) }, 1, "49 + 1 despite Bugs=36");
    tick(&mut g, f);
    assert!(!events::has_pending(), "the client still shows 49 while waiting for the grant");
    f.mem.put(crickets, 50i64);
    tick(&mut g, f);
    assert!(!events::has_pending(), "both items at their limits");
    g.manual(&f.module, &f.world);
    assert_eq!(simulated::sweep(false).as_deref(), Some("0E 08 FF 05 60 07 10 B0 00 00 01 FF 00"));
    assert_eq!(f.gather_grant(flower, 1297, 61), 61, "F9 keeps the full rolled yield");
    f.slot = first;
    f.mem.put(container + 0x90, 1u32);

    // Spend one flower, then fill the free slot with unrelated loot. The
    // fallback parsed layout declares a 61..427 roll. Only one needs to fit.
    f.mem.put(flowers, 35i64);
    f.mem.put(bag + 600 + 8, 1296u16);
    f.mem.put(bag + 600 + 0x10, 5i64);
    f.mem.put(f.tab + 0x12, 4i16);
    let actor = f.target("marigold_01", eid + 3, 1.);
    let node = f.mem.link(f.nodes + 0x20, 0x300);
    f.mem.put(node + 8, 17020003u32);
    let outputs = f.mem.link(node + 0x278, 16);
    f.mem.put(node + 0x280, 1u32);
    let block = f.mem.link(outputs, 0x70);
    f.mem.put(block + 0x20, 61u64);
    f.mem.put(block + 0x28, 427u64);
    f.mem.put(block + 0x68, 757002u32);
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some(), "resume below the limit and fit the clipped grant");
    assert_eq!(f.gather_grant(flower, 1297, 61), 61, "unrelated actor keeps its roll");
    assert_eq!(f.gather_grant(actor, 1297, 427), 1, "64 + 35 leaves room for one");
    assert_eq!(safe::read::<i64>(flowers), Some(35), "never write directly to the bag");
    assert_eq!(safe::read::<u64>(block + 0x28), Some(427), "never change shared yield records");
    f.mem.put(flowers, 36i64);
    f.mem.put(f.nodes + 0x20, 0usize);
    f.mem.put(f.tab + 0x12, 3i16);
    f.mem.put(bag + 600 + 8, u16::MAX);
    let bug = f.target("bug", eid + 4, 1.);
    g.manual(&f.module, &f.world);
    assert!(simulated::sweep(false).is_some());
    // SAFETY: this catch is also supplied by the fixture.
    assert_eq!(unsafe { gatherer::catch::on_catch_count(bug) }, 36, "F9 can exceed the cap");

    f.mem.put(bag + 400 + 8, u16::MAX);
    f.mem.put(f.tab + 0x12, 2i16);
    let bug = f.target("bug", eid + 5, 1.);
    limits::set_limit(1001198, Some(0)).unwrap();
    tick(&mut g, f);
    assert!(!events::has_pending(), "zero excludes even an item absent from the bag");
    limits::set_limit(1001198, None).unwrap();
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some());
    // SAFETY: another fixture-owned instance of the same creature.
    assert_eq!(unsafe { gatherer::catch::on_catch_count(bug) }, 36, "removing a rule restores normal loot");
    f.loose(eid + 6, 1., 1296, u64::MAX, 1);
    tick(&mut g, f);
    assert_eq!(simulated::sweep(false).as_deref(), Some("0E 08 FF 00 66 07 10 B0 01 01 00 FF 00"));
    // A stone node can pay different grades. Never consume it if any
    // possible grade is excluded. Otherwise clip only matching output rows.
    f.mem.put(flowers, 36i64); // reflect the last flower grant
    limits::set_limit(1000689, Some(15)).unwrap();
    limits::set_limit(1000555, Some(0)).unwrap();
    let rock = f.target("mine_stone_01", eid + 7, 1.);
    tick(&mut g, f);
    assert!(!events::has_pending());
    limits::set_limit(1000555, Some(2)).unwrap();
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some());
    assert_eq!(f.gather_rows(rock, &[(1292, 10), (1294, 7), (1293, 12)]), [10, 7, 2]);
    limits::set_limit(1000689, None).unwrap();
    limits::set_limit(1000555, None).unwrap();
    g.clear_world();
    limits::set_limit(757002, None).unwrap();
    loose_limits(f);
    std::fs::remove_dir_all(dir).unwrap();
    f.mem.put(f.tab, 0usize);
    f.mem.put(f.tab + 8, 0i16);
    f.mem.put(f.tab + 0x12, 144i16);
    f.mem.put(f.tab + 0x14, 145i16);
    eprintln!("Item limits, bag rechecks, split stacks, reduced grants, next target and F9 passed");
}

fn loose_limits(f: &mut SceneFixture) {
    use desert_core::limits;
    let mut g = Gatherer::new(&settings("Foraging=61\nGroundItems=10"));
    let tick = |g: &mut Gatherer, f: &SceneFixture| {
        g.last_send = None;
        g.tick(&f.module, &f.world);
    };
    let bag = f.mem.link(f.tab, 3 * 200);
    f.mem.put(f.tab + 8, 3i16);
    f.mem.put(f.tab + 0x14, 3i16);
    f.mem.put(f.tab + 0x12, 0i16);
    for slot in 0..3 { f.mem.put(bag + slot * 200 + 8, u16::MAX); }
    limits::set_limit(757006, Some(25)).unwrap();

    // 2026-12-29: the Peony plant paid 25, then a discarded stack of 358
    // was picked up automatically half a second later on the old build.
    let plant = f.target("peony_01", 0xb0100e19, 0.6);
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some());
    assert_eq!(f.gather_grant(plant, 1298, 175), 25);
    f.mem.put(bag + 8, 1298u16);
    f.mem.put(bag + 0x10, 25i64);
    f.mem.put(f.tab + 0x12, 1i16);
    let (_, discard) = f.loose(0xb0100e4a, 1.4, 1298, 42, 358);
    tick(&mut g, f);
    assert!(!events::has_pending(), "the dropped Peonies stay put at 25/25");
    assert_eq!(safe::read::<i64>(discard + 0x10), Some(358));

    // A farther loose drop uses exactly the same carrier, but a different
    // item. Capping the nearer one must not starve the next pickup.
    let container = safe::read_ptr(f.world.manager + 8).unwrap();
    let values = f.mem.link(container + 0xa0, 16);
    f.mem.put(container + 0x90, 2u32);
    f.mem.put(container + 0x94, 2u32);
    f.mem.put(container + 0x98, values);
    f.mem.put(values, f.slot);
    let first = f.slot;
    f.slot = f.mem.link(values + 8, 16);
    let (_, other) = f.loose(0xb0100e51, 2., 1296, u64::MAX, 1);
    tick(&mut g, f);
    assert!(events::has_pending());
    f.mem.put(other + 8, 1298u16);
    assert_eq!(simulated::sweep(false), None, "uncapped carrier became a capped item");
    f.mem.put(other + 8, 1296u16);
    tick(&mut g, f);
    assert_eq!(simulated::sweep(false).as_deref(), Some("0E 08 FF 00 51 0E 10 B0 01 01 00 FF 00"));
    f.slot = first;
    f.mem.put(container + 0x90, 1u32);

    g.clear_world();
    f.mem.put(bag + 8, u16::MAX);
    f.mem.put(f.tab + 0x12, 0i16);
    let (dropped, original) = f.loose(0xb0100e4b, 1.1, 1298, 43, 383);
    tick(&mut g, f);
    assert!(!events::has_pending(), "a 383-stack cannot be split into 25 and 358");
    assert_eq!(safe::read::<i64>(original + 0x10), Some(383));
    g.manual(&f.module, &f.world);
    assert!(simulated::sweep(false).is_some(), "F9 recovers the whole stack");
    assert_eq!(f.loose_grant(dropped), 383);

    let (fresh, item) = f.loose(0xb0100e52, 1., 1298, u64::MAX, 3);
    tick(&mut g, f);
    assert!(events::has_pending());
    f.mem.put(item + 0x10, 26i64);
    assert_eq!(simulated::sweep(false), None, "stack grew between selection and send");
    f.mem.put(item + 0x10, 3i64);
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some());
    assert_eq!(f.loose_grant(fresh), 25, "clip the 10x bonus");
    let (small, _) = f.loose(0xb0100e53, 1., 1298, 44, 2);
    tick(&mut g, f);
    assert!(!events::has_pending(), "wait for the bag after a loose grant");
    f.mem.put(bag + 8, 1298u16);
    f.mem.put(bag + 0x10, 25i64);
    f.mem.put(f.tab + 0x12, 1i16);
    tick(&mut g, f);
    assert!(!events::has_pending());
    f.mem.put(bag + 0x10, 23i64);
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some());
    assert_eq!(f.loose_grant(small), 2, "a fitting discard never gets the bonus");
    f.mem.put(bag + 0x10, 25i64);

    let (manual, _) = f.loose(0xb0100e54, 1., 1298, u64::MAX, 1);
    tick(&mut g, f);
    assert!(!events::has_pending());
    g.manual(&f.module, &f.world);
    assert!(simulated::sweep(false).is_some());
    assert_eq!(f.loose_grant(manual), 10, "manual pickup still gets the full multiplier");
    f.target("item_basic_onehand", 0xb0100e55, 1.);
    tick(&mut g, f);
    assert!(!events::has_pending(), "an unreadable stack is not a guessed pickup");
    limits::set_limit(757006, None).unwrap();
    tick(&mut g, f);
    assert!(simulated::sweep(false).is_some(), "no rules restores ordinary targeting");
    g.clear_world();
    eprintln!("Peony discards, mixed loose targets, ground grant limits and manual pickup passed");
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
    let nearest = |g: &Gatherer| g.nearest(&f.module, &scene, &mut item_limits::Filter::manual()).unwrap().eid;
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
    automatic_limits(&mut fixture);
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
