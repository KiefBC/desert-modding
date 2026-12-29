//! Runs only on request: `cargo test --target x86_64-unknown-linux-gnu -- --ignored`
//! Needs the Steam install mounted at the path below.
//!
//! Only the looter's own signatures live here. The static-info accessor census
//! and the tables resolved through it moved to `crates/desert-core/tests/gimmick_real.rs`,
//! which is where the code they test lives; `just test-game` runs both files.

use desert_harvest::pattern::{self, Found, Pattern};
use desert_harvest::{looter::native, pe, rtti};

fn game_exe() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("EXE") { return path.into(); }
    let dir = std::env::var_os("CD_BIN64").unwrap_or_else(||
        "/mnt/f/SteamLibrary/steamapps/common/Crimson Desert/bin64".into());
    std::path::PathBuf::from(dir).join("CrimsonDesert.exe")
}

/// `desert_harvest::looter::game::SIGNATURES`, spelled out again because that
/// module is Windows-only and these tests run natively, with the RVA each one
/// hits on Steam build 27471360. All ten, `loot_grant` and `item_log` included
/// (`item_log` was added on 26361232 and has no older RVA). The patterns
/// were re-derived on 26345091, whose RVAs were, in this order: 0x161AFD0,
/// 0x29A8370, 0x3B539AF, 0x2D35585, 0x1937610, 0x29A97C3, 0x22D6A50, 0x22D6D70,
/// 0x2E1F010. On 26356046 they were 0x161AFD0, 0x29A86A0, 0x3B53D6F,
/// 0x2D358B5, 0x1937610, 0x29A9AF3, 0x22D6A50, 0x22D6D70, 0x2E1F340; every one
/// was exactly 0x50 lower on 26361232 (0x161AF80, 0x29A8650, 0x3B53C9F,
/// 0x2D35865, 0x19375C0, 0x29A9AA3, 0x22D6A00, 0x22D6D20, 0x2E1F2F0, and
/// `item_log` 0x116A5B0). On 26423880 each moved up by its own amount, from
/// +0x1250 (`item_log`) to +0x5A60 (`area_sweep`): 0x161C490, 0x29AC1E0,
/// 0x3B596FF, 0x2D3B0A5, 0x1938D70, 0x29AD633, 0x22D9620, 0x22D9940,
/// 0x2E24BA0 and 0x116B800. On 26480954 they moved up again, by +0x7B0
/// (`item_log`) to +0xDB0 (`area_sweep`): 0x161CCB0, 0x29ACE30, 0x3B5A4AF,
/// 0x2D3BD15, 0x19399B0, 0x29AE283, 0x22DA260, 0x22DA580, 0x2E25810 and
/// 0x116BFB0. On 26636972 everything moved and three patterns were
/// re-derived (`own_check_site`, `loot_grant`, `item_log`; the 26480954 forms
/// hit nowhere): 0x165D9C0, 0x2A0F460, 0x3BD3FAF, 0x2DA26DA, 0x199F370,
/// 0x2A108B3, 0x234ABA0, 0x234AEC0, 0x2E8CFC0 and 0x11A43C0. On 26949954 the
/// same three were re-derived again and the rest moved: 0x16E81B0, 0x2B38B00,
/// 0x3D385DF, 0x2EE4D39, 0x1A36070, 0x2B39F53, 0x241F550, 0x241F870, 0x2FD5670
/// and 0x121E290. On 27031466 all but `item_log` moved down by 0xF0..0x110.
const SIGNATURES: &[(&str, &str, usize)] = &[
    ("alloc_event", "48 89 5C 24 ?? 48 89 74 24 ?? 4C 89 44 24 ?? 48 89 4C 24 ?? 57 48 83 EC 30 8B F2 E8 ?? ?? ?? ?? BA ?? ?? 00 00 65 48 8B 04 25 58 00 00 00", 0x1715d60),
    ("enqueue", "48 89 5C 24 08 48 89 74 24 20 57 48 83 EC 20 48 8B ?? 38 65 48 8B 04 25 58 00 00 00", 0x2b562a0),
    ("area_sweep+0xF", "55 41 54 41 55 41 56 41 57 48 8B EC 48 83 EC 50 C5 F8 29 74 24 40 4C 8B ?? 48 8B ?? 48 8B ?? 44 8B", 0x3d65edf),
    ("own_check_site", "48 8B 89 20 01 00 00 E8 ?? ?? ?? ?? 84 C0 74 06 C6 45 ?? 02", 0x2f06386),
    ("get_pos", "40 53 48 83 EC 50 48 8B 41 68 48 8B 88 ?? 01 00 00 48 8B 01", 0x1a65340),
    ("desc_mask+queue_site", "E8 ?? ?? ?? ?? 44 8B 05 ?? ?? ?? ?? 0F B7 54 24 ?? E8 ?? ?? ?? ?? 4C 8B 25", 0x2b576f3),
    ("interaction_fn", "88 54 24 10 48 89 4C 24 08 53 55 56 57 41 54 41 55 41 56 41 57 48 83 EC 58 49 8B ?? 44 0F B6 ?? 4C 8B ??", 0x243e1d0),
    ("category_fn", "48 89 5C 24 18 88 54 24 10 55 56 57 41 54 41 55 41 56 41 57 48 8B EC 48 81 EC ?? ?? ?? ?? 41 8B D9 4D 8B F0 44 0F B6 EA 4C 8B F9", 0x243e4f0),
    ("loot_grant", "48 89 5C 24 08 4C 89 4C 24 20 48 89 54 24 10 55 56 57 41 54 41 55 41 56 41 57 48 8D AC 24 ?? ?? ?? ?? 48 81 EC ?? ?? ?? ?? 4D 8B E9 4C 8B E2 4C 8B F9", 0x2ff48d0),
    ("item_log", "48 89 5C 24 10 48 89 6C 24 18 48 89 74 24 20 48 89 4C 24 08 57 41 54 41 55 41 56 41 57 48 83 EC ?? 41 0F B7 F9 45 0F B7 F0 4C 8B EA 4C 8B E1 80 BC 24 ?? ?? ?? ?? 00 0F 85 ?? ?? ?? ?? 45 8B CE 41 83 E9 07 0F 84 ?? ?? ?? ?? 41 83 E9 11 0F 84", 0x1240650),
];

