//! Runs only on request:
//! `cargo test --release --target x86_64-unknown-linux-gnu -p desert-core -- --ignored --nocapture`
//!
//! Needs the Steam install at the path below, and for the four table tests
//! the game's own `gimmickinfo` table as `just extract-tables` writes it into
//! `analysis/tables/` (or `CD_TABLES`). When the table is absent those four
//! print a skip notice and pass without proving anything, rather than failing
//! for a file nobody deleted. Every other test here needs only the exe.
//! Same shape as `crates/desert-harvest/tests/game_exe.rs`: these are the tests to run
//! after a game update, because they are what break first.

use std::collections::{BTreeMap, BTreeSet};

use desert_core::creature::{self, CATCH_BYTES, CATCH_CALL_END, CATCH_SITE, CATCH_STOLEN};
use desert_core::gimmick::{self, LOADER_PROLOGUE, LOADER_STOLEN};
use desert_core::pattern::{Found, Pattern};
use desert_core::pe;

fn game_exe() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("EXE") { return path.into(); }
    let dir = std::env::var_os("CD_BIN64").unwrap_or_else(||
        "/mnt/f/SteamLibrary/steamapps/common/Crimson Desert/bin64".into());
    std::path::PathBuf::from(dir).join("CrimsonDesert.exe")
}
/// The directory of extracted static-info tables: `CD_TABLES`, else
/// `<repo>/analysis/tables`, where `just extract-tables` writes them out of
/// the game's archives. A `desert-core` test cannot depend on `desert_tools`
/// (a separate workspace), so the archive is not read here directly.
fn tables_dir() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("CD_TABLES") {
        return std::path::PathBuf::from(p);
    }
    std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../analysis/tables"))
}

/// The `gimmickinfo` body, byte-identical to what the game loads.
fn table_path() -> std::path::PathBuf {
    tables_dir().join("gimmickinfo.staticinfobody")
}

/// The header beside it. On 26949954: a `u16` count, then `count` x `{u32
/// key, u32 name_len, name, u32 body offset, u32 size}`, the names the records
/// no longer carry themselves. Through 26636972 it was `count` x `{u32 key,
/// u32 body offset}` and the name was in the record.
fn header_path() -> std::path::PathBuf {
    tables_dir().join("gimmickinfo.staticinfoheader")
}

/// One record as the header describes it: where it sits in the body, its
/// size-derived end, its index and its name.
#[derive(Debug, Clone)]
struct Span {
    start: usize,
    end: usize,
    index: usize,
    name: String,
}

/// `key -> Span` of every record, from the 26949954 header, or why not. The
/// records must tile the body exactly, in index order.
fn record_ranges(header: &[u8], body_len: usize) -> Result<BTreeMap<u32, Span>, String> {
    let count = header.get(..2).and_then(|b| b.try_into().ok()).map(u16::from_le_bytes).ok_or("no count")? as usize;
    let mut out = BTreeMap::new();
    let (mut at, mut next) = (2usize, 0usize);
    for index in 0..count {
        let key = u32_at(header, at).ok_or("header cut short")?;
        let len = u32_at(header, at + 4).ok_or("header cut short")? as usize;
        let name = header.get(at + 8..at + 8 + len).ok_or("name cut short")?;
        let start = u32_at(header, at + 8 + len).ok_or("offset cut short")? as usize;
        let size = u32_at(header, at + 12 + len).ok_or("size cut short")? as usize;
        at += 16 + len;
        let end = start + size;
        if start != next || end > body_len || size == 0 {
            return Err(format!("record {index} ({key}): {start}..{end}, expected to start at {next}"));
        }
        next = end;
        let name = String::from_utf8_lossy(name).into_owned();
        if out.insert(key, Span { start, end, index, name }).is_some() {
            return Err(format!("key {key} twice"));
        }
    }
    if at != header.len() || next != body_len {
        return Err(format!("header ends at {at} of {}, records at {next} of {body_len}", header.len()));
    }
    Ok(out)
}

/// The loud notice a table test prints instead of passing quietly.
fn skipped(what: &str) {
    assert!(std::env::var_os("CD_REQUIRE_TABLES").is_none(),
        "{what}: missing or invalid fixture in {}", tables_dir().display());
    let bar = "=".repeat(76);
    println!("\n{bar}");
    println!("!! SKIPPED: {what} DID NOT RUN. THIS TEST PROVED NOTHING. !!");
    println!("{bar}");
    println!("missing fixture: {}", table_path().display());
    println!();
    println!("Run `just extract-tables` to write the game's static-info tables into");
    println!("analysis/tables/ (CD_TABLES overrides the directory). Read this as a hole");
    println!("in coverage, not a pass.");
    println!("{bar}\n");
}

/// RVA of the `gimmickinfo` record loader on Steam build 27311695 (`0x3E7730` on 26949954, `0x3DC7F0`
/// on 26636972, `0x3D9280` on 26480954, `0x3D8FA0` on 26423880, `0x3D89A0` on 26361232, 26356046 and
/// 26345091, where it was re-derived; was `0x38BA40`, `FUN_14038ba40`, on
/// 25477059, `0x385CD0` on 25246367 and `FUN_1403856b0` on the build before
/// that; the function is the same, the address is not).
const LOADER_RVA: usize = 0x3EE190;

/// RVAs of the two `*InfoManager` global pointer slots on Steam build 27311695
/// (`0x73F21D8` and `0x73F2200` on 26949954, `0x7246370` and `0x7246398` on 26636972, `0x71C1080` and `0x71C10A8` on 26480954, `0x71BEE70` and `0x71BEE98` on
/// 26423880, `0x71B7BD0` and `0x71B7BF8` on 26361232 and 26356046, `0x71B6C20`
/// and `0x71B6C48` on 26345091, `0x6D69AA8` and `0x6D69AC8` on 25477059,
/// `0x6C2E2E8` and `0x6C2E308` on 25246367). These are the oracle for
/// `gimmick::resolve_manager_slot`, and are the values
/// `crates/desert-harvest/src/looter/tables.rs` used to carry as hard-coded
/// constants before the slots were resolved by content at startup.
const ITEM_INFO_SLOT_RVA: usize = 0x70A70B0;
const GIMMICK_INFO_SLOT_RVA: usize = 0x70A70D8;

/// RVA of the `mov r8d,1` inside the catch-count function on Steam build
/// 27311695 (`0x2F8AF58` on 26949954, `0x2E43AF8` on 26636972, `0x2DDCBD8` on 26480954, `0x2DDBF68` on 26423880, `0x2DD6728` on
/// 26361232, `0x2DD6778` on 26356046, `0x2DD6448` on 26345091, `0x2B42FB1` on
/// 25477059, `0x2A75891` on 25246367, inside `FUN_142a73c20` on the build
/// before that; `docs/reference-internals.md` section 17.4).
const CATCH_RVA: usize = 0x2FA7BD8;

