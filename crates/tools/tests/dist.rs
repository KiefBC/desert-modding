//! Tests that rebuild the real dist/ are opt-in. Verification uses temporary
//! packages so CI can exercise rejection paths without the game or a DLL build.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The build tests share `dist/`, and `cargo test` runs them on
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
            "LICENSE",
            "hudhook-LICENSE",
            "MinHook-LICENSE.txt",
            "CormorantGaramond-OFL.txt",
            "Karla-OFL.txt",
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

#[path = "common/synth_pe.rs"]
mod synth_pe;

mod verify {
    use super::synth_pe::SynthPe;
    use desert_tools::sha256::hex_digest;
    use std::fs;
    use std::io::Write;
    use std::process::Command;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, DateTime, ZipWriter};

    // Independent of the packager's entry list. An accidental change to the
    // install layout must fail a normal PR check, even when both sides agree.
    const ARCHIVE: &str = "dist/DesertTooling-1.2.3.zip";
    const DLL: &str = "target/x86_64-pc-windows-gnu/release/desert_tooling.dll";

    struct Package {
        root: tempfile::TempDir,
        members: Vec<(&'static str, Vec<u8>)>,
        options: SimpleFileOptions,
    }

    impl Package {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let base = root.path();
            // Use the usual working-directory discovery, isolated from the checkout.
            for marker in ["justfile", "flake.nix"] {
                fs::write(base.join(marker), "").unwrap();
            }
            fs::create_dir(base.join("dist")).unwrap();
            fs::create_dir_all(base.join(DLL).parent().unwrap()).unwrap();
            let source = base.join("crates/desert-tooling");
            fs::create_dir_all(&source).unwrap();
            fs::write(
                source.join("Cargo.toml"),
                "[package]\nversion = \"1.2.3\"\n",
            )
            .unwrap();

            let mut dll = SynthPe::default().build();
            dll[0x80 + 23] |= 0x20; // IMAGE_FILE_DLL in the fixture's COFF header
            fs::write(base.join(DLL), &dll).unwrap();
            let mut members = vec![("DesertTooling.asi", dll)];
            let fonts = base.join("crates/desert-ui/fonts");
            for (name, path) in [
                ("DesertTooling.ini", source.join("DesertTooling.ini")),
                ("README.md", source.join("README.md")),
                ("CHANGELOG.md", source.join("CHANGELOG.md")),
                ("LICENSE", base.join("LICENSE")),
                ("hudhook-LICENSE", base.join("vendor/hudhook/LICENSE")),
                (
                    "MinHook-LICENSE.txt",
                    base.join("vendor/hudhook/vendor/minhook/LICENSE.txt"),
                ),
                ("CormorantGaramond-OFL.txt", fonts.join("CormorantGaramond-OFL.txt")),
                ("Karla-OFL.txt", fonts.join("Karla-OFL.txt")),
            ] {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                let bytes = format!("contents of {name}\n").into_bytes();
                fs::write(path, &bytes).unwrap();
                members.push((name, bytes));
            }
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .last_modified_time(DateTime::from_date_and_time(2020, 1, 1, 0, 0, 0).unwrap())
                .unix_permissions(0o644);
            Self {
                root,
                members,
                options,
            }
        }

        fn zip(&self) -> Vec<u8> {
            let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, bytes) in &self.members {
                writer.start_file(*name, self.options).unwrap();
                writer.write_all(bytes).unwrap();
            }
            writer.finish().unwrap().into_inner()
        }

        // Even malformed packages get matching checksums. Each test has to
        // reach the check it is intended to cover.
        fn save(&self, bytes: &[u8]) {
            fs::write(self.root.path().join(ARCHIVE), bytes).unwrap();
            let sums = format!("{}  DesertTooling-1.2.3.zip\n", hex_digest(bytes));
            fs::write(self.root.path().join("dist/SHA256SUMS"), sums).unwrap();
        }

        fn check(&self, expected_error: Option<&str>) {
            let output = Command::new(env!("CARGO_BIN_EXE_dist"))
                .current_dir(self.root.path())
                .arg("--verify")
                .env_remove("DIST_EPOCH")
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&output.stderr);
            if let Some(reason) = expected_error {
                assert_eq!(output.status.code(), Some(1), "{err}");
                assert!(err.contains(reason), "expected {reason:?} in {err:?}");
            } else {
                assert!(output.status.success(), "{err}");
            }
        }

        fn reject(&self, reason: &str) {
            self.save(&self.zip());
            self.check(Some(reason));
        }
    }

    #[test]
    fn checks_the_existing_zip_and_sums_without_rewriting_them() {
        let p = Package::new();
        let bytes = p.zip();
        p.save(&bytes);
        p.check(None);
        let sums = p.root.path().join("dist/SHA256SUMS");
        for bad in [
            "",
            "wrong checksum\n",
            &format!("{}  wrong.zip\n", hex_digest(&bytes)),
        ] {
            fs::write(&sums, bad).unwrap();
            p.check(Some("SHA256SUMS"));
            assert_eq!(fs::read_to_string(&sums).unwrap(), bad);
        }
        assert_eq!(fs::read(p.root.path().join(ARCHIVE)).unwrap(), bytes);
    }

    #[test]
    fn requires_the_flat_install_in_order() {
        let mut p = Package::new();
        p.members.swap(0, 1);
        p.reject("entry 0");
        p.members.swap(0, 1);
        p.members[0].0 = "bin64/DesertTooling.asi";
        p.reject("entry 0");
        p.members[0].0 = "DesertTooling.asi";
        p.members.push(("stray.asi", vec![1]));
        p.reject("10 files");
        p.members.truncate(8); // Missing the Karla font notice.
        p.reject("8 files");
    }

    #[test]
    fn rejects_disagreeing_headers_and_duplicates() {
        let mut p = Package::new();
        let mut bytes = p.zip();
        let pos = bytes.windows(7).position(|s| s == b"LICENSE").unwrap();
        bytes[pos] = b'X'; // local header only
        p.save(&bytes);
        p.check(Some("inconsistent ZIP headers"));

        // ZipWriter prevents duplicate names. Rename an extra entry in both headers.
        p.members.push(("LICENSX", vec![1]));
        let mut bytes = p.zip();
        while let Some(pos) = bytes.windows(7).position(|s| s == b"LICENSX") {
            bytes[pos + 6] = b'E';
        }
        p.save(&bytes);
        p.check(Some("inconsistent ZIP headers"));
    }

    #[test]
    fn rejects_truncation_and_bad_compressed_data() {
        let p = Package::new();
        let mut bytes = p.zip();
        p.save(&bytes[..bytes.len() - 20]);
        p.check(Some("cannot open"));
        let offset = zip::ZipArchive::new(std::io::Cursor::new(&bytes))
            .unwrap()
            .by_index(0)
            .unwrap()
            .data_start()
            .unwrap();
        bytes[offset as usize] ^= 0xff;
        p.save(&bytes);
        p.check(Some("cannot decompress or verify"));
    }

    #[test]
    fn compares_every_payload_even_when_the_size_matches() {
        let mut p = Package::new();
        for i in 0..p.members.len() {
            p.members[i].1[0] ^= 1;
            p.reject(&format!("{} does not match", p.members[i].0));
            p.members[i].1[0] ^= 1;
        }
    }

    #[test]
    fn rejects_an_executable_even_if_it_matches_the_build_output() {
        let mut p = Package::new();
        p.members[0].1 = SynthPe::default().build();
        fs::write(p.root.path().join(DLL), &p.members[0].1).unwrap();
        p.reject("Windows x64 DLL");
    }

    #[test]
    fn checks_reproducible_metadata() {
        let mut p = Package::new();
        let opts = p.options;
        p.options = opts.last_modified_time(DateTime::default());
        p.reject("timestamp");
        p.options = opts.unix_permissions(0o755);
        p.reject("mode 0644");
        p.options = opts.compression_method(CompressionMethod::Stored);
        p.reject("Deflate");
    }
}