/// The steal check `own_check_site`'s call lands on, and the context static
/// its `lea r9` loads 0xE bytes before the site, on 27471360 (`0x298A880`
/// and the same context on 26949954; `0x2865990` and
/// `0x5970AE8` on 26636972; `0x28061C0` and
/// `0x58F4960` on 26480954, `0x2805550` and `0x58F2958` on 26423880; `0x28019C0` and
/// `0x58EC918` on 26361232; `0x2801700` and `0x58EB918` on 26345091; on
/// 26356046 the check was `0x2801A10` and the context `0x58EC918`).
const STEAL_CHECK_RVA: usize = 0x29ae260;
const STEAL_CTX_RVA: usize = 0x5b57438;

/// RVA of the catch-count patch site on 27471360 (file offset `0x2FA98B8`;
/// `0x2F8AF58`, file `0x2F8A358`, on 26949954;
/// `0x2E43AF8` on 26636972; `0x2DDCBD8`, file offset
/// `0x2DDBFD8`, on 26480954; `0x2DDBF68`, file `0x2DDB368`, on 26423880; `0x2DD6728`, file `0x2DD5B28`, on 26361232; `0x2DD6778`, file `0x2DD5B78`,
/// on 26356046; `0x2DD6448`, file `0x2DD5848`, on 26345091).
const CATCH_RVA: usize = 0x2faa4b8;

/// Where the `call rel32` at `e8` lands, `None` if there is no call there.
fn rel32_target(img: &[u8], e8: usize) -> Option<usize> {
    if img.get(e8) != Some(&0xE8) {
        return None;
    }
    desert_core::pattern::resolve_rip(img, e8, 1, 5)
}