#[test]
#[ignore]
fn resolves_the_record_loader_in_the_game_exe() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let h = pe::parse(&file).expect("PE32+ headers");
    let img = pe::file_to_image(&file).expect("image layout");
    let base = h.image_base as usize;

    let loader = gimmick::resolve_record_loader(&img, base).expect("loader resolved");
    println!("image_base    = 0x{base:X}");
    println!("record loader = 0x{loader:X} (rva 0x{:X})", loader - base);
    assert_eq!(loader, base + LOADER_RVA);

    let prologue = img.get(LOADER_RVA..LOADER_RVA + LOADER_STOLEN).expect("prologue in image");
    println!("prologue      = {}", hex(prologue));
    assert_eq!(prologue, &LOADER_PROLOGUE[..]);

    // The stream layout the hook reads, parsed from the same accessor, both
    // through the full scan and through the lea-only scan the gatherer makes.
    let stream = gimmick::resolve_stream_layout(&img, base);
    println!("stream layout = {stream:X?}");
    assert_eq!(stream, Ok(STREAM_LAYOUT));
    let sites = gimmick::AccessorSites::scan(&img, None).expect("patterns parse");
    assert_eq!(sites.stream_layout(&img, gimmick::GIMMICK_TABLE), Ok(STREAM_LAYOUT));
    assert_eq!(sites.stream_fill(&img, gimmick::GIMMICK_TABLE), Ok(STREAM_FILL));
}

/// The looter's two info-manager slots, resolved by content instead of by
/// the two constants the plugin used to carry. Each is the `mov rcx,[rip+disp]`
/// in the getters that call the accessor function naming the table.
#[test]
#[ignore]
fn resolves_the_info_manager_slots_in_the_game_exe() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).expect("image layout");

    let item = gimmick::resolve_manager_slot(&img, gimmick::ITEM_TABLE);
    show("iteminfo", &item);
    assert_eq!(item, Ok(ITEM_INFO_SLOT_RVA));

    let gim = gimmick::resolve_manager_slot(&img, gimmick::GIMMICK_TABLE);
    show("gimmickinfo", &gim);
    assert_eq!(gim, Ok(GIMMICK_INFO_SLOT_RVA));
}

/// The gatherer's second hook: the catch count for insects and fish.
///
/// Unlike the record loader, this one is a patch on the game's *code*, so the
/// signature and the bytes it overwrites are the whole safety argument. Both
/// are checked here: the site must be found exactly once, and the 13 bytes
/// there must be the `mov r8d,1` + `lea rdx,[rbp+0x1d0]` the stub replaces
/// and replays. If either fails after a game update, the plugin refuses to
/// patch at runtime and only the Bugs/Fish multipliers stop working.
#[test]
#[ignore]
fn finds_the_catch_count_site_in_the_game_exe() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).expect("image layout");

    let pat = Pattern::parse(CATCH_SITE).expect("the catch-site pattern parses");
    let at = match pat.find_unique(&img) {
        Found::Unique(at) => at,
        other => panic!("catch site: {other:?}"),
    };
    println!("catch count   = rva 0x{at:X} (0x{:X})", at + 0x1_4000_0000usize);
    assert_eq!(at, CATCH_RVA);

    let stolen = img.get(at..at + CATCH_STOLEN).expect("stolen bytes in image");
    println!("stolen bytes  = {}", hex(stolen));
    assert_eq!(stolen, &CATCH_BYTES[..]);

    // The register the stub hands the callback as the creature actor, read
    // off the `mov rdx,[reg+0x68]` past the call: rsi since 26636972 (r15
    // through 26480954, which is what left every catch at 1x on 0.16.2's
    // first launch).
    let after = img.get(at + CATCH_CALL_END..at + CATCH_CALL_END + 8).expect("past the call");
    let reg = creature::catch_actor_register(after);
    println!("actor in      = {} ({})", reg.map_or("?", creature::reg_name), hex(after));
    assert_eq!(reg, Some(6), "rsi");
}

/// The `[slot]` line the looter logs, printed here for the same reason.
fn show(table: &str, got: &Result<usize, String>) {
    match got {
        Ok(rva) => println!("[slot] {table:<22} = +0x{rva:X}"),
        Err(e) => println!("[slot] {table:<22} NOT FOUND: {e}"),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X} ")).collect::<String>().trim_end().to_string()
}

// ---------------------------------------------------------------------------
// The archive table: records, output blocks and `multiply`
// ---------------------------------------------------------------------------

/// A record is identified by its key and its name.
type Record = (u32, String);

/// One shared scan answers exactly what a scan per call answers, on the real
/// exe.
///
/// `AccessorSites` exists because finding the getters and accessor functions
/// does not depend on which table is being asked about, so `desert-dispatch`
/// can resolve every table it wants from one pass over the image. The
/// synthetic-image test in `gimmick.rs` proves the equivalence on a five-site
/// fixture; this proves it on the 151 real ones, which is where a filtering
/// mistake that the fixture is too small to expose would show up.
#[test]
#[ignore]
fn one_shared_scan_answers_what_a_scan_per_call_answers() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).expect("image layout");
    let base = pe::parse(&file).expect("PE32+ headers").image_base as usize;
    let sites =
        gimmick::AccessorSites::scan(&img, Some(base)).expect("the patterns are well formed");

    for table in [
        gimmick::GIMMICK_TABLE,
        gimmick::ITEM_TABLE,
        gimmick::DROPSET_TABLE,
        gimmick::FACTION_NODE_TABLE,
        b"Skill",
    ] {
        let name = String::from_utf8_lossy(table);
        assert_eq!(
            sites.manager_slot(&img, table),
            gimmick::resolve_manager_slot_based(&img, base, table),
            "manager slot disagrees for {name}"
        );
        assert_eq!(
            sites.record_loader(&img, base, table),
            gimmick::resolve_record_loader_for(&img, base, table),
            "record loader disagrees for {name}"
        );
        println!("{name:<12} agrees: slot {:X?}", sites.manager_slot(&img, table));
    }

    // The base-less scan the looter makes: the `lea` encoding only, and the
    // same answers for the two tables it wants.
    let lea = gimmick::AccessorSites::scan(&img, None).expect("the patterns are well formed");
    for table in [gimmick::GIMMICK_TABLE, gimmick::ITEM_TABLE] {
        assert_eq!(
            lea.manager_slot(&img, table),
            gimmick::resolve_manager_slot(&img, table),
            "base-less manager slot disagrees for {}",
            String::from_utf8_lossy(table)
        );
    }
}

/// Every independently found min/max field in a record: every `FF FF`
/// (`enchantLevel`) preceded by two `u64`s in `1..=100000` with the first no
/// larger than the second. Since 26949954 blocks have no fixed length, so this
/// anchors on the tail alone, spelled as literals so it stays independent of
/// `gimmick::TAIL_*`. Looser than `gimmick::block_at` on purpose (no list, no
/// head, no item or pad clause), so an edit `multiply` makes anywhere but a
/// block's two scalars cannot hide in it.
fn block_scalar_offsets(rec: &[u8]) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for t in 16..rec.len().saturating_sub(1) {
        if rec.get(t..t + 2) != Some(&[0xFF, 0xFF][..]) {
            continue;
        }
        let at = |o: usize| rec.get(o..o + 8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes);
        let (Some(min), Some(max)) = (at(t - 16), at(t - 8)) else { continue };
        if (1..=100_000).contains(&min) && min <= max && max <= 100_000 {
            out.insert(t - 16);
            out.insert(t - 8);
        }
    }
    out
}

