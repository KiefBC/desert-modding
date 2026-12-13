//! Packaging tests rebuild dist/ and are opt-in. Invalid names must fail
//! before touching any existing archives.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Every test here spends the same `dist/`, and `cargo test` runs them on
/// threads. Without this they wipe each other's output halfway through and
/// fail in ways that look like non-determinism in the tool - which is the one
/// property most of them exist to measure. Poisoning is ignored deliberately:
/// a failed test still leaves `dist/` in a state the next one rebuilds from
/// scratch anyway.
fn exclusive() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn root() -> PathBuf {
    desert_tools::paths::repo_root().unwrap()
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dist"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("cannot run dist")
}

fn run(args: &[&str]) -> Output {
    run_in(&root(), args)
}

/// The names in `dist/`, sorted, or `None` when there is no `dist/` at all.
fn dist_listing() -> Option<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(root().join("dist"))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    Some(names)
}

fn plugin_zip() -> PathBuf {
    let version = std::fs::read_to_string(root().join("crates/desert-tooling/Cargo.toml"))
        .unwrap()
        .lines()
        .find(|l| l.starts_with("version"))
        .and_then(|l| l.split('"').nth(1).map(str::to_string))
        .unwrap();
    root().join(format!("dist/DesertTooling-{version}.zip"))
}

#[test]
fn invalid_or_retired_packages_leave_dist_untouched() {
    let _dist = exclusive();
    let before = dist_listing();
    for name in ["desert-tooling-typo", "desert-gatherer-dmm"] {
        let out = run(&[name]);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("expected desert-tooling"));
        assert_eq!(dist_listing(), before);
    }
}

#[test]
#[ignore = "wipes and rebuilds dist/"]
fn the_plugin_zip_is_reproducible_and_ignores_the_local_timezone() {
    let _dist = exclusive();
    assert!(run(&["desert-tooling"]).status.success());
    let first = std::fs::read(plugin_zip()).unwrap();

    assert!(run(&["desert-tooling"]).status.success());
    let second = std::fs::read(plugin_zip()).unwrap();
    assert_eq!(first, second, "two runs disagreed");

    // West of UTC is where a DOS timestamp built from a 1980 epoch underflows,
    // and where the shell version silently stamped a different date. The
    // archive must not be able to tell.
    let out = Command::new(env!("CARGO_BIN_EXE_dist"))
        .arg("desert-tooling")
        .current_dir(root())
        .env("TZ", "America/Los_Angeles")
        .output()
        .unwrap();
    assert!(out.status.success());
    let west = std::fs::read(plugin_zip()).unwrap();
    assert_eq!(first, west, "TZ reached the archive");
}

fn check_metadata(zip: &mut zip::ZipArchive<std::fs::File>) {
    for i in 0..zip.len() {
        let entry = zip.by_index(i).unwrap();
        let t = entry.last_modified().unwrap();
        assert_eq!(
            (t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second()),
            (2020, 1, 1, 0, 0, 0),
            "{} carries a stamp that is not DIST_EPOCH",
            entry.name().unwrap()
        );
        // 0o644, as `install -m 644` gave every staged file. The umask must
        // not reach the archive.
        assert_eq!(
            entry.unix_mode().map(|m| m & 0o777),
            Some(0o644),
            "{} has the wrong mode",
            entry.name().unwrap()
        );
    }
}

#[test]
#[ignore = "wipes and rebuilds dist/"]
fn sha256sums_is_what_coreutils_and_the_release_workflow_expect() {
    let _dist = exclusive();
    assert!(run(&["desert-tooling"]).status.success());
    let dist = root().join("dist");
    let sums = std::fs::read_to_string(dist.join("SHA256SUMS")).unwrap();

    // `<64 hex>  <bare name>` - two spaces, and no `./` prefix, which is what
    // the shell version's `sed 's| \./| |'` was for. The workflow runs
    // `sha256sum --check --strict` from inside dist/, so a prefixed name is a
    // different path from the one being verified.
    for line in sums.lines() {
        let (digest, name) = line.split_once("  ").expect("two spaces separate the fields");
        assert_eq!(digest.len(), 64);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(!name.starts_with("./"), "{line:?}");
        assert!(dist.join(name).is_file(), "{name} is not in dist/");
    }

    // And the digests are right, checked against the implementation everyone
    // else's `sha256sum --check` will use.
    let out = Command::new("sha256sum")
        .arg(plugin_zip().file_name().unwrap())
        .current_dir(&dist)
        .output()
        .expect("coreutils sha256sum");
    assert!(out.status.success());
    let coreutils = String::from_utf8_lossy(&out.stdout);
    assert!(
        sums.lines().any(|l| l == coreutils.trim_end()),
        "ours:\n{sums}\ncoreutils:\n{coreutils}"
    );

    let check = Command::new("sha256sum")
        .args(["--check", "--strict", "SHA256SUMS"])
        .current_dir(&dist)
        .status()
        .expect("coreutils sha256sum");
    assert!(check.success(), "sha256sum --check --strict rejected our file");
}

#[test]
#[ignore = "wipes and rebuilds dist/"]
fn the_working_directory_does_not_decide_which_dist_is_deleted() {
    let _dist = exclusive();
    // The justfile and the release workflow run this from the repo root, but
    // nothing enforces that, and a cwd-relative `dist` would delete or create
    // the wrong directory. Every path goes through `paths::repo_root()`.
    let elsewhere = tempfile::tempdir().unwrap();
    let out = run_in(elsewhere.path(), &["desert-tooling"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(plugin_zip().is_file(), "the zip did not land in the repo's dist/");
    assert!(
        !elsewhere.path().join("dist").exists(),
        "a stray dist/ was created beside the working directory"
    );
}

#[test]
#[ignore = "wipes and rebuilds dist/, and needs `just build` for the Windows DLL"]
fn the_plugin_zip_is_flat_and_carries_the_whole_install() {
    let _dist = exclusive();
    let out = run(&[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let path = plugin_zip();

    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let names: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    // FLAT and in this order: extracting straight into bin64 must leave the
    // .asi next to winmm.dll with nothing to move afterwards, and DMM accepts
    // the archive because it sees the .asi immediately.
    assert_eq!(
        names,
        [
            "DesertTooling.asi",
            "DesertTooling.ini",
            "README.md",
            "CHANGELOG.md",
            "LICENSE"
        ]
    );

    // The .asi is the built DLL under its shipped name - the rename the shell
    // version needed a staging directory for.
    let built = std::fs::read(root().join("target/x86_64-pc-windows-gnu/release/desert_tooling.dll"))
        .expect("no built desert_tooling.dll - run `just build` first");
    let mut packed = Vec::new();
    std::io::copy(&mut zip.by_name("DesertTooling.asi").unwrap(), &mut packed).unwrap();
    assert_eq!(packed, built, "the packed .asi is not the built DLL");

    check_metadata(&mut zip);
    assert_eq!(
        dist_listing().unwrap(),
        [path.file_name().unwrap().to_string_lossy().as_ref(), "SHA256SUMS"]
    );
}
