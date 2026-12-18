//! `retarget` against a synthetic PE, one case per subcommand.
//!
//! The real-exe numbers are pinned in `src/bin/retarget/expect.rs` and run
//! under `just tools-check-game`. These run everywhere: a hand-built PE32+
//! (`common/synth_pe.rs`) with a caller, a callee with a 13-byte
//! position-independent prologue, and one static-info access chain laid out
//! the way the 26949954 codegen lays it out (two callers handing a getter its
//! manager with `mov rcx,[rip+slot]; call`, the getter's 48-byte-entry lookup
//! and its call into an accessor function at `+0xCB`, the head `0x9e` into
//! that function, the `lea rcx,[rbp+0x50]` tail, the one-record stream fill
//! and the loader call 0x88 past the accessor's call, into a loader opening
//! with the 12-byte prologue), so every subcommand has something real to find
//! and every exit code can be driven both ways. On 26636972 the fixture's
//! getter loaded the slot itself, the head was 0x31 in and the loader call
//! 0x7B past; through 26480954 it was the older template: the slot load 0x33
//! before the head in the accessor's own function, the `r11` tail and the
//! rsp-relative fill.

#[path = "common/synth_pe.rs"]
mod synth_pe;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use synth_pe::{rel32, SynthPe, RDATA};

const CALLER: u32 = 0x1000;
const CALLEE: u32 = 0x1100;
/// Two `mov rcx,[rip+SLOT]; call GETTER` pairs, no function of their own.
const VOTERS: u32 = 0x1600;
const GETTER: u32 = 0x1700;
/// The getter's `E8` into the accessor function.
const GETTER_CALL: u32 = GETTER + 0xCB;
const ACCESSOR_FN: u32 = 0x1800;
const HEAD: u32 = ACCESSOR_FN + 0x9e;
const SLOT: u32 = RDATA + 0x800;
const NAME: u32 = RDATA + 0x100;
const ACCESSOR_CALL: u32 = HEAD + 18;
const LOADER_CALL: u32 = ACCESSOR_CALL + 0x88;
const LOADER: u32 = 0x1A00;
/// The `gimmickinfo` getter on 26949954 (`+0x3ead20`) up to its call to the
/// accessor, the call's rel32 zeroed; its other three calls point nowhere in
/// the fixture.
const GETTER_BYTES: &str = "48 89 5c 24 08 48 89 6c 24 18 48 89 74 24 20 57 48 83 ec 30 8b ea 48 8b f1 3b 51 20 \
    0f 83 0e 01 00 00 48 8b 49 08 e8 a5 5f 54 02 84 c0 0f 84 fd 00 00 00 48 8d 3c 6d 00 00 00 00 48 03 fd \
    48 c1 e7 04 48 03 7e 18 48 8b 46 08 80 78 18 00 0f 84 d6 00 00 00 80 78 20 00 0f 85 cc 00 00 00 80 78 \
    21 00 0f 85 c2 00 00 00 e8 23 db ff ff 48 8b d8 48 89 44 24 20 c6 44 24 28 01 b8 01 00 00 00 f0 0f c1 \
    43 08 ff c0 8b 4b 0c c1 e9 1f 84 c9 75 0f 83 f8 01 0f 94 c2 48 8b 03 48 8b cb ff 50 30 f7 43 0c 00 00 \
    00 40 74 04 f0 ff 43 0c 48 8b 03 33 d2 48 8b cb ff 50 18 90 48 83 7f 20 00 75 1a 44 0f b7 c5 48 8d 54 \
    24 48 48 8b ce e8 00 00 00 00";