/// `gimmick::multiply` at 2 against every `collect::COLLECT_RECORDS` row, on
/// the game's own table: each row gets at least one edit, every edit lands on
/// a block's min or max field (found by [`block_scalar_offsets`], not by
/// `multiply`'s own detector), reads the vanilla `u64` that is really there,
/// and doubles it. The rows are derived from this same archive table, so this
/// is the check that every row is one the hook can actually multiply.
///
/// Records are cut out of the body by the archive's own offsets table, the
/// same split the game's manager keeps in its entries (`mgr+0x20`, the file
/// offset at `entry+4`), and each slice is
/// exactly what the record-loader hook is handed.
#[test]
#[ignore]
fn multiply_doubles_every_collect_record_from_the_archive_table() {
    let (Ok(table), Ok(header)) = (std::fs::read(table_path()), std::fs::read(header_path())) else {
        skipped("THE COLLECT-ROW MULTIPLY CHECK");
        return;
    };
    println!("table: {} ({} bytes)", table_path().display(), table.len());
    let ranges = record_ranges(&header, table.len()).expect("the header splits the body");
    assert_eq!(ranges.len(), 14222, "records on build 27311695");
    let shape = gimmick::detect_header_shape(&table).expect("the first record has one header shape");
    assert_eq!(shape, gimmick::HeaderShape::KeyOnly);

    let (mut records, mut blocks, mut scalars, mut most) = (0usize, 0usize, 0usize, 0usize);
    for &(key, name, family, display) in desert_core::collect::COLLECT_RECORDS {
        let span = ranges.get(&key).unwrap_or_else(|| panic!("{name} ({key}) is not in the table"));
        let rec = &table[span.start..span.end];
        let h = gimmick::parse_header_as(rec, shape).unwrap_or_else(|| panic!("{name}: no header"));
        assert_eq!((h.key, span.name.as_str()), (key, name), "the row names the record at its key");
        assert!(!display.is_empty(), "{name}: no display name");

        let expected_item = match key {
            1006477 | 1006478 | 1006510 => Some(1000431), // Freshwater Clam
            1010579..=1010581 => Some(1004112), // Tumbleweed
            _ => None,
        };
        if let Some(item) = expected_item {
            assert_eq!(family, desert_core::collect::Family::Foraging, "{name}");
            let outputs = gimmick::output_blocks(rec);
            assert_eq!(outputs.len(), 1, "{name}");
            let b = &outputs[0];
            assert_eq!((b.item, b.min, b.max), (item, 1, 1), "{name}");
        }
        let edits = gimmick::multiply(rec, 2);
        assert!(!edits.is_empty(), "{name} ({family:?}): multiply finds nothing to edit");
        let fields = block_scalar_offsets(rec);
        for e in &edits {
            assert!(fields.contains(&e.offset), "{name}: edit at +{} is not a block's min or max", e.offset);
            let vanilla = u64::from_le_bytes(rec[e.offset..e.offset + 8].try_into().unwrap());
            assert_eq!(e.old, vanilla, "{name}: +{} old", e.offset);
            assert_eq!(e.new, 2 * e.old, "{name}: +{} new", e.offset);
        }
        assert_eq!(edits.len() % 2, 0, "{name}: min and max in pairs");
        records += 1;
        blocks += edits.len() / 2;
        scalars += edits.len();
        most = most.max(edits.len() / 2);
    }
    println!("{records} records, {blocks} blocks, {scalars} scalars doubled; at most {most} blocks in one record");
    // Build 27311695, including three Freshwater Clam and three Tumbleweed variants.
    assert_eq!((records, blocks, scalars), (300, 612, 1224));
    // `desert_harvest::gatherer::remember` keeps at most 8 blocks a record.
    assert!(most <= 8, "a row has {most} blocks");
}

// ---------------------------------------------------------------------------
// The DMM pack against `multiply`
// ---------------------------------------------------------------------------

const PACK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../desert-gatherer-dmm");

/// Minimal JSON field reader: no serde, no new dependencies. The pack files are
/// machine-written by `dmm-pack` (`crates/tools/src/bin/dmm-pack.rs`), so every
/// change object has its fields in the same order (`offset`, `record_key`,
/// `record_rel_offset`, `record_name`, `label`, `original`, `patched`)
/// and plain string searching is enough.
fn number_after(text: &str, key: &str, from: usize) -> Option<(u64, usize)> {
    let at = text.get(from..)?.find(key)? + from + key.len();
    let rest = text.get(at..)?;
    let digits: String = rest.trim_start().chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    Some((digits.parse().ok()?, at))
}

fn string_after(text: &str, key: &str, from: usize) -> Option<(String, usize)> {
    let at = text.get(from..)?.find(key)? + from + key.len();
    let rest = text.get(at..)?;
    let open = rest.find('"')? + 1;
    let close = rest.get(open..)?.find('"')? + open;
    Some((rest.get(open..close)?.to_string(), at + close))
}

