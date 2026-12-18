//! `dis` against the shipped CrimsonDesert.exe.
//!
//! Ignored by default; the game is not on a CI runner. The window builder and
//! the formatter options are unit-tested offline in `src/bin/dis.rs`.
//!
//! `dis` is the one tool in this directory allowed to differ from the script it
//! replaced, because it swapped `objdump` for `iced-x86`. Operand SPELLING may
//! differ. Instruction BOUNDARIES may not, in code, and that is what these
//! check: known first bytes at known RVAs on build 26949954, and the property
//! that every line's address is the previous one plus that instruction's
//! length with nothing skipped.
//!
//! Every address here was re-derived for 26949954 by content, not by guess:
//! the functions through the byte signatures in `reference-signatures.txt`
//! (`sigscan`, converted with `retarget`), and the data through the string it
//! holds. The 25477059 value sits beside each one.

use std::path::PathBuf;
use std::process::{Command, Output};

fn exe() -> PathBuf {
    match std::env::var_os("EXE") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from("/mnt/f/SteamLibrary/steamapps/common/Crimson Desert/bin64/CrimsonDesert.exe"),
    }
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dis"))
        .args(args)
        .output()
        .expect("cannot run the dis binary")
}

fn stdout(args: &[&str]) -> String {
    let out = run(args);
    assert_eq!(out.status.code(), Some(0), "dis {args:?} failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
#[ignore = "needs the installed CrimsonDesert.exe"]
fn a_known_function_prologue_decodes_to_the_expected_lines() {
    assert!(exe().is_file(), "CrimsonDesert.exe not found at {}", exe().display());
    // `get_pos` from reference-signatures.txt, converted from its file offset
    // 0x1A64740 to an RVA (build 27471360; RVA 0x1A36070, file 0x1A35470, on
    // 26949954; RVA 0x199F370, file 0x199E770, on
    // 26636972; RVA 0x19399B0, file 0x1938DB0, on
    // 26480954; RVA 0x1938D70, file 0x1938170, on
    // 26423880; RVA 0x19375C0, file 0x19369C0, on 26361232; RVA 0x1937610, file 0x1936A10, on 26356046 and 26345091; file
    // 0x17F9620, RVA 0x17FA220 on 25477059). This is also the worked example
    // of that conversion: the two numbers differ by 0xC00 here (`.impdata` this
    // build, `.srdata` on 26949954, `.reloc` on 26636972, `.text1` on 26480954, raw 0x400 at RVA
    // 0x1000) and by something else in every other section.
    let s = stdout(&["1a65340", "1a65420"]);
    let lines: Vec<&str> = s.lines().collect();
    assert_eq!(lines[0], "+1a65340 push rbx");
    assert_eq!(lines[1], "+1a65342 sub rsp,0x50");
    assert_eq!(lines[2], "+1a65346 mov rax,QWORD PTR [rcx+0x68]");
    assert_eq!(lines[3], "+1a6534a mov rcx,QWORD PTR [rax+0x1a0]");
    assert_eq!(lines[4], "+1a65351 mov rax,QWORD PTR [rcx]");
    // The signature comment says this one walks [rcx+0x68] -> [+0x1A0] ->
    // vtbl+0x140; the call through the vtable is the last of those.
    assert!(s.contains("call QWORD PTR [rax+0x140]"), "{s}");
}

#[test]
#[ignore = "needs the installed CrimsonDesert.exe"]
fn every_address_is_covered_exactly_once_with_no_gap_and_no_overlap() {
    // The property that would catch a decoder losing sync: the addresses are
    // strictly increasing, start at the requested RVA, and the last one is
    // inside the range. A gap means bytes were skipped; a repeat means the
    // window was rebuilt mid-run.
    //
    // Function entries on 27471360, the same four `xrefs_cli.rs` pins; on
    // 26949954 they were 1a36070, 16e81b0, 2c94eb0 and 3d385d0, on
    // 26636972 they were 199f370, 165d9c0, 2b64120 and 3bd3fa0, on
    // 26480954 19399b0, 161ccb0, 2afffb0 and 3b5a4a0, on
    // 26423880 1938d70, 161c490, 2aff360 and 3b596f0, on
    // 26361232 19375c0, 161af80, 2af9c90 and 3b53c90, on 26356046
    // 1937610, 161afd0, 2af9ce0 and 3b53d60, on 25477059 17fa220, 1439060,
    // 2affbf0 and 387bda0.
    for (start, end) in [
        ("1a65340", "1a65420"), // get_pos
        ("1715d60", "1715e20"), // alloc_event
        ("2cb5090", "2cb5170"), // a function nothing references
        ("3d65ed0", "3d65fb0"), // area_sweep
    ] {
        let s = stdout(&[start, end]);
        let addrs: Vec<u64> = s
            .lines()
            .map(|l| u64::from_str_radix(l.split(' ').next().unwrap().trim_start_matches('+'), 16).unwrap())
            .collect();
        let (lo, hi) = (u64::from_str_radix(start, 16).unwrap(), u64::from_str_radix(end, 16).unwrap());
        assert_eq!(addrs.first(), Some(&lo), "{start}..{end} does not start at the start");
        assert!(addrs.windows(2).all(|w| w[0] < w[1]), "{start}..{end} addresses are not increasing");
        assert!(*addrs.last().unwrap() < hi, "{start}..{end} ran past the end address");
        // No instruction is longer than 15 bytes, so no step may be either.
        assert!(addrs.windows(2).all(|w| w[1] - w[0] <= 15), "{start}..{end} has an impossible step");
    }
}

#[test]
#[ignore = "needs the installed CrimsonDesert.exe"]
fn an_instruction_straddling_the_end_address_still_decodes_whole() {
    // 0x1A65342 (build 27471360; 0x1A36072 on 26949954, 0x199F372 on 26636972, 0x19399B2 on 26480954, 0x1938D72 on 26423880, 0x19375C2 on 26361232, 0x1937612 on 26356046, 0x17FA222 on 25477059) is `sub rsp,0x50`,
    // four bytes. Asking for a range that ends one byte into it must print it
    // whole, not a truncated `(bad)` - the decoder is given 15 bytes of slack
    // past the end for this. `objdump --stop-address` behaves the same way.
    let s = stdout(&["1a65342", "1a65343"]);
    assert_eq!(s, "+1a65342 sub rsp,0x50\n");
}

#[test]
#[ignore = "needs the installed CrimsonDesert.exe"]
fn rip_relative_operands_resolve_to_rvas() {
    // Only true because the decoder's IP is the RVA. If a future change
    // decoded a bare buffer from 0, every one of these would silently become
    // an offset into that buffer - still plausible-looking, still wrong.
    //
    // `get_pos`+0x3F, build 27471360. On 26949954 it was
    // `+1a360af lea rax,[0x5ed9a88]`; on 26636972
    // `+199f3af lea rax,[0x5d45b68]`; on 26480954
    // `+19399ef lea rax,[0x5cca470]`; on 26423880
    // `+1938daf lea rax,[0x5cc8500]`; on 26361232
    // `+19375ff lea rax,[0x5cc2178]`, the same target on 26356046 (0x5cc1178
    // on 26345091); on 25477059 `+17fa25f lea rax,[0x5912e60]`.
    let s = stdout(&["1a6537f", "1a65386"]);
    assert_eq!(s, "+1a6537f lea rax,[0x5ee3228]\n");
}

#[test]
#[ignore = "needs the installed CrimsonDesert.exe"]
fn no_line_is_wider_than_a_hundred_columns() {
    // A wall of prefixes in data can format to hundreds of characters. The
    // `SetAdditionalCollectDropRate` literal, which is data decoded as code:
    // RVA 0x5DAC248 on build 27471360, 0x5D6DE48 on 26949954, 0x5BDC030 on 26636972, 0x5B5FE28 on 26480954, 0x5B5DD88 on 26423880, 0x5B58050 on 26356046 and 26361232,
    // 0x57AFC28 on 25477059.
    let s = stdout(&["5dac248", "5dac288"]);
    assert!(s.lines().all(|l| l.chars().count() <= 100));
    assert!(!s.is_empty());
}

#[test]
#[ignore = "needs the installed CrimsonDesert.exe"]
fn nothing_is_written_to_a_temporary_directory() {
    // `dis.sh` cached a ~385 MB image copy in $TMPDIR and never removed it,
    // and the cache is what served a stale game build's bytes for three days.
    // This port keeps no cache; that is a behaviour, so it gets a test.
    let tmp = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dis"))
        .args(["199f370", "199f450"])
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0, "dis left something in TMPDIR");
}

#[test]
fn an_empty_or_backwards_range_is_an_error() {
    // Offline: both are rejected before the exe is opened.
    for args in [["1764500", "1764420"], ["1764420", "1764420"]] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(1), "{args:?} was accepted");
        assert!(String::from_utf8_lossy(&out.stderr).contains("empty range"));
    }
}

#[test]
fn a_non_hex_address_is_an_error() {
    let out = run(&["zzz", "1764500"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a hexadecimal RVA"));
}
