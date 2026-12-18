//! Runs only on request, against the installed game exe:
//! `cargo test --release --target x86_64-unknown-linux-gnu -p desert-dispatch --test banking_real -- --ignored --nocapture`
//!
//! The `[banking]` line's two gates, found by signature the way the plugin
//! finds them at startup (`node::globals::resolve_gates`), pinned to Steam
//! build 27471360. The signatures were derived on 26345091 and re-derived on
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

/// The deferred-reward and surplus-worker gates on 27471360 (`0x703EC78` and
/// `0x70159D8` on 27311695, `0x738A288` and
/// `0x73615C8` on 26949954, `0x71DED98` and
/// `0x71B6768` on 26636972, `0x715A1D8` and
/// `0x7131ED8` on 26480954, `0x71580B8` and
/// `0x712FDB8` on 26423880, `0x7150E18` and
/// `0x7128CA8` on 26361232 and 26356046, `0x714FE68` and
/// `0x7127CF8` on 26345091; `0x6BC6AA8` and `0x6BA07C8` on 25116796, never
/// re-derived on the builds between).
const DEFERRED_GATE_RVA: usize = 0x7042D38;
const SURPLUS_GATE_RVA: usize = 0x7019A98;
/// The surplus-worker rate global the same arithmetic multiplies by: 0xA0
/// below the surplus gate on 25116796 (`0x6BA0728`), on 26345091, on
/// 26361232, on 26423880 (`0x712FD18`), on 26480954 (`0x7131E38`) and on
/// 26636972 (`0x71B66C8`), on 26949954 (`0x7361528`) and on 27311695
/// (`0x7015938`). On 27471360 the rate is at `0x70199F8`.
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
    // The payout independently reads the same minimum as the mission reader.
    assert_eq!(&img[hit + 8..hit + 10], &[0x8B, 0x83]);
    assert_eq!(&img[hit + 10..hit + 14], &(desert_dispatch::node::parsed::OP_MIN_OPERATORS as u32).to_le_bytes());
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
    // 27471360 reads a u32 name key, stores its u16 index, then stores the
    // group immediately before the material vector. The list uses index << 8.
    use desert_dispatch::node::parsed;
    assert!(img[0x180dded..].starts_with(&[0x41, 0xb8, 4, 0, 0, 0]));
    assert!(img[0x180de2a..].starts_with(&[0x66, 0x41, 0x89, 0x46, 0x6c]));
    assert!(img[0x180deb7..].starts_with(&[0x66, 0x41, 0x89, 0x4e, parsed::OP_GROUP as u8]));
    assert!(img[0x183a227..].starts_with(&[0x48, 0xc1, 0xe1, 8, 0x48, 0x03, 0x0b]));
    assert_eq!(parsed::OP_STRIDE, 1 << 8);
    // Each lea rdx,[r14+disp32] passes a field to its reader.
    for (site, offset) in [
        (0x180deef, parsed::OP_REWARD_1), (0x180df0e, parsed::OP_REWARD_2),
        (0x180df8c, parsed::OP_UNKNOWN_C0), (0x180dfb2, parsed::OP_MIN_OPERATORS),
        (0x180dfd8, parsed::OP_MAX_OPERATORS), (0x180dffe, parsed::OP_COMBAT_POWER),
        (0x180e058, parsed::OP_SKILL_STAT), (0x180e074, parsed::OP_SKILL_REQ),
        (0x180e137, parsed::OP_CONDS),
    ] {
        assert!(img[site..].starts_with(&[0x49, 0x8d, 0x96]), "field reader at {site:#x}");
        assert_eq!(&img[site + 3..site + 7], &(offset as u32).to_le_bytes(), "offset at {site:#x}");
    }
    assert_eq!(parsed::OP_COND_COUNT, parsed::OP_CONDS + 8);

    // The material reader stores the item index at +0 and reads an i64
    // into +8. Its caller appends one 32-byte row to the mission's vector.
    assert!(sites.manager_slot(&img, gimmick::ITEM_TABLE).is_ok());
    assert_eq!((parsed::OP_COSTS, parsed::OP_COST_COUNT, parsed::COST_STRIDE, parsed::COST_AMOUNT),
               (0x70, 0x78, 32, 8));
    assert!(img[0x180debc..].starts_with(&[0x49, 0x8d, 0x56, 0x70, 0x48, 0x8b, 0xce, 0xe8]));
    assert_eq!(desert_core::pattern::resolve_rip(&img, 0x180dec3, 1, 5), Some(0x1839b80));
    assert!(img[0x1839c4a..].starts_with(&[0x8b, 0x4b, 8]));
    assert!(img[0x1839c58..].starts_with(&[0x48, 0xc1, 0xe1, 5, 0xc5, 0xfc, 0x11, 4, 1]));
    assert_eq!(desert_core::pattern::resolve_rip(&img, 0x1839c18, 1, 5), Some(0x1823c50));
    assert!(img[0x1823cc4..].starts_with(&[0x66, 0x89, 7]));
    assert!(img[0x1823cfc..].starts_with(&[0x48, 0x8d, 0x57, 8, 0x48, 0x8b, 3, 0x41, 0xb8, 8, 0, 0, 0]));
    for (table, rva) in [(gimmick::FACTION_NODE_TABLE, 0x546190usize), (gimmick::DROPSET_TABLE, 0x5c5680)] {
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
