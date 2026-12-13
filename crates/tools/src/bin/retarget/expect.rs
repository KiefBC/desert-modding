//! What the census and triage measured on the calibrated build, pinned.
//!
//! These are the numbers the plan's table was written from, re-measured by
//! the tool itself, and the `#[ignore]`d tests below assert them against the
//! installed exe (`just tools-check-game`). A game update fails every one of
//! them, which is the point: the failure output IS the new row of the table,
//! and the fix is to re-pin here and in `crates/desert-core/tests/gimmick_real.rs`,
//! which asserts the same figures from the plugin's side. The two must agree.

/// The build the exe-side figures below were measured on. This is the code
/// side of the pin; `paths::CALIBRATED_BUILD` is the table side (the walk
/// calibrations re-pinned from the extracted archive tables) and lags it
/// until those have been re-derived.
pub const BUILD: &str = "27311695";

/// Getters: the getter prologue and bounds check whose call reaches a lazy
/// accessor, one per accessor. On 26636972 the getter loaded the slot itself
/// (`mov rcx,[rip+slot]; cmp r8d,[rcx+0x28]`, 159 getters, up to four per
/// accessor, slot load to call `0x26..0x37`); through 26480954 the slot load
/// (`mov rbx,[rip+slot]; cmp edx,[rbx+8]`) sat in the accessor's own function.
pub const GETTERS: usize = 141;
pub const GETTER_REGS: &str = "mov ebp,edx; mov rsi,rcx";
/// Getter start to the accessor call, as `(distance, getters)`.
pub const GETTER_CALL_DISTS: &[(u32, usize)] = &[(0xC0, 1), (0xCA, 23), (0xCB, 117)];
/// `mov rcx,[rip+slot]; call` pairs exe-wide (the vote's cost), and votes
/// per getter by bucket (`census::Census::vote_buckets`).
pub const CALLERS: usize = 25_507;
pub const VOTE_BUCKETS: &[(usize, usize)] = &[(0, 2), (1, 4), (2, 32), (10, 57), (100, 41), (1000, 5)];
/// Accessors without a settled slot, by name.
pub const NO_SLOT: &[&str] = &["DyeingColorPalleteInfo", "GameBalanceGroup", "KeyMap", "ValidScheduleAction", "materialrelationinfo", "sheetmusicinfo"];
/// The manager layout the getter bodies use, as
/// `(count, entries, stride, object, getters)`: record count at +0x20, the
/// entries at +0x18, 48-byte entries with the parsed object at +0x20;
/// `AIEventTableInfo` has 56-byte entries with the object at +0x28. On
/// 26636972: count +0x28, entries +0x20, 24 bytes with the object at +8 (155)
/// and 32 with it at +0x10 (4). Through 26480954: count +0x08, an offsets
/// table at +0x28 (8-byte entries, file offset at +4) and an object-pointer
/// array at +0x58.
pub const MANAGER_LAYOUTS: &[(u8, u8, u32, u8, usize)] = &[(0x20, 0x18, 48, 0x20, 140), (0x20, 0x18, 56, 0x28, 1)];

/// Accessor sites per head encoding (`census::HEADS` order), and their sum.
/// One per lazily loaded table; 151 on 26636972 (`131 + 20`), 149 through
/// 25477059, 154 on 26345091..26480954.
pub const HEAD_COUNTS: [usize; 2] = [123, 18];
pub const SITES: usize = 141;
/// Head offset into the accessor function, as `(offset, accessors)`.
pub const HEAD_OFFSETS: &[(u32, usize)] = &[(0x68, 5), (0x69, 3), (0x9B, 1), (0x9D, 17), (0x9E, 66), (0x9F, 46), (0xA4, 2), (0xA6, 1)];
/// Getters per accessor, as `(getters, accessors)`.
pub const GETTERS_PER_SITE: &[(usize, usize)] = &[(1, 141)];

/// Every tail is `lea rcx,[rbp+0x50]` on this build (`+0x40` on 26636972);
/// none rejected. It was `lea rcx,[rsp+d8]` through 25477059 and `lea
/// rcx,[r11+0x10]` on 26345091..26480954.
pub const TAIL_CLASS: &str = "lea rcx,[rbp+d8]";