/// `mov rax,[rbx]; mov [rbp-0x10],rax; mov eax,[rbx+0xc]; mov [rbp-0x8],eax;
/// mov [rbp-0x4],edi`: the tail of the stream fill the `gimmickinfo` accessor
/// emits on 26949954, ending where the loader call starts. Against the loader
/// call's `lea r9,[rbp-0x30]` that is buffer +0x20, size +0x28, cursor +0x2c,
/// the cursor a register.
const FILL: [u8; 16] = [0x48, 0x8B, 0x03, 0x48, 0x89, 0x45, 0xF0, 0x8B, 0x43, 0x0C, 0x89, 0x45, 0xF8, 0x89, 0x7D, 0xFC];
/// `mov [rsp+0x20],rbx; mov [rsp+0x10],rdx; push rbp; push rsi`: the callee's
/// 12-byte prologue (the record loader's through 26480954).
const CALLEE_PROLOGUE: [u8; 12] = [0x48, 0x89, 0x5C, 0x24, 0x20, 0x48, 0x89, 0x54, 0x24, 0x10, 0x55, 0x56];
/// `mov [rsp+0x10],rbx; mov [rsp+0x18],rbp; push rsi; push rdi`: the record
/// loader's prologue on 26949954 (`census::LOADER_PROLOGUE`).
const LOADER_PROLOGUE: [u8; 12] = [0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x6C, 0x24, 0x18, 0x56, 0x57];

fn hexv(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
}

fn image() -> SynthPe {
    let mut pe = SynthPe::default();
    // sub rsp,0x28; call CALLEE; add rsp,0x28; ret
    let mut caller = vec![0x48, 0x83, 0xEC, 0x28, 0xE8];
    caller.extend_from_slice(&rel32(CALLER + 9, CALLEE));
    caller.extend_from_slice(&[0x48, 0x83, 0xC4, 0x28, 0xC3]);
    pe.code(CALLER, &caller).function(CALLER, CALLER + 0x40);

    // The 12-byte prologue plus `push rdi` (13 bytes, all safe), then
    // `lea rax,[rip+..]` (RIP-relative: the end of the safe counts), ret.
    let mut callee = CALLEE_PROLOGUE.to_vec();
    callee.push(0x57);
    callee.extend_from_slice(&[0x48, 0x8D, 0x05]);
    callee.extend_from_slice(&rel32(CALLEE + 20, RDATA));
    callee.push(0xC3);
    pe.code(CALLEE, &callee).function(CALLEE, CALLEE + 0x40);

    // Two callers voting for SLOT.
    let mut voters = Vec::new();
    for k in 0..2u32 {
        let at = VOTERS + k * 12;
        voters.extend_from_slice(&[0x48, 0x8B, 0x0D]);
        voters.extend_from_slice(&rel32(at + 7, SLOT));
        voters.push(0xE8);
        voters.extend_from_slice(&rel32(at + 12, GETTER));
    }
    pe.code(VOTERS, &voters);

    // The getter, its call at +0xCB into the accessor function.
    let mut g = hexv(GETTER_BYTES);
    assert_eq!(GETTER + g.len() as u32 - 5, GETTER_CALL);
    let n = g.len();
    g[n - 4..].copy_from_slice(&rel32(GETTER_CALL + 5, ACCESSOR_FN));
    g.extend_from_slice(&[0x48, 0x83, 0xC4, 0x30, 0x5F, 0xC3]);
    pe.code(GETTER, &g).function(GETTER, GETTER + 0xE0);

    // The accessor function (its start is the getter's call target; no
    // RUNTIME_FUNCTION of its own). The head:
    // mov r9,[r9]; lea r8,[rip+NAME]; mov rdx,[r14+0x10]; lea rcx,[rbp+0x50]; call LOADER
    pe.code(ACCESSOR_FN, &[0x90; 0x9e]);
    let mut head = vec![0x4D, 0x8B, 0x09, 0x4C, 0x8D, 0x05];
    head.extend_from_slice(&rel32(HEAD + 10, NAME));
    head.extend_from_slice(&[0x49, 0x8B, 0x56, 0x10, 0x48, 0x8D, 0x4D, 0x50, 0xE8]);
    head.extend_from_slice(&rel32(ACCESSOR_CALL + 5, LOADER));
    pe.code(HEAD, &head);
    // An eager copy has the very same head in 27311695. Its +0x67
    // tail must not turn into a second lazy site in the census.
    head[17] = 0x67;
    pe.code(0x1B00, &head);
    // lea r9,[rbp-0x30]; movzx r8d,r15w; mov rdx,rsi; mov rcx,r14; call LOADER
    let mut call = vec![0x4C, 0x8D, 0x4D, 0xD0, 0x45, 0x0F, 0xB7, 0xC7, 0x48, 0x8B, 0xD6, 0x49, 0x8B, 0xCE, 0xE8];
    call.extend_from_slice(&rel32(LOADER_CALL + 19, LOADER));
    pe.code(LOADER_CALL - FILL.len() as u32, &FILL);
    pe.code(LOADER_CALL, &call);
    pe.code(LOADER, &LOADER_PROLOGUE).function(LOADER, LOADER + 0x20);
    pe.data(NAME, b"gimmickinfo\0");
    pe.data(RDATA + 0x200, b".?AVClientActorManager@pa@@\0");
    pe
}