/// A `u64` written as 16 little-endian hex digits, the pack's `original` and
/// `patched`.
fn le_hex(s: &str) -> Option<u64> {
    if s.len() != 16 {
        return None;
    }
    let mut b = [0u8; 8];
    for (i, byte) in b.iter_mut().enumerate() {
        *byte = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(u64::from_le_bytes(b))
}

/// One pack family: `(key, name) -> record-relative offset -> (old, new)`.
type PackFamily = BTreeMap<Record, BTreeMap<usize, (u64, u64)>>;

/// Every change of one module, by record. `None` if a change object does not
/// have its fields in the documented order, or a value does not parse.
///
/// `record_rel_offset`, not `offset`: it counts from the record's `u32` key,
/// which `multiply`'s own `Edit::offset` reaches by adding the key's position in
/// the record, so the two sets compare without trusting any absolute address.
fn read_pack_family(text: &str) -> Option<PackFamily> {
    let mut out: PackFamily = BTreeMap::new();
    let mut cur = 0usize;
    while let Some((_, at)) = number_after(text, "\"offset\":", cur) {
        let (key, at) = number_after(text, "\"record_key\":", at)?;
        let (rel, at) = number_after(text, "\"record_rel_offset\":", at)?;
        let (entry, at) = string_after(text, "\"record_name\":", at)?;
        let (old, at) = string_after(text, "\"original\":", at)?;
        let (new, at) = string_after(text, "\"patched\":", at)?;
        let prev = out.entry((u32::try_from(key).ok()?, entry)).or_default().insert(rel as usize, (le_hex(&old)?, le_hex(&new)?));
        if prev.is_some() {
            return None;
        }
        cur = at;
    }
    Some(out)
}

/// The DMM pack is exactly what `gimmick::multiply` does, record by record, on
/// the game's own table.
///
/// For every change in `desert-gatherer-dmm/* - 2X.json`, the record named by
/// `record_key` and `record_name` is cut out of the body by the archive's offsets
/// table, `multiply(rec, 2)` is run over it, and the two must agree exactly:
/// the same record-relative offsets (no edit missing, none extra) with the same
/// old and new values. That is the property the pack exists to have - a DMM user
/// and a plugin user get the same nodes, the same blocks and the same numbers -
/// and the check `dmm-pack` cannot make about itself, because it walks the
/// blocks with the tools' port of the detector and this runs the plugin's.
///
/// Before regenerating after a game update this says whether the block format
/// still holds on the new build; after it, that the regenerated pack and the
/// plugin agree. Same fixture and skip contract as the multiply check above.
#[test]
#[ignore]
fn multiply_reproduces_the_dmm_pack_edits() {
    let (Ok(table), Ok(header)) = (std::fs::read(table_path()), std::fs::read(header_path())) else {
        skipped("THE DMM PACK ORACLE");
        return;
    };
    println!("table: {} ({} bytes)", table_path().display(), table.len());
    let ranges = record_ranges(&header, table.len()).expect("the header splits the body");
    let shape = gimmick::detect_header_shape(&table).expect("the first record has one header shape");

    // A repo file, generated by `dmm-pack`. If it cannot be read or does not
    // parse, the pack is broken: a real failure, not a missing-fixture skip.
    let mut names: Vec<String> = std::fs::read_dir(PACK)
        .expect("desert-gatherer-dmm present")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(" - 2X.json"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 4, "expected four 2X modules, got {names:?}");

    let (mut records, mut blocks, mut scalars) = (0usize, 0usize, 0usize);
    let mut seen: BTreeSet<u32> = BTreeSet::new();
    for n in &names {
        let text = std::fs::read_to_string(format!("{PACK}/{n}")).expect("pack json readable");
        let family = read_pack_family(&text).unwrap_or_else(|| panic!("{n}: change fields not in the documented order"));
        let mut offsets = 0usize;
        for ((key, name), pack) in &family {
            assert!(seen.insert(*key), "{n}: record {key} is in two modules");
            let span = ranges.get(key).unwrap_or_else(|| panic!("{n}: {name} ({key}) is not in the table"));
            let rec = &table[span.start..span.end];
            let h = gimmick::parse_header_as(rec, shape).unwrap_or_else(|| panic!("{n}: {name}: no header"));
            assert_eq!((h.key, span.name.as_str()), (*key, name.as_str()), "{n}: the pack names the record at its key");
            // Where the `u32` key sits in the record: first on `KeyFirst` and
            // `KeyOnly`, after the length-prefixed name on `NameFirst`.
            let key_off = match shape {
                gimmick::HeaderShape::KeyFirst | gimmick::HeaderShape::KeyOnly => 0,
                gimmick::HeaderShape::NameFirst => 4 + h.name.len(),
            };
            let got: BTreeMap<usize, (u64, u64)> = gimmick::multiply(rec, 2)
                .iter()
                .map(|e| (e.offset - key_off, (e.old, e.new)))
                .collect();
            if got != *pack {
                let (g, p): (BTreeSet<_>, BTreeSet<_>) = (got.iter().collect(), pack.iter().collect());
                panic!(
                    "{n}: record {key} {name:?}: the pack has {:?} that multiply does not, multiply has {:?} that the pack does not",
                    p.difference(&g).collect::<Vec<_>>(),
                    g.difference(&p).collect::<Vec<_>>()
                );
            }
            offsets += pack.len();
        }
        println!("{n:<22} {:>3} records, {:>4} blocks, {:>4} u64 offsets: exact match", family.len(), offsets / 2, offsets);
        records += family.len();
        scalars += offsets;
        blocks += offsets / 2;
    }
    println!("total: {records} records, {blocks} blocks, {scalars} u64 offsets");
    // Pack 1.12 covers every row except the plugin's three Money records.
    assert_eq!((records, blocks, scalars), (297, 609, 1218));
}

/// Where the item id is, against the table itself.
///
/// `ITEM_AT` and `ITEM_TAIL_AT` were 4 too high until 2026-09-12 - `+5` and
/// `+64`, the two zero pads - so `OutputBlock::item` read 0 for every block in
/// the game, `desert_harvest::gatherer::remember` stored 0, and `hook::reapply`'s
/// "is this the block I remembered" cross-check could never match. `multiply`
/// writes only min/max and so was never affected, which is why the multiply
/// oracle passed throughout and nothing else noticed.
///
/// Nothing synthetic can catch that class of mistake: the unit tests built their
/// blocks with the same wrong offsets the code read them at. This is the test
/// that needs the real bytes, and it asserts two things - `peony_01`'s first
/// block reads back the item id `docs/reference-internals.md` section 13.1
/// records for it, and no block anywhere in the body has an item id of 0, which
/// is what every single one of them had before the fix.
///
/// Same fixture and the same skip contract as the multiply check above: the
/// table's absence is a hole in coverage and says so, not a failure.
#[test]
#[ignore]
fn output_blocks_read_the_item_id_the_table_actually_carries() {
    let (Ok(table), Ok(header)) = (std::fs::read(table_path()), std::fs::read(header_path())) else {
        skipped("THE ITEM-OFFSET CHECK (`gimmick::ITEM_AT` / `ITEM_TAIL_AT` against real bytes)");
        return;
    };
    println!("table: {} bytes", table.len());

    // Cut one record out by the header; since 26949954 its name is only in
    // the header, so locating it by content is no longer possible.
    let ranges = record_ranges(&header, table.len()).expect("the header splits the body");
    let span = ranges.get(&17_020_006).expect("peony_01's key");
    assert_eq!(span.name, "peony_01");
    let start = span.start;
    let slice = table.get(span.start..span.end).expect("record slice");
    let first = *gimmick::output_blocks(slice).first().expect("peony_01 has output blocks");
    println!(
        "peony_01 at {start}: first block +{} item {} min {} max {}",
        first.offset, first.item, first.min, first.max
    );
    // Section 13.1 learned 757006 from the game itself, through the pickup
    // event - an origin entirely outside this table - so it is a real oracle and
    // not a second reading of the same bytes.
    assert_eq!(first.item, 757_006, "peony_01's first output block is Peony");
    assert_eq!((first.min, first.max), (4, 7), "and its vanilla yield is 4..=7");

    // The whole body, which is the part no synthetic block can stand in for: on
    // the old constants every one of these would have been 0.
    let all = gimmick::output_blocks(&table);
    let lists = gimmick::output_lists(&table).len();
    println!("whole body: {lists} output lists, {} blocks", all.len());
    // 26949954, with variable-length blocks; 581/904 on 26636972 with the
    // 69-byte block, 573/896 on 25246367's clean body.
    assert_eq!((lists, all.len()), (BODY_LISTS, BODY_BLOCKS));
    let zero = all.iter().filter(|b| b.item == 0).count();
    assert_eq!(zero, 0, "{zero} of {} blocks have item id 0", all.len());
    // The two copies agree and the two pads are zero, which is the layout claim
    // the constants encode, stated over every block rather than over one.
    let mut lens: BTreeMap<usize, usize> = BTreeMap::new();
    for b in &all {
        let tail = b.min_at - gimmick::TAIL_MIN_AT;
        let head = u32_at(&table, b.offset + gimmick::ITEM_AT).expect("item id in the table");
        let echo = u32_at(&table, tail + gimmick::TAIL_ITEM_AT).expect("item echo");
        assert_eq!((head, echo), (b.item, b.item), "block at {}", b.offset);
        assert_eq!(u32_at(&table, b.offset + gimmick::PAD_AT), Some(0), "pad at {}", b.offset);
        assert_eq!(u32_at(&table, tail + gimmick::TAIL_PAD_AT), Some(0), "tail pad at {}", b.offset);
        assert_eq!(table.get(tail + gimmick::TAIL_ENCHANT_AT..tail + gimmick::TAIL_ENCHANT_AT + 2), Some(&[0xFF, 0xFF][..]));
        *lens.entry(tail + gimmick::BLOCK_TAIL - b.offset).or_default() += 1;
    }
    println!("block lengths: {lens:?}");
    assert_eq!(lens.keys().next().copied(), Some(gimmick::BLOCK_MIN));
    println!("all {} blocks: item at +1 == item in the tail != 0, both pads zero, FF FF", all.len());
}

/// The installed build's table body is a `KeyOnly` table: its first record
/// validates as that shape and no other, and every one of the 14222 records
/// the header cuts out of it opens `u32 key, u32 index, 0x00, u32 path_len,
/// path, u8 flag` with the header's key and its own index. On 26361232
/// through 26636972 the same body was `NameFirst` (the name in the record),
/// on 25477059 and before `KeyFirst`; the rule for which shape a table uses is
/// what the gatherer latches in game.
///
/// Same skip contract as the multiply check: no table, no proof, and it says so.
#[test]
#[ignore]
fn the_table_body_is_key_only_with_one_header_per_record() {
    let (Ok(table), Ok(header)) = (std::fs::read(table_path()), std::fs::read(header_path())) else {
        skipped("THE HEADER-SHAPE CHECK");
        return;
    };
    let shape = gimmick::detect_header_shape(&table);
    println!("table: {} bytes, first record {shape:?}", table.len());
    assert_eq!(shape, Some(gimmick::HeaderShape::KeyOnly));
    let ranges = record_ranges(&header, table.len()).expect("the header splits the body");
    assert_eq!(ranges.len(), 14222);
    let mut flags: BTreeMap<u8, usize> = BTreeMap::new();
    let mut odd: Vec<String> = Vec::new();
    for (&key, span) in &ranges {
        let rec = &table[span.start..span.end];
        let h = gimmick::parse_header_as(rec, gimmick::HeaderShape::KeyOnly)
            .unwrap_or_else(|| panic!("record {} ({key} {}): no KeyOnly header", span.index, span.name));
        assert_eq!(h.key, key, "{}", span.name);
        assert_eq!(u32_at(rec, 4), Some(span.index as u32), "{}: the record's own index", span.name);
        assert_eq!(gimmick::detect_header_shape(rec), Some(gimmick::HeaderShape::KeyOnly), "{}", span.name);
        *flags.entry(rec[h.body - 1]).or_default() += 1;
        if let Some(p) = h.path.as_deref().filter(|p| !p.starts_with("/object")) {
            odd.push(p.to_string());
        }
    }
    println!("KeyOnly headers: {}, flags {flags:?}, non-/object paths {odd:?}", ranges.len());
    let first = ranges.values().find(|s| s.index == 0).expect("record 0");
    println!("record 0: {} at {}", first.name, first.start);
    let well = ranges.get(&1001081).expect("the well");
    println!("the well: {} at 0x{:X}", well.name, well.start);
    assert_eq!(well.name, "gimmick_well_0001_parts01");
    assert_eq!(flags.values().sum::<usize>(), 14222);
}

/// The output lists and blocks `gimmick::output_lists` finds in the whole
/// 26949954 body.
const BODY_LISTS: usize = 581;
const BODY_BLOCKS: usize = 904;

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)?.try_into().ok().map(u32::from_le_bytes)
}

