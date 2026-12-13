//! Runs only on request, against the installed game exe:
//! `cargo test --release --target x86_64-unknown-linux-gnu -p desert-dispatch --test banking_real -- --ignored --nocapture`
//!
//! The `[banking]` line's two gates, found by signature the way the plugin
//! finds them at startup (`node::globals::resolve_gates`), pinned to Steam
//! build 27311695. The signatures were derived on 26345091 and re-derived on
//! 26636972; the gates resolved to the same two addresses on 26356046 and
//! 26361232 and moved on 26423880, 26480954, 26636972, 26949954 and 27311695
//! (where the unchanged signatures still hit once; both gates 0x80 lower). Also the two record loaders the
//! dispatch hooks patch, and the prologue they check before patching.

use desert_core::pe;
use desert_dispatch::node::globals;

fn game_exe() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("EXE") { return path.into(); }
    let dir = std::env::var_os("CD_BIN64").unwrap_or_else(||
        "/mnt/f/SteamLibrary/steamapps/common/Crimson Desert/bin64".into());
    std::path::PathBuf::from(dir).join("CrimsonDesert.exe")
}

/// The deferred-reward and surplus-worker gates on 27311695 (`0x738A288` and
/// `0x73615C8` on 26949954, `0x71DED98` and
/// `0x71B6768` on 26636972, `0x715A1D8` and
/// `0x7131ED8` on 26480954, `0x71580B8` and
/// `0x712FDB8` on 26423880, `0x7150E18` and
/// `0x7128CA8` on 26361232 and 26356046, `0x714FE68` and
/// `0x7127CF8` on 26345091; `0x6BC6AA8` and `0x6BA07C8` on 25116796, never
/// re-derived on the builds between).
const DEFERRED_GATE_RVA: usize = 0x703EC78;
const SURPLUS_GATE_RVA: usize = 0x70159D8;
/// The surplus-worker rate global the same arithmetic multiplies by: 0xA0
/// below the surplus gate on 25116796 (`0x6BA0728`), on 26345091, on
/// 26361232, on 26423880 (`0x712FD18`), on 26480954 (`0x7131E38`) and on
/// 26636972 (`0x71B66C8`), on 26949954 (`0x7361528`) and on 27311695
/// (`0x7015938`), as this test checks.
const RATE_BELOW_SURPLUS: usize = 0xA0;

#[test]
#[ignore]
fn the_banking_gates_resolve_once_each_to_zero_initialised_data() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).expect("image layout");
    let (deferred, surplus) = globals::resolve_gates(&img);
    println!("deferred-reward gate = {deferred:X?}");
    println!("surplus-worker gate  = {surplus:X?}");
    assert_eq!(deferred, Ok(DEFERRED_GATE_RVA));
    assert_eq!(surplus, Ok(SURPLUS_GATE_RVA));
    // Both are zero in the file image: zero-initialised data, as on 25116796.
    assert_eq!(img.get(DEFERRED_GATE_RVA), Some(&0));
    assert_eq!(img.get(SURPLUS_GATE_RVA), Some(&0));

    // The surplus read's arithmetic still names the rate global the old build
    // kept at the same distance: `movsxd rax,[rip+rate]` 0x1D past the `38`
    // (0x1E through 26480954, before the operator-count load lost its REX).
    let p = desert_core::pattern::Pattern::parse(globals::SURPLUS_GATE_SIG).unwrap();
    let hit = match p.find_unique(&img) {
        desert_core::pattern::Found::Unique(h) => h,
        other => panic!("{other:?}"),
    };
    let movsxd = hit + 0x1D;
    assert_eq!(&img[movsxd..movsxd + 3], &[0x48, 0x63, 0x05]);
    let rate = desert_core::pattern::resolve_rip(&img, movsxd, 3, 7).unwrap();
    assert_eq!(rate, SURPLUS_GATE_RVA - RATE_BELOW_SURPLUS);
}

/// The two record loaders the dispatch hooks patch, found the way the plugin
/// finds them (`AccessorSites::scan` with the image base, then
/// `record_loader`), open with exactly the 16 bytes `patch::LOADER_PROLOGUE`
/// says, and their accessors fill a one-record stream at `+0x20/+0x28/+0x2c`
/// with the cursor 0. RVAs on 26949954: `FactionNode` `+0x530050`,
/// `dropsetinfo` `+0x5ADDC0`.
#[test]
#[ignore]
fn the_dispatch_loaders_resolve_with_the_prologue_the_hooks_check() {
    use desert_core::gimmick::{self, AccessorSites, CursorFill};
    use desert_dispatch::patch::{LOADER_PROLOGUE, LOADER_STOLEN};
    let file = std::fs::read(game_exe()).expect("game exe present");
    let h = pe::parse(&file).expect("PE32+ headers");
    let img = pe::file_to_image(&file).expect("image layout");
    let base = h.image_base as usize;
    let sites = AccessorSites::scan(&img, Some(base)).expect("accessor scan");
    // The material reader stores the item index at +0 and reads an i64
    // into +8. Its caller appends one 32-byte row to the mission's vector.
    use desert_dispatch::node::parsed;
    assert!(sites.manager_slot(&img, gimmick::ITEM_TABLE).is_ok());
    assert_eq!((parsed::OP_COSTS, parsed::OP_COST_COUNT, parsed::COST_STRIDE, parsed::COST_AMOUNT),
               (0x98, 0xa0, 32, 8));
    assert!(img[0x180b8f2..].starts_with(&[0x48, 0x8d, 0x95, 0x98, 0, 0, 0, 0x48, 0x8b, 0xce, 0xe8]));
    assert_eq!(desert_core::pattern::resolve_rip(&img, 0x180b8fc, 1, 5), Some(0x1837560));
    assert!(img[0x183762a..].starts_with(&[0x8b, 0x4b, 8]));
    assert!(img[0x1837638..].starts_with(&[0x48, 0xc1, 0xe1, 5, 0xc5, 0xfc, 0x11, 4, 1]));
    assert_eq!(desert_core::pattern::resolve_rip(&img, 0x18375f8, 1, 5), Some(0x1821630));
    assert!(img[0x18216a4..].starts_with(&[0x66, 0x89, 7]));
    assert!(img[0x18216dc..].starts_with(&[0x48, 0x8d, 0x57, 8, 0x48, 0x8b, 3, 0x41, 0xb8, 8, 0, 0, 0]));
    for (table, rva) in [(gimmick::FACTION_NODE_TABLE, 0x545f90usize), (gimmick::DROPSET_TABLE, 0x5C5410)] {
        let name = String::from_utf8_lossy(table);
        let at = sites.record_loader(&img, base, table).expect("loader resolves") - base;
        println!("{name} loader +0x{at:X}");
        assert_eq!(at, rva, "{name} loader");
        assert_eq!(img.get(at..at + LOADER_STOLEN), Some(&LOADER_PROLOGUE[..]), "{name} prologue");
        let fill = sites.stream_fill(&img, table).expect("stream fill parses");
        assert_eq!((fill.layout.buf, fill.layout.size, fill.layout.cursor), (0x20, 0x28, 0x2c), "{name} stream");
        assert_eq!(fill.cursor, CursorFill::Register, "{name}: one record per load, cursor 0");
    }
}