struct Fixture {
    dir: tempfile::TempDir,
    exe: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let exe = image().write(dir.path(), "synth.exe");
        std::fs::write(dir.path().join("names.txt"), "# synthetic\nGimmickInfo\n").unwrap();
        Fixture { dir, exe }
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    fn names(&self) -> PathBuf {
        self.dir.path().join("names.txt")
    }

    fn run(&self, args: &[&str], build: &str) -> Output {
        let manifest = self.file("appmanifest.acf", &format!("\"AppState\"\n{{\n\t\"buildid\"\t\t\"{build}\"\n}}\n"));
        Command::new(env!("CARGO_BIN_EXE_retarget"))
            .args(args)
            .arg("--exe")
            .arg(&self.exe)
            .env("CD_APPMANIFEST", manifest)
            .output()
            .expect("cannot run retarget")
    }
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

const GOOD_SIGS: &str = "# callee         - function start\n\
                         48 89 5C 24 20 48 89 54 24 10 55 56 57\n\
                         # caller         - function start\n\
                         48 83 EC 28 E8 ?? ?? ?? ?? 48 83 C4 28 C3\n";

/// The caller's signature with its last fixed byte changed: dead, with a
/// 12-byte prefix still hitting once at the caller.
const DEAD_SIG: &str = "# moved          - the caller, recompiled\n\
                        48 83 EC 28 E8 ?? ?? ?? ?? 48 83 C4 30 C3\n";

#[test]
fn triage_exits_zero_when_every_signature_hits_once() {
    let f = Fixture::new();
    let sigs = f.file("sigs.txt", GOOD_SIGS);
    let o = f.run(&["triage", "--sigs", p(&sigs)], "1");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(s.contains("callee"), "{s}");
    assert!(s.contains(&format!("+{CALLEE:#x} (file {:#x})", SynthPe::file_offset(CALLEE))), "{s}");
    assert!(s.contains("summary: 2 ok, 0 dead, 0 ambiguous"), "{s}");
}

#[test]
fn triage_exits_one_on_a_dead_required_signature_and_shows_what_is_left() {
    let f = Fixture::new();
    let sigs = f.file("sigs.txt", &format!("{GOOD_SIGS}{DEAD_SIG}"));
    let o = f.run(&["triage", "--sigs", p(&sigs)], "1");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(1), "{s}");
    assert!(s.contains("DEAD"), "{s}");
    assert!(s.contains(&format!("longest prefix 12/14 bytes, 1 hit(s): +{CALLER:#x}")), "{s}");
    assert!(s.contains("summary: 2 ok, 1 dead, 0 ambiguous"), "{s}");

    // The same signature marked optional no longer fails the run.
    let optional = DEAD_SIG.replace("the caller, recompiled", "[optional] the caller, recompiled");
    let sigs = f.file("sigs2.txt", &format!("{GOOD_SIGS}{optional}"));
    let o = f.run(&["triage", "--sigs", p(&sigs)], "1");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(text(&o).contains("dead (optional)"));

    // TSV: one header and one row per signature.
    let o = f.run(&["triage", "--tsv", "--sigs", p(&sigs)], "1");
    assert_eq!(text(&o).lines().count(), 4);
    assert!(text(&o).starts_with("name\tline\t"));
}

#[test]
fn calls_names_each_target_with_its_pdata_status_and_callers() {
    let f = Fixture::new();
    let o = f.run(&["calls", "1000", "10", "--callers"], "1");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(s.contains("1 rel32 call/jmp target(s)"), "{s}");
    assert!(s.contains(&format!("+0x1004 (+0x4) call -> +{CALLEE:#x}  pdata start, 1 call site(s) in 1 function(s)")), "{s}");
    assert!(s.contains("pattern 48 89 5C 24 20 48 89 54 24 10 55 56 57 48 8D 05  (1 hit(s) exe-wide)"), "{s}");
}