// ---------------------------------------------------------------------------
// The accessor census and the tables resolved through it.
//
// These four touch `desert_core::gimmick` and nothing else - two of the
// tables they name are `desert-dispatch`'s, none of them is the looter's - so
// they live here rather than in `crates/desert-harvest/tests/game_exe.rs`, where they
// were first written. `just test-game` runs both files.
// ---------------------------------------------------------------------------

/// The two tables that are reachable only through the **indirect** accessor
/// encoding (`mov r8,[rip+cell]`, the cell holding the name's VA), resolved by
/// `gimmick::resolve_manager_slot_based`. `FactionNode` is the one
/// `desert-dispatch` walks. RVAs on build 27311695 (`0x73F3BF8` and `0x73F2230`
/// on 26949954, `0x7248518` and `0x72463D0`
/// on 26636972, `0x71C3B58` and
/// `0x71C10E0` on 26480954, `0x71C1938` and `0x71BEED0` on 26423880,
/// `0x71BA698` and `0x71B7C30` on 26356046 and 26361232, `0x71B96E8` and
/// `0x71B6C80` on 26345091); on 25477059 they were `0x6D6BE70` and
/// `0x6D69AF0`, and on 25246367 `0x6C30308` and `0x6C2E330`, the values the
/// offline census in `docs/findings/2026-09-10-dispatch.md` records.
const PTR_TEMPLATE_SLOTS: &[(&[u8], usize)] =
    &[(gimmick::FACTION_NODE_TABLE, FACTION_NODE_SLOT), (b"Skill", SKILL_SLOT)];
const FACTION_NODE_SLOT: usize = 0x70A9388;
const SKILL_SLOT: usize = 0x70A7108;

#[test]
#[ignore]
fn indirect_template_tables_resolve_uniquely() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let h = pe::parse(&file).expect("PE32+ headers");
    let img = pe::file_to_image(&file).expect("image layout");
    let base = h.image_base as usize;

    for (table, want) in PTR_TEMPLATE_SLOTS {
        let name = String::from_utf8_lossy(table);
        match gimmick::resolve_manager_slot_based(&img, base, table) {
            Ok(slot) => {
                println!("{name:<12} manager slot = +0x{slot:X}");
                assert_eq!(slot, *want, "{name}");
            }
            Err(e) => panic!("{name}: {e}"),
        }
        // These two are exactly the ones the base-less resolver cannot see; if
        // that ever changes, the second encoding stopped being needed.
        assert!(
            gimmick::resolve_manager_slot(&img, table).is_err(),
            "{name} is reachable through the lea encoding after all"
        );
    }

    // And the based resolver is a superset: every table the base-less one
    // finds, it finds too, with the same answer.
    for table in [gimmick::GIMMICK_TABLE, gimmick::ITEM_TABLE] {
        assert_eq!(
            gimmick::resolve_manager_slot_based(&img, base, table),
            gimmick::resolve_manager_slot(&img, table),
            "{}",
            String::from_utf8_lossy(table)
        );
    }
}

/// The getter's prologue and bounds check, `mov [rsp+8],rbx; mov
/// [rsp+0x18],rbp; mov [rsp+0x20],rsi; push rdi; sub rsp,0x30; mov ebp,edx;
/// mov rsi,rcx; cmp edx,[rcx+0x20]`, counted exe-wide: every hit is a getter.
/// Spelled out again here, without the wildcards `gimmick::GETTER_PATTERN`
/// carries, so this test is an oracle for the scan rather than a mirror of it.
const GETTER: &str = "48 89 5C 24 08 48 89 6C 24 18 48 89 74 24 20 57 48 83 EC 30 8B EA 48 8B F1 3B 51 20";

/// The caller pair the slot vote counts, `mov rcx,[rip+slot]; call rel32`,
/// counted exe-wide (27311695).
const CALLERS: usize = 25_507;

/// The lazy accessor head in both encodings the compiler emits on 27311695,
/// with the copy count each has exe-wide, and the 26636972 forms, which are
/// gone. Spelled out again for the same reason.
///
/// `lea r8,[rip+name]` names the table directly and `mov r8,[rip+cell]`
/// through a pointer cell holding the name's VA. The head stops at `mov
/// rdx,[r14+0x10]`; the tail after it is `lea rcx,[rbp+0x50]` on every copy.
const ACCESSOR_ENCODINGS: &[(&str, &str, usize)] = &[
    ("lea r8", "4D 8B 09 4C 8D 05 ?? ?? ?? ?? 49 8B 56 10 48 8D 4D 50 E8", 123),
    ("mov r8", "4D 8B 09 4C 8B 05 ?? ?? ?? ?? 49 8B 56 10 48 8D 4D 50 E8", 18),
    ("26636972 lea r8", "45 33 C9 4C 8D 05 ?? ?? ?? ?? 48 8B 51 08 48 8D 4D 40 E8", 0),
    ("26636972 mov r8", "45 33 C9 4C 8B 05 ?? ?? ?? ?? 48 8B 51 08 48 8D 4D 40 E8", 0),
];