/// Sites with a loader call, how many of those targets open with the 5-byte
/// `LOADER_PREFIX` and with the 12-byte `LOADER_PROLOGUE`, the distinct
/// target prologues (12 bytes), and the grammar start's distance from the
/// head and from the accessor's call. Every site has one. On 26636972: 151,
/// 6 with the 15-byte prologue, at 0x7A..0x7B; earlier: 153/151 on
/// 26345091, 152/150 on 26356046, 154/152 on 26361232..26480954 at 0x74..0x7E.
pub const LOADER_CALLS: usize = 141;
pub const LOADER_CALLS_WITH_PREFIX: usize = 139;
pub const LOADER_CALLS_WITH_PROLOGUE: usize = 4;
pub const LOADER_PROLOGUES: &[(&str, usize)] = &[
    ("E9 jmp", 2),
    ("48 89 5C 24 10 44 89 44 24 18 55 56", 1),
    ("48 89 5C 24 10 48 89 6C 24 18 48 89", 3),
    ("48 89 5C 24 10 48 89 6C 24 18 56 57", 4),
    ("48 89 5C 24 10 4C 89 4C 24 20 44 88", 1),
    ("48 89 5C 24 10 4C 89 4C 24 20 44 89", 21),
    ("48 89 5C 24 10 4C 89 4C 24 20 55 56", 1),
    ("48 89 5C 24 10 4C 89 4C 24 20 66 44", 108),
];
pub const LOADER_HEAD_DISTS: &[(u32, usize)] = &[(0x9A, 140), (0xA7, 1)];
pub const LOADER_DIST: (u32, u32) = (0x88, 0x95);

/// The `gimmickinfo` chain on 27311695. On 26636972 the getter was
/// `+0x3dac70` with its slot load at `+0x3dac78` (slot `+0x7246398`), the
/// accessor `+0x3e0cc0` with its head at `+0x3e0cf1`, loader call `+0x3e0d8c`
/// and loader `+0x3dc7f0`; on 26480954 the accessor head was `+0x3de288`
/// with its slot load at `+0x3de255` (slot `+0x71c10a8`), loader call
/// `+0x3de324` and loader `+0x3d9280`.
pub const GIMMICK_GETTER: u32 = 0x3f1730;
pub const GIMMICK_GETTER_CALL: u32 = 0x3f17fb;
pub const GIMMICK_SLOT: u32 = 0x70a70d8;
pub const GIMMICK_VOTES: usize = 1278;
pub const GIMMICK_ACCESSOR_FN: u32 = 0x3f3b00;
pub const GIMMICK_ACCESSOR: u32 = 0x3f3b9e;
pub const GIMMICK_LOADER_CALL: u32 = 0x3f3c46;
pub const GIMMICK_LOADER: u32 = 0x3ee190;

/// The stream layout the `gimmickinfo` accessor fills in before its loader
/// call (`gimmick::StreamLayout::NEW`): buffer, size, cursor, rbp-relative,
/// and since 26949954 a one-record stream whose cursor is a zeroed register.
/// Every site fills it the same way on this build. Through 26636972 the
/// cursor was loaded from the entry's file offset; through 25477059 the
/// offsets were `(0x10, 0x18, 0x1c)`.
pub const STREAM_LAYOUT: (u32, u32, u32) = (0x20, 0x28, 0x2c);
/// Sites whose stream fill parses, to [`STREAM_LAYOUT`] with a register cursor.
pub const STREAM_SITES: usize = 141;

/// Every signature in `reference-signatures.txt`, by its `# name - ...`
/// comment, and the RVA it hits on this build. `sigscan` prints FILE offsets;
/// `retarget triage` prints both. On 26361232 every one was exactly 0x50
/// lower than on 26356046; on 26423880 they moved up by amounts from +0x1250
/// (`item_log`) to +0x5a60 (`area_sweep`), not one shift. On 26480954 they
/// were, in this order, 0x161ccb0, 0x29ace30, 0x3b5a4af, 0x2d3bd15,
/// 0x19399b0, 0x29ae283, 0x22da260, 0x22da580, 0x2ddcbd8, 0x2e25810,
/// 0x116bfb0, 0x2a90efc and 0x2a90da6; on 26636972 0x165d9c0, 0x2a0f460,
/// 0x3bd3faf, 0x2da26da, 0x199f370, 0x2a108b3, 0x234aba0, 0x234aec0,
/// 0x2e43af8, 0x2e8cfc0, 0x11a43c0, 0x2af501a and 0x2af4ec5; on 26949954
/// 0x16e81b0, 0x2b38b00, 0x3d385df, 0x2ee4d39, 0x1a36070, 0x2b39f53,
/// 0x241f550, 0x241f870, 0x2f8af58, 0x2fd5670, 0x121e290, 0x2c2350c and
/// 0x2c233b6 (27311695 moved all but `item_log` down by 0xF0..0x110).
pub const SIGNATURES: &[(&str, u32)] = &[
    ("alloc_event", 0x17137b0),
    ("enqueue", 0x2b53a70),
    ("area_sweep", 0x3d6362f),
    ("own_check_site", 0x2f03b16),
    ("get_pos", 0x1a62b40),
    ("desc_mask+queue", 0x2b54ec3),
    ("interaction fn", 0x243ba10),
    ("category fn", 0x243bd30),
    ("catch_count", 0x2fa7bd8),
    ("loot_grant", 0x2ff1ff0),
    ("item_log", 0x123e340),
    ("banking_deferred_gate", 0x2c4104e),
    ("banking_surplus_gate", 0x2c40f64),
];