#[test]
#[ignore]
fn all_signatures_unique_and_call_targets_verified() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).unwrap();
    assert_eq!(SIGNATURES.len(), 10);
    for (name, text, want) in SIGNATURES {
        let p = Pattern::parse(text).unwrap();
        match p.find_unique(&img) {
            Found::Unique(off) => {
                println!("{name:<22} = +0x{off:X}");
                assert_eq!(off, *want, "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    // The relations identity was confirmed by: the queue site's builder calls
    // `alloc_event` at +0x22 and `enqueue` at +0x98, and the steal-check call
    // and its context sit where `events::resolve` reads them.
    let rva = |n: &str| SIGNATURES.iter().find(|(s, _, _)| *s == n).unwrap().2;
    let q = rva("desc_mask+queue_site");
    assert_eq!(rel32_target(&img, q + 0x22), Some(rva("alloc_event")));
    assert_eq!(rel32_target(&img, q + 0x98), Some(rva("enqueue")));
    let own = rva("own_check_site");
    assert_eq!(rel32_target(&img, own + 7), Some(STEAL_CHECK_RVA));
    let lea = own - 0xE;
    assert_eq!(&img[lea..lea + 3], &[0x4C, 0x8D, 0x0D]);
    let disp = i32::from_le_bytes(img[lea + 3..lea + 7].try_into().unwrap());
    assert_eq!((lea as i64 + 7 + disp as i64) as usize, STEAL_CTX_RVA);

    // The gatherer's catch-count site is a code patch like the looter's hooks:
    // found once, at the pinned RVA, with the 13 bytes the stub replaces and
    // replays. `crates/desert-core/tests/gimmick_real.rs` checks it from the core side.
    use desert_core::creature::{CATCH_BYTES, CATCH_SITE, CATCH_STOLEN};
    let p = Pattern::parse(CATCH_SITE).unwrap();
    assert_eq!(p.find_unique(&img), Found::Unique(CATCH_RVA));
    assert_eq!(&img[CATCH_RVA..CATCH_RVA + CATCH_STOLEN], &CATCH_BYTES[..]);
    println!("catch site             = +0x{CATCH_RVA:X}");

    // The item-log gate replays the handler's first 15 bytes; they must be the
    // ones `looter::itemlog::ITEM_LOG_PROLOGUE` checks (that module is
    // Windows-only, so they are spelled again here).
    let il = rva("item_log");
    assert!(native::item_notice_layout(&img, il), "item notification grant layout changed");
    let ctor = rel32_target(&img, il + 0x648).unwrap();
    let mut img = img;
    img[ctor + 0x72] ^= 1;
    assert!(!native::item_notice_layout(&img, il), "quantity offset changed");
    assert!(!native::item_notice_layout(&img, usize::MAX));
    assert_eq!(
        &img[il..il + 15],
        &[0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x6C, 0x24, 0x18, 0x48, 0x89, 0x74, 0x24, 0x20]
    );
}

/// `game::resolve` scans for all ten in one walk of the image rather than one
/// walk each (1.56 s to 0.22 s measured on build 25246367). One walk is only
/// worth having if it answers what ten walks did, and a signature table is exactly
/// where that could quietly stop being true: the walk anchors each pattern on
/// its rarest byte, so which byte carries which signature depends on the image.
/// The test above is the oracle for the addresses; this is the oracle for the
/// scan that finds them.
#[test]
#[ignore]
fn the_one_pass_scan_agrees_with_one_pattern_at_a_time() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).unwrap();
    let pats: Vec<Pattern> =
        SIGNATURES.iter().filter_map(|(_, t, _)| Pattern::parse(t)).collect();
    assert_eq!(pats.len(), SIGNATURES.len(), "every signature parses");

    let one_at_a_time: Vec<Found> = pats.iter().map(|p| p.find_unique(&img)).collect();
    let one_pass = pattern::find_unique_multi(&pats, &img);

    for (i, (name, _, _)) in SIGNATURES.iter().enumerate() {
        assert_eq!(one_pass[i], one_at_a_time[i], "{name}");
        println!("{name:<22} {:?}", one_pass[i]);
    }
}


// Keep this independent so a missing world anchor cannot mask a broken
// queue, ownership check, catch site or item log.
#[test]
#[ignore]
fn actor_manager_and_native_builders_are_unique() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let h = pe::parse(&file).unwrap();
    let mut img = pe::file_to_image(&file).unwrap();
    // This build must work without the old RTTI chain.
    assert!(rtti::vtables_for_class(&img, h.image_base, ".?AVClientActorManager@pa@@").is_empty());
    let pats: Vec<_> = native::SIGNATURES.iter().map(|(_, p)| Pattern::parse(p).unwrap()).collect();
    let found = pattern::find_unique_multi(&pats, &img);
    let mut hits = std::collections::HashMap::new();
    for ((name, _), result) in native::SIGNATURES.iter().zip(found) {
        let Found::Unique(rva) = result else { panic!("{name} {result:?}") };
        println!("{name} +{rva:#x}");
        hits.insert(*name, rva);
    }
    for (name, _, rva) in SIGNATURES {
        hits.insert(*name, *rva);
    }
    let hit = |name: &str| hits.get(name).copied();
    let site = native::ground_site(&img, hit).unwrap();
    assert_eq!(site, 0x2f067e0);
    // The copy helper is in an execute-only section absent from the runtime
    // scan. Follow its thunk on disk and verify the row, allocation, copy
    // constructor and unconditional UID reset against the installed game.
    let thunk = rel32_target(&img, hits["ground_copy"] + 0x1d).unwrap();
    assert_eq!(img[thunk], 0xe9);
    let helper = pattern::resolve_rip(&img, thunk, 1, 5).unwrap();
    assert!(img[helper + 0x12..].starts_with(&[0xc6, 1, 0, 0x48, 0x8d, 0x79, 0x30]));
    assert!(img[helper + 0x3e..].starts_with(&[0xb9, 0xc8, 0, 0, 0]));
    let ctor = rel32_target(&img, helper + 0x84).unwrap();
    assert_eq!(ctor + 0x1f, hits["instance_fields"]);
    assert!(img[helper + 0x9c..].starts_with(&[0x48, 0x89, 0x1f, 0x48, 0xc7, 3, 0xff, 0xff, 0xff, 0xff]));
    for at in [site, site - 0x100, site + 0x29, site + 0x79] {
        img[at] ^= 1;
        assert_eq!(native::ground_site(&img, hit), None);
        img[at] ^= 1;
    }
    assert!(native::ground_stack_layout(&img, hit));
    for at in [0x2f05afc, 0x2f05b96, 0x2f05cfe, 0x2f05d84, 0x2f05d94, 0x2f05fd5,
               0x2f05ff9, 0x2f06010, 0x2f06301, 0x2f06311] {
        img[at] ^= 1;
        assert!(!native::ground_stack_layout(&img, hit), "{at:#x}");
        img[at] ^= 1;
    }
    assert_eq!(native::gather_grant_site(&img, hit), Some(0x2f07555));
    for at in [0x2f0600c, 0x2f0712a, 0x2f07212, 0x2f07555, 0x2f0759c,
        0x1d686a9, 0x277e225, 0x277e233, 0x2efff6c, 0x2623014] {
        img[at] ^= 1;
        assert_eq!(native::gather_grant_site(&img, hit), None);
        img[at] ^= 1;
    }
    let slot = native::client_slot(&img, hit).unwrap();
    assert_eq!(slot, 0x70aa5b0);
    assert!(h.sections.iter().any(|s| s.is_data()
        && (s.virtual_address..s.virtual_address + s.virtual_size).contains(&(slot as u32))));
    assert!(native::components(&img, hit, 0x70ab198));
    assert!(!native::components(&img, hit, 0x70ab190));
    let queue = hits["desc_mask+queue_site"];
    let ids = native::event_ids(&img, hit, queue);
    assert_eq!(ids, native::EventIds { pickup: Some(2062), catch: Some(2052), skin: Some(2026), trust: Some(2073) });
    assert!(native::trust_layout(&img, 0x70ab110));
    assert!(!native::trust_layout(&img, 0x70ab118));
    img[0x21a804d] ^= 1;
    assert!(!native::trust_layout(&img, 0x70ab110));
    img[0x21a804d] ^= 1;
    for offset in [0x2f265f1, 0xe654d3c] {
        img[offset] ^= 1;
        assert_eq!(native::event_ids(&img, hit, queue), native::EventIds { trust: None, ..ids });
        img[offset] ^= 1;
    }
    // Simulate a different client global and a changed enqueue destination.
    img[hits["client_player"] + 3] ^= 8;
    assert_eq!(native::client_slot(&img, hit), None);
    img[hits["pickup_builder"] + 0xeb] ^= 1;
    assert_eq!(native::event_ids(&img, hit, queue), native::EventIds { pickup: None, ..ids });
}