/// The whole-table accessor shape, which has no getter and which the scan
/// never reaches: `mov rdx,[r+0x10]` including r14 on 27311695 and the
/// tail `lea rcx,[rbp+0x67]`. Counted so a change in it is seen.
const EAGER_ACCESSORS: (&str, usize) = ("4D 8B 09 4C ?? 05 ?? ?? ?? ?? ?? 8B ?? 10 48 8D 4D 67 E8", 142);

/// The number of lazy accessor functions, one per table read through a
/// getter, each passing a different name: 141 on 27311695, 139 on 26949954 (151 on 26636972,
/// 154 on 26345091 through 26480954, 149 through 25477059, when they were not
/// functions of their own).
const ACCESSOR_COPIES: usize = 141;

/// Accessors whose loader call `AccessorSites::census` does not resolve on
/// 26949954, and why: the call is there, but it lands on a `jmp` thunk rather
/// than on a function opening with `LOADER_PREFIX`. Neither is a table this
/// workspace reads. Sorted by name. (`AutoSpawnFilterInfo` and `KeyMap` from
/// 26361232 through 26636972.)
const NO_LOADER: &[(&str, &str)] = &[
    ("AutoSpawnFilterInfo", "does not open with LOADER_PREFIX"),
    ("KeyMap", "does not open with LOADER_PREFIX"),
];

/// The six slots under the two-vote threshold on 27311695, sorted by name.
/// KeyMap and sheetmusicinfo have no vote. The other four have one each.
const NO_SLOT: &[&str] = &["DyeingColorPalleteInfo", "GameBalanceGroup", "KeyMap", "ValidScheduleAction", "materialrelationinfo", "sheetmusicinfo"];

/// Names the accessors pass that `crates/tools/static-info-names.txt` (as
/// extracted on 25116796) does not list, even allowing for its `<name>Info`
/// class names and its case: the tables new since 26345091, and `KeyMap`,
/// whose registry name is `KeyMapSettingListInfo`.
const UNLISTED_NAMES: &[&str] = &[
    "GameBalanceGroup",
    "HousingObjectGroupInfo",
    "KeyMap",
    "ManagementNeedsSynergyInfo",
    "NpcNameInfo",
    "gamebalanceinfo",
    "managementbuffinfo",
    "statchangeInfo",
];

/// `(table, manager slot RVA, record loader RVA)` for every table the workspace
/// resolves by name, both encodings and then some.
///
/// Slots and loaders both moved on 27311695. On 26636972 the rows read, in this order,
/// `(0x7246398, 0x3DC7F0)`, `(0x7246370, 0x3DB670)`, `(0x7248518, 0x4FFB90)`,
/// `(0x72463D0, 0x3DCAA0)`, `(0x724AD60, 0x57D0E0)`, `(0x724E130, 0x76B6C0)`,
/// `(0x72463C8, 0x3DBEB0)`, `(0x7246310, 0x3DB930)`; on 26480954 the first
/// seven `(0x71C10A8, 0x3D9280)`, `(0x71C1080, 0x3D8190)`, `(0x71C3B58,
/// 0x4D5DA0)`, `(0x71C10E0, 0x3D9540)`, `(0x71C6110, 0x552150)`, `(0x71C9500,
/// 0x73EDB0)`, `(0x71C10D8, 0x3D89D0)`; on 26423880 `(0x71BEE98, 0x3D8FA0)`,
/// `(0x71BEE70, 0x3D7EB0)`, `(0x71C1938, 0x4D5740)`, `(0x71BEED0, 0x3D9260)`,
/// `(0x71C3EF8, 0x551AF0)`, `(0x71C72F8, 0x73E750)`, `(0x71BEEC8, 0x3D86F0)`; on
/// 26361232, the same as 26356046, `(0x71B7BF8, 0x3D89A0)`, `(0x71B7BD0,
/// 0x3D78B0)`, `(0x71BA698, 0x4D4ED0)`, `(0x71B7C30, 0x3D8C60)`, `(0x71BCC70,
/// 0x5511D0)`, `(0x71C0040, 0x73DE10)`, `(0x71B7C28, 0x3D80F0)`. On 25477059
/// they read `(0x6D69AC8, 0x38BA40)`, `(0x6D69AA8, 0x38AE70)`, `(0x6D6BE70,
/// 0x433880)`, `(0x6D69AF0, 0x38CF30)`, `(0x6D6E428, 0x4A6760)`, `(0x6D71E60,
/// 0x671370)`, `(0x6D69AE8, 0x584C70)`.
const TABLES: &[(&[u8], usize, usize)] = &[
    (gimmick::GIMMICK_TABLE, GIMMICK_INFO_SLOT_RVA, LOADER_RVA),
    (gimmick::ITEM_TABLE, ITEM_INFO_SLOT_RVA, 0x3ED850),
    (gimmick::FACTION_NODE_TABLE, FACTION_NODE_SLOT, 0x545f90),
    (b"Skill", SKILL_SLOT, 0x3EE2E0),
    (gimmick::DROPSET_TABLE, DROPSET_SLOT, 0x5C5410),
    (gimmick::BUFF_TABLE, 0x70AFD78, 0x7C01D0),
    (gimmick::STATUS_TABLE, STATUS_SLOT, 0x3EDCD0),
    (gimmick::CHARACTER_TABLE, CHARACTER_SLOT, 0x3ED9D0),
];
const DROPSET_SLOT: usize = 0x70ABBF8;
const CHARACTER_SLOT: usize = 0x70A7050;
const STATUS_SLOT: usize = 0x70A7100;

/// The `gimmickinfo` chain on 27311695: its getter, its accessor function,
/// its head (the `mov r9,[r9]`), the votes its slot got, and the distance
/// from the head to the loader call's `E8`. On 26636972 the getter loaded the
/// slot itself at `0x3DAC78` and the accessor was `0x3E0CC0` with its head at
/// `0x3E0CF1`, the `E8` 0x9B past it; on 26480954 there was no getter, the
/// head was inline at `0x3DE288`, the slot load `0x3DE255` before it, and the
/// `E8` 0x9C past the head.
const GIMMICK_GETTER: usize = 0x3F1730;
const GIMMICK_FUNC: usize = 0x3F3B00;
const GIMMICK_HEAD: usize = 0x3F3B9E;
const GIMMICK_VOTES: usize = 1278;
const GIMMICK_LOADER_E8_FROM_HEAD: usize = 0x3F3C46 - 0x3F3B9E;

/// What the `gimmickinfo` accessor fills into the stream before its loader
/// call, as `gimmick::parse_stream_fill` reads it: buffer `+0x20`, size
/// `+0x28`, cursor `+0x2c`, since 26361232, and on 26949954 a cursor stored
/// from a zeroed register (one-record stream). Through 26636972 the cursor
/// was loaded from the entry's file offset; through 25477059 the offsets were
/// `(0x10, 0x18, 0x1c)` (`StreamLayout::OLD`).
const STREAM_FILL: gimmick::StreamFill =
    gimmick::StreamFill { layout: gimmick::StreamLayout::NEW, cursor: gimmick::CursorFill::Register };
const STREAM_LAYOUT: gimmick::StreamLayout = gimmick::StreamLayout::NEW;

fn c_str(img: &[u8], rva: usize) -> Option<&[u8]> {
    let rest = img.get(rva..)?;
    rest.get(..rest.iter().position(|&b| b == 0)?)
}

const NAMES_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/tools/static-info-names.txt");