#[test]
fn callers_groups_references_by_enclosing_function() {
    let f = Fixture::new();
    let o = f.run(&["callers", "1100"], "1");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(s.contains(&format!("+{CALLER:#x} [pdata]  1 ref(s)")), "{s}");
    assert!(s.contains("call           at +0x1004 (+0x4)"), "{s}");
    assert!(s.contains("1 code reference(s) in 1 function(s) (1 from pdata, 0 by heuristic), 0 pointer cell(s)"), "{s}");
}

#[test]
fn prologue_lists_the_safe_counts_and_exits_two_on_an_unsafe_one() {
    let f = Fixture::new();
    let o = f.run(&["prologue", "1100", "0x18"], "1");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(s.contains("safe stolen counts (>= 12): 0xc (12), 0xd (13)"), "{s}");
    assert!(s.contains("RIP"), "the lea is flagged: {s}");

    let o = f.run(&["prologue", "1100", "--stolen", "12"], "1");
    assert_eq!(o.status.code(), Some(0));
    assert!(text(&o).contains("[0x48, 0x89, 0x5C, 0x24, 0x20, 0x48, 0x89, 0x54, 0x24, 0x10, 0x55, 0x56]"), "{}", text(&o));

    let o = f.run(&["prologue", "1100", "--stolen", "0xd", "--tokens"], "1");
    assert_eq!(o.status.code(), Some(0));
    assert!(text(&o).contains("0x57, // push rdi"), "{}", text(&o));

    // 11 is short of the 12-byte patch; 20 runs through the RIP-relative lea.
    for k in ["11", "20"] {
        let o = f.run(&["prologue", "1100", "--stolen", k], "1");
        assert_eq!(o.status.code(), Some(2), "--stolen {k}: {}", text(&o));
        assert!(text(&o).contains("is NOT safe"));
    }

    // A file offset is accepted with `f:` and printed as the RVA.
    let off = format!("f:{:x}", SynthPe::file_offset(CALLEE));
    let o = f.run(&["prologue", &off], "1");
    assert!(text(&o).starts_with(&format!("prologue at +{CALLEE:#x} (pdata start)")), "{}", text(&o));
}

#[test]
fn census_finds_the_planted_site_end_to_end() {
    let f = Fixture::new();
    let o = f.run(&["census", "--names", p(&f.names()), "--sites"], "1");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(s.contains("census: 1 getter(s), 1 accessor site(s), 1 loader call(s)"), "{s}");
    assert!(s.contains("registers mov ebp,edx; mov rsi,rcx: 1"), "{s}");
    assert!(s.contains("manager: count +0x20, entries +0x18, stride 48, object +0x20: 1"), "{s}");
    assert!(s.contains("getter start -> accessor call: 0xcb: 1"), "{s}");
    assert!(s.contains("slot vote: 2 `mov rcx,[rip+slot]; call` pair(s) exe-wide"), "{s}");
    assert!(s.contains("function start from a getter's call at 1, head offset into the function 0x9e: 1"), "{s}");
    assert!(s.contains("tails: lea rcx,[rbp+d8]: 1"), "{s}");
    assert!(s.contains("0 accessor(s) without a getter; 0 without a settled slot; 0 with getters disagreeing on the slot; 1 distinct slot(s)"), "{s}");
    assert!(s.contains("loader calls: 1/1 found, 1 open with LOADER_PREFIX, 1 with LOADER_PROLOGUE (12 bytes)"), "{s}");
    assert!(s.contains("distance from the head: 0x9a: 1"), "{s}");
    assert!(s.contains("0x88..0x88"), "{s}");
    assert!(s.contains(&format!("gimmickinfo: accessor function +{ACCESSOR_FN:#x}, head +{HEAD:#x} (+0x9e in)")), "{s}");
    assert!(s.contains(&format!("getter +{GETTER:#x}, slot +{SLOT:#x} (2 vote(s)), call +{GETTER_CALL:#x}")), "{s}");
    assert!(s.contains(&format!("-> loader +{LOADER:#x}, prologue = LOADER_PROLOGUE")), "{s}");
    assert!(s.contains("stream fill: buffer +0x20 size +0x28 cursor +0x2c, cursor from a register (one record) at 1 of 1 sites\n"), "{s}");
    assert!(s.contains("    stream fill: buffer +0x20 size +0x28 cursor +0x2c, cursor from a register (one record)\n"), "{s}");
    assert!(s.contains("fill 0x20/0x28/0x2c reg"), "the --sites column: {s}");
    assert!(!s.contains("NOT in the name list"), "{s}");

    // A list without the name: the site is reported as unknown.
    let other = f.file("other.txt", "ItemInfo\n");
    let s = text(&f.run(&["census", "--names", p(&other)], "1"));
    assert!(s.contains("1 site(s) pass a name not in the list"), "{s}");
}