/// `static-info-names.txt` on this build: 217 on 26636972 (221 on
/// 26345091..26480954, less the eight names of the five types 26636972
/// removed, plus the four of the two it added), less the five names that
/// occur nowhere in the 26949954 exe.
pub const NAMES: usize = 213;
/// Names that left the exe and must stay out of the list.
pub const NAMES_GONE: &[&str] = &[
    "reviepointinfo",
    "DetectDetailInfo",
    "GameConditionInfo",
    "ItemMeshGroupInfo",
    "LightDataInfo",
    "TextGuideInfo",
    "detectdetailinfo",
    "itemmeshgroupinfo",
    "textguideInfo",
    "DialogSetInfo",
    "FactionEventProcessInfo",
    "FrameEventAttrGroupInfo",
    "RecoverableLostItemInfo",
    "dialogsetinfo",
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::OnceLock;

    use super::*;
    use crate::census;
    use crate::{tools_dir, Exe};
    use desert_tools::paths;

    /// One exe and one census for every test: each load maps the whole
    /// image, and nine of them at once in parallel test threads ran WSL out
    /// of memory (`Cannot allocate memory`).
    fn exe() -> &'static Exe {
        static EXE: OnceLock<Exe> = OnceLock::new();
        EXE.get_or_init(|| Exe::load(paths::game_exe(), false).expect("the game exe is installed"))
    }

    fn census() -> &'static census::Census {
        static CENSUS: OnceLock<census::Census> = OnceLock::new();
        CENSUS.get_or_init(|| census::measure(exe(), 0x400, &tools_dir().join("static-info-names.txt")).unwrap())
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn the_build_is_the_calibrated_one() {
        assert_eq!(paths::build_id().as_deref(), Some(BUILD), "appmanifest build id");
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn the_accessor_census_matches() {
        let c = census();
        assert_eq!(c.head_counts(), HEAD_COUNTS);
        assert_eq!(c.sites.len(), SITES);
        assert_eq!(c.tails(), BTreeMap::from([(TAIL_CLASS, SITES)]));
        assert!(c.rejected_tails().is_empty());
        assert_eq!(c.fns_from_getters(), SITES, "every accessor's function start comes from a getter's call");
        assert_eq!(c.head_offsets(), HEAD_OFFSETS.iter().copied().collect::<BTreeMap<_, _>>());
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn every_accessor_has_getters_agreeing_on_one_slot() {
        let c = census();
        assert_eq!(c.getters.len(), GETTERS);
        assert_eq!(c.lookalikes, 0);
        assert_eq!(c.getter_regs(), BTreeMap::from([(GETTER_REGS.to_string(), GETTERS)]));
        assert_eq!(c.getter_call_dists(), GETTER_CALL_DISTS.iter().copied().collect::<BTreeMap<_, _>>());
        assert_eq!(c.calls, CALLERS);
        assert_eq!(c.vote_buckets(), VOTE_BUCKETS.iter().copied().collect::<BTreeMap<_, _>>());
        assert!(c.split_votes().is_empty(), "every vote cast is unanimous");
        assert!(c.sites_without_getter().is_empty());
        let mut no_slot: Vec<&str> = c.sites_without_slot().iter().filter_map(|s| s.name.as_deref()).collect();
        no_slot.sort_unstable();
        assert_eq!(no_slot, NO_SLOT);
        assert!(c.slot_disagreements().is_empty());
        assert!(c.names_without_one_slot().is_empty(), "{:?}", c.names_without_one_slot());
        assert_eq!(c.distinct_slots(), SITES - NO_SLOT.len());
        assert_eq!(c.getters_per_site(), GETTERS_PER_SITE.iter().copied().collect::<BTreeMap<_, _>>());
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn the_getters_read_the_pinned_manager_layout() {
        let c = census();
        let want: BTreeMap<census::ManagerLayout, usize> = MANAGER_LAYOUTS
            .iter()
            .map(|&(count, entries, stride, object, n)| {
                (census::ManagerLayout { count, entries: Some(entries), stride: Some(stride), object: Some(object) }, n)
            })
            .collect();
        assert_eq!(c.manager_layouts(), want);
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn the_loader_calls_are_where_the_plugin_looks() {
        let c = census();
        assert_eq!(c.loaders_found(), LOADER_CALLS);
        assert_eq!(c.loaders_with_prefix(), LOADER_CALLS_WITH_PREFIX);
        assert_eq!(c.loaders_with_prologue(), LOADER_CALLS_WITH_PROLOGUE);
        let prologues: BTreeMap<String, usize> = c.loader_prologues().into_iter().map(|(p, n)| (p.label(), n)).collect();
        assert_eq!(prologues, LOADER_PROLOGUES.iter().map(|&(p, n)| (p.to_string(), n)).collect::<BTreeMap<_, _>>());
        assert_eq!(c.loader_head_dist_hist(), LOADER_HEAD_DISTS.iter().copied().collect::<BTreeMap<_, _>>());
        assert_eq!(c.loader_dist_range(), Some(LOADER_DIST));
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn the_gimmickinfo_site_is_pinned() {
        let c = census();
        let g = c.site_named("gimmickinfo").expect("an accessor passes gimmickinfo");
        assert_eq!((g.fn_start, g.at), (Some(GIMMICK_ACCESSOR_FN), GIMMICK_ACCESSOR));
        assert_eq!(g.slot(), Some(GIMMICK_SLOT));
        let getters: Vec<(u32, u32, Option<u32>, usize)> =
            c.getters_of("gimmickinfo").iter().map(|x| (x.at, x.call_at, x.slot(), x.vote_count())).collect();
        assert_eq!(getters, vec![(GIMMICK_GETTER, GIMMICK_GETTER_CALL, Some(GIMMICK_SLOT), GIMMICK_VOTES)]);
        let l = g.loader.as_ref().expect("the gimmickinfo loader call");
        assert_eq!((l.call_at, l.target, l.prologue_ok), (GIMMICK_LOADER_CALL, GIMMICK_LOADER, true));
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn the_stream_fill_is_pinned() {
        let c = census();
        let (buf, size, cursor) = STREAM_LAYOUT;
        let want = census::StreamFill {
            layout: census::StreamLayout { buf, size, cursor },
            cursor: census::CursorFill::Register,
        };
        let g = c.site_named("gimmickinfo").expect("an accessor passes gimmickinfo");
        assert_eq!(g.stream, Some(want), "the gimmickinfo stream fill");
        assert_eq!(c.stream_hist(), BTreeMap::from([(want, STREAM_SITES)]), "{}", c.stream_summary());
        assert!(c.streams_unparsed().is_empty(), "{}", c.stream_summary());
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn every_passed_name_is_in_the_list_and_the_list_is_current() {
        let c = census();
        assert!(c.unknown_names().is_empty(), "sites passing a name not in the list: {:?}", c.unknown_names().iter().map(|s| &s.name).collect::<Vec<_>>());
        assert_eq!(c.names_total, NAMES);
        let names = census::read_names(&tools_dir().join("static-info-names.txt")).unwrap();
        for gone in NAMES_GONE {
            assert!(!names.iter().any(|n| n == gone), "{gone} left the exe; it is back in the list");
        }
    }

    #[test]
    #[ignore = "needs the game exe"]
    fn every_signature_hits_once_where_it_is_pinned() {
        let exe = exe();
        let rows = crate::triage::run(exe, &tools_dir().join("reference-signatures.txt")).unwrap();
        assert_eq!(rows.len(), SIGNATURES.len(), "the signature list and this pin table differ in length");
        for (name, rva) in SIGNATURES {
            let row = rows.iter().find(|r| r.sig.name == *name).unwrap_or_else(|| panic!("{name} is not in the signature list"));
            assert_eq!(row.hits.len(), 1, "{name} hits {}", row.hits.len());
            assert_eq!(row.hits[0] as u32, *rva, "{name} moved to +{:#x}", row.hits[0]);
        }
    }
}