fn listed_names(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore]
fn accessor_census_covers_every_static_info_type() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let img = pe::file_to_image(&file).expect("image layout");
    let base = pe::parse(&file).expect("PE32+ headers").image_base as usize;

    // The oracle: the getters, the callers and the heads counted with plain
    // patterns, and every head's tail checked by the pattern itself.
    let getters = Pattern::parse(GETTER).expect("getter pattern").find_all(&img, 4096);
    println!("getters              = {:3}", getters.len());
    assert_eq!(getters.len(), gimmick::CENSUS_GETTERS);
    let callers = Pattern::parse(gimmick::CALL_PATTERN).expect("caller pattern").find_all(&img, 1 << 20);
    println!("callers              = {:5}", callers.len());
    assert_eq!(callers.len(), CALLERS);
    assert_eq!(callers.len(), gimmick::CENSUS_CALLS);
    let mut total = 0usize;
    let mut want_counts = [0usize; 2];
    for (i, (label, text, want)) in ACCESSOR_ENCODINGS.iter().enumerate() {
        let hits = Pattern::parse(text).expect("accessor pattern").find_all(&img, 4096);
        println!("{label:<20} = {:3} copies", hits.len());
        assert_eq!(hits.len(), *want, "{label}");
        if let Some(c) = want_counts.get_mut(i) {
            *c = *want;
        }
        total += hits.len();
    }
    assert_eq!(total, ACCESSOR_COPIES, "the census no longer covers every lazy table");
    assert_eq!(want_counts, gimmick::CENSUS_SITES);
    let eager = Pattern::parse(EAGER_ACCESSORS.0).expect("eager pattern").find_all(&img, 4096).len();
    println!("whole-table accessors = {eager}");
    assert_eq!(eager, EAGER_ACCESSORS.1);

    // The module's scan agrees, recognises every tail and follows every getter.
    let sites = gimmick::AccessorSites::scan(&img, Some(base)).expect("patterns parse");
    assert_eq!(sites.counts(), want_counts);
    assert_eq!(sites.getters().len(), gimmick::CENSUS_GETTERS);
    assert_eq!(sites.call_hits(), CALLERS);
    assert_eq!(sites.orphans(), &[] as &[usize], "getters that reach no accessor head");
    assert_eq!(sites.rejected(), &[] as &[usize], "heads with an unknown tail");
    let census = sites.census(&img).expect("same image");
    assert_eq!(census.len(), ACCESSOR_COPIES);

    let mut tails: BTreeMap<String, usize> = BTreeMap::new();
    let mut head_off: BTreeMap<usize, usize> = BTreeMap::new();
    let mut per_accessor: BTreeMap<usize, usize> = BTreeMap::new();
    let mut shapes: BTreeMap<String, usize> = BTreeMap::new();
    let mut call_dist: BTreeMap<usize, usize> = BTreeMap::new();
    let mut no_loader: Vec<(String, String)> = Vec::new();
    let mut no_slot: Vec<String> = Vec::new();
    let mut votes: BTreeMap<usize, usize> = BTreeMap::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut streams: BTreeMap<String, usize> = BTreeMap::new();
    let mut no_stream: Vec<String> = Vec::new();
    let mut prologues: BTreeMap<String, usize> = BTreeMap::new();
    let mut found: BTreeMap<String, (Option<usize>, usize)> = BTreeMap::new();
    let mut layouts: BTreeMap<String, usize> = BTreeMap::new();
    let mut not_manager: Vec<String> = Vec::new();
    for r in &census {
        *tails.entry(format!("{:?}", r.site.tail)).or_default() += 1;
        *head_off.entry(r.site.at - r.site.func).or_default() += 1;
        *per_accessor.entry(r.getters).or_default() += 1;
        let name = String::from_utf8_lossy(
            c_str(&img, r.name_rva.expect("every name readable with a base")).expect("NUL"),
        )
        .into_owned();
        assert!(names.insert(name.clone()), "{name} passed by two accessors");
        *layouts.entry(format!("{:?}", r.entries)).or_default() += 1;
        if r.entries != Some(gimmick::EntryLayout::MANAGER) {
            not_manager.push(name.clone());
        }
        let bucket = match r.votes {
            0 => 0,
            1 => 1,
            2..=9 => 2,
            10..=99 => 10,
            100..=999 => 100,
            _ => 1000,
        };
        *votes.entry(bucket).or_default() += 1;

        let slot = match &r.slot {
            Ok((getter, slot)) => {
                // `cmp edx,[rcx+0x20]` at the end of every getter's prologue.
                assert_eq!(img.get(getter + 25..getter + 28), Some(&[0x3B, 0x51, 0x20][..]), "{name}: cmp");
                Some(*slot)
            }
            Err(e) => {
                no_slot.push(format!("{name} ({e})"));
                None
            }
        };

        match &r.loader {
            Ok((b, call, target)) => {
                *shapes.entry(format!("{:?}/{}", call.index, call.r9_disp)).or_default() += 1;
                *call_dist.entry(b - r.site.call_at).or_default() += 1;
                assert_eq!(
                    img.get(*target..*target + gimmick::LOADER_PREFIX.len()),
                    Some(&gimmick::LOADER_PREFIX[..]),
                    "{name}: loader prefix"
                );
                let p = img.get(*target..*target + LOADER_STOLEN).expect("prologue in image");
                *prologues.entry(hex(p)).or_default() += 1;
                found.insert(name.clone(), (slot, *target));
            }
            Err(e) => no_loader.push((name.clone(), e.clone())),
        }

        match r.stream {
            Some(f) => {
                *streams
                    .entry(format!("{:X}/{:X}/{:X} {:?}", f.layout.buf, f.layout.size, f.layout.cursor, f.cursor))
                    .or_default() += 1
            }
            None => no_stream.push(name.clone()),
        }

        if name == "gimmickinfo" {
            assert_eq!(r.stream, Some(STREAM_FILL), "gimmickinfo's stream fill");
            assert_eq!(r.site.func, GIMMICK_FUNC);
            assert_eq!(r.site.at, GIMMICK_HEAD);
            assert_eq!(r.slot.as_ref().map(|s| s.0), Ok(GIMMICK_GETTER));
            assert_eq!(r.votes, GIMMICK_VOTES);
            let (b, call, target) = r.loader.clone().expect("gimmickinfo loader call");
            assert_eq!(b + call.call_at - r.site.at, GIMMICK_LOADER_E8_FROM_HEAD);
            assert_eq!(target, LOADER_RVA);
        }
    }
    println!("tails             = {tails:?}");
    println!("head offset       = {head_off:X?}");
    println!("getters/accessor  = {per_accessor:?}");
    println!("slot votes        = {votes:?} (bucket: 0, 1, 2-9, 10-99, 100-999, 1000+)");
    println!("no settled slot   = {no_slot:?}");
    println!("loader-call shape = {shapes:?}");
    println!("call distance     = {call_dist:X?}");
    println!("loader prologues  = {prologues:#?}");
    println!("no loader         = {no_loader:?}");
    not_manager.sort();
    println!("entry layouts     = {layouts:?} (not 48/+0x20: {not_manager:?})");
    println!("readable slots    = {}", sites.readable_slots().len());
    no_stream.sort();
    println!("stream fill       = {streams:?} (no fill parsed: {no_stream:?})");
    for t in ["gimmickinfo", "iteminfo", "FactionNode", "Skill", "dropsetinfo", "buffinfo", "statusinfo", "characterinfo"] {
        println!("{t:<14} slot/loader = {:X?}", found.get(t));
    }
    // 140 getters index 48-byte entries at +0x18 with the object at +0x20;
    // one, AIEventTableInfo's, 56-byte entries with the object at +0x28. That
    // is the slot `desert_core::manager` must never be handed.
    assert_eq!(not_manager, ["AIEventTableInfo"]);
    assert_eq!(
        sites.getters().iter().filter(|g| g.entries == Some(gimmick::EntryLayout { entries: 0x18, stride: 0x38, object: 0x28 })).count(),
        1
    );
    no_slot.sort();
    let no_slot_names: Vec<&str> = no_slot.iter().map(|s| s.split(' ').next().unwrap_or("")).collect();
    assert_eq!(no_slot_names, NO_SLOT);
    assert_eq!(sites.readable_slots().len(), ACCESSOR_COPIES - not_manager.len() - NO_SLOT.len());

    assert_eq!(tails, BTreeMap::from([("RbpDisp8(80)".to_owned(), ACCESSOR_COPIES)]));
    assert_eq!(per_accessor, BTreeMap::from([(1, ACCESSOR_COPIES)]));
    // The widest observed offsets are what the windows are set from.
    let widest_head = *head_off.keys().next_back().expect("heads");
    assert!(widest_head < gimmick::HEAD_WINDOW);
    let widest = *call_dist.keys().next_back().expect("some loader calls");
    assert!(widest < gimmick::B_WINDOW, "widest 0x{widest:X} vs B_WINDOW");
    assert_eq!(widest, 0x95);
    assert_eq!(shapes.values().sum::<usize>(), ACCESSOR_COPIES - NO_LOADER.len());
    // `gimmickinfo` is one of the four loaders whose 12 bytes are the stolen
    // prologue.
    assert_eq!(prologues.get(&hex(&LOADER_PROLOGUE)), Some(&4));
    assert_eq!(prologues.values().sum::<usize>(), ACCESSOR_COPIES - NO_LOADER.len());
    // Every site with a resolved loader call fills a one-record stream the
    // same way; the two without one are the only two whose fill is not read.
    assert_eq!(
        streams,
        BTreeMap::from([("20/28/2C Register".to_owned(), ACCESSOR_COPIES - NO_LOADER.len())])
    );
    assert_eq!(no_stream, NO_LOADER.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>());
    no_loader.sort();
    assert_eq!(no_loader.len(), NO_LOADER.len(), "{no_loader:?}");
    for ((got_name, got_err), (want_name, want_err)) in no_loader.iter().zip(NO_LOADER) {
        assert_eq!(got_name, want_name);
        assert!(got_err.contains(want_err), "{got_name}: {got_err}");
    }

    // Every name passed is one the registry list carries, as a class name or
    // a lowercase table name, except the tables added since it was extracted.
    let text = std::fs::read_to_string(NAMES_FILE).expect("crates/tools/static-info-names.txt readable");
    let listed: BTreeSet<String> = listed_names(&text).iter().map(|n| n.to_lowercase()).collect();
    let unlisted: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| {
            !listed.contains(&n.to_lowercase()) && !listed.contains(&format!("{n}info").to_lowercase())
        })
        .collect();
    println!("unlisted names    = {unlisted:?}");
    // A subset, not an equality: `crates/tools/static-info-names.txt` is maintained
    // separately and may gain these names, but no name outside this list may
    // turn up unlisted without someone looking at it.
    for n in &unlisted {
        assert!(UNLISTED_NAMES.contains(n), "{n} is passed by an accessor and not in the names list");
    }
}