#[test]
fn pe_prints_the_headers_and_the_exception_directory() {
    let f = Fixture::new();
    let o = f.run(&["pe"], "12345");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(s.contains("build (appmanifest) 12345"), "{s}");
    assert!(s.contains("image base          0x140000000"), "{s}");
    assert!(s.contains("SizeOfImage         0x5000"), "{s}");
    assert!(s.contains("timestamp           0x6ae58024"), "{s}");
    assert!(s.contains(".pdata"), "{s}");
    assert!(s.contains("3 exception     +0x4000 size 0x30  (.pdata)"), "{s}");
    assert!(s.contains("exception directory: VA 0x140004000 - 0x14000402f, 4 RUNTIME_FUNCTION entries (0 chained)"), "{s}");
    let sha = desert_tools::sha256::hex_digest(&std::fs::read(&f.exe).unwrap());
    assert!(s.contains(&sha), "{s}");
}

#[test]
fn report_flags_a_missing_manager_even_when_the_code_matches() {
    let f = Fixture::new();
    let mut pe = image();
    pe.data(RDATA + 0x200, b"ClientActorManager::onLogoutActor_Detail\0");
    pe.write(f.dir.path(), "synth.exe");
    let good = f.file("good.txt", GOOD_SIGS);
    let o = f.run(&["report", "--sigs", p(&good), "--names", p(&f.names())], "27471360");
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("no verified client manager and component layout"));
}

#[test]
fn a_unique_handler_alone_does_not_prove_the_grant_layout() {
    let f = Fixture::new();
    let sigs = f.file("notice.txt", &GOOD_SIGS.replace("callee", "item_log"));
    let o = f.run(&["report", "--sigs", p(&sigs), "--names", p(&f.names())], "27471360");
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("unverified item notification layout"));
}

#[test]
fn report_exits_one_when_dirty_and_zero_when_clean() {
    let f = Fixture::new();
    let names = f.names();
    let dirty = f.file("dirty.txt", &format!("{GOOD_SIGS}{DEAD_SIG}"));
    let o = f.run(&["report", "--sigs", p(&dirty), "--names", p(&names)], "27471360");
    let s = text(&o);
    assert_eq!(o.status.code(), Some(1), "{s}");
    assert!(s.starts_with("# retarget report: build 27471360"), "{s}");
    assert!(s.contains("To re-derive: moved."), "{s}");
    assert!(s.contains("Verdict: work to do"), "{s}");

    let good = f.file("good.txt", GOOD_SIGS);
    let o = f.run(&["report", "--sigs", p(&good), "--names", p(&names)], "27471360");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(text(&o).contains("Verdict: clean"));
    assert!(
        text(&o).contains("| `StreamLayout` | `hook.rs` (parsed at install), `gimmick_real.rs`, `expect.rs` | gimmickinfo buffer +0x20 size +0x28 cursor +0x2c, cursor from a register (one record);"),
        "{}",
        text(&o)
    );

    // A build that is not the calibrated one is never clean.
    let o = f.run(&["report", "--sigs", p(&good), "--names", p(&names)], "1");
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn a_bad_address_is_an_error() {
    let f = Fixture::new();
    for a in ["zz", "f:zz", "f:ffffff", "fffffff"] {
        let o = f.run(&["prologue", a], "1");
        assert_eq!(o.status.code(), Some(1), "{a}: {}", text(&o));
    }
}