#[test]
#[ignore]
fn every_named_table_resolves_to_its_documented_slot_and_loader() {
    let file = std::fs::read(game_exe()).expect("game exe present");
    let h = pe::parse(&file).expect("PE32+ headers");
    let img = pe::file_to_image(&file).expect("image layout");
    let base = h.image_base as usize;

    // Each of these names occurs exactly once as a NUL-delimited literal, which
    // is what lets an accessor be identified by the name it passes at all. The
    // reward table is here because it was the first one resolved this way; the
    // buff and stat tables because the census in `desert-dispatch` now is.
    // NUL on both sides: since 26345091 `"buffinfo\0"` is also the tail of
    // `"managementbuffinfo\0"`, which is a different literal.
    for want in [&b"\0dropsetinfo\0"[..], b"\0buffinfo\0", b"\0statusinfo\0"] {
        let once = img.windows(want.len()).filter(|w| *w == want).count();
        assert_eq!(once, 1, "{:?} is no longer a unique string", String::from_utf8_lossy(want));
    }

    for (table, slot, loader) in TABLES {
        let name = String::from_utf8_lossy(table);
        let got = gimmick::resolve_manager_slot_based(&img, base, table);
        println!("{name:<14} slot = {got:X?}  loader = {:X?}", gimmick::resolve_record_loader_for(&img, base, table).map(|l| l - base));
        assert_eq!(got, Ok(*slot), "{name} manager slot");
        assert_eq!(
            gimmick::resolve_record_loader_for(&img, base, table),
            Ok(base + *loader),
            "{name} record loader"
        );
        // Whatever it resolved to is a loader.
        assert_eq!(
            img.get(*loader..*loader + gimmick::LOADER_PREFIX.len()),
            Some(&gimmick::LOADER_PREFIX[..]),
            "{name} loader prefix"
        );
    }

    // The gatherer's table-less entry point, and the stolen prologue it checks.
    assert_eq!(gimmick::resolve_record_loader(&img, base), Ok(base + LOADER_RVA));
    assert_eq!(img.get(LOADER_RVA..LOADER_RVA + LOADER_STOLEN), Some(&LOADER_PROLOGUE[..]));
    // And the slots the looter resolves without an image base.
    assert_eq!(
        gimmick::resolve_manager_slot(&img, gimmick::GIMMICK_TABLE),
        Ok(GIMMICK_INFO_SLOT_RVA)
    );
    assert_eq!(gimmick::resolve_manager_slot(&img, gimmick::ITEM_TABLE), Ok(ITEM_INFO_SLOT_RVA));
    assert_eq!(gimmick::resolve_manager_slot(&img, gimmick::DROPSET_TABLE), Ok(DROPSET_SLOT));
    assert_eq!(gimmick::resolve_manager_slot(&img, gimmick::CHARACTER_TABLE), Ok(CHARACTER_SLOT));
}

#[test]
#[ignore]
fn full_bag_limits_match_every_gather_output() {
    let read = |name| std::fs::read(tables_dir().join(name)).ok();
    let (Some(items), Some(index), Some(table), Some(header)) = (
        read("iteminfo.staticinfobody"), read("iteminfo.staticinfoheader"),
        read("gimmickinfo.staticinfobody"), read("gimmickinfo.staticinfoheader"),
    ) else {
        skipped("THE FULL-BAG STACK LIMIT CHECK");
        return;
    };
    let records = record_ranges(&index, items.len()).unwrap();
    let ranges = record_ranges(&header, table.len()).unwrap();
    let mut seen = BTreeSet::new();
    for &(key, _, _, _) in desert_core::collect::COLLECT_RECORDS {
        let row = &ranges[&key];
        for b in gimmick::output_blocks(&table[row.start..row.end]) {
            let rec = &records[&b.item];
            let data = &items[rec.start..rec.end];
            // Key, row index, blocked flag, u16 endurance, u64 maxStackCount.
            assert_eq!(u32_at(data, 0), Some(b.item));
            let limit = u64::from_le_bytes(data[11..19].try_into().unwrap());
            assert_eq!(desert_core::inventory::stack_ceiling(b.item).map(u64::from), Some(limit), "item {}", b.item);
            seen.insert(b.item);
        }
    }
    assert_eq!(seen.len(), 109);
    assert_eq!(desert_core::inventory::stack_ceiling(0), None);
}
