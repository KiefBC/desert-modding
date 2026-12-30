//! End-to-end tests for the `sync-versions` binary.
//!
//! Every one of these runs the real binary against a synthetic repository in a
//! temp directory, because what the tool is for is its exit code and its
//! report: `just check-versions` and both GitHub workflows read nothing else.
//! A unit test of the substitution would not have caught the two things that
//! actually matter here - that a missing changelog entry fails in BOTH modes,
//! and that `--check` never writes.

use std::path::Path;
use std::process::{Command, Output};

const CRATES: [(&str, &str); 5] = [
    ("desert-tooling", "0.6.0"),
    ("desert-harvest", "0.3.1"),
    ("desert-overlay", "0.3.0"),
    ("desert-dispatch", "0.3.0"),
    ("desert-core", "0.7.0"),
];

/// The game build the fixture's README and status card both name.
const BUILD: &str = desert_tools::paths::CALIBRATED_BUILD;

/// The smallest tree `sync-versions` will run against: the two markers
/// `paths::repo_root` looks for, one manifest per crate and the docs it rewrites.
fn fixture(root: &Path) {
    let write = |rel: &str, body: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    };
    write("justfile", "");
    write("flake.nix", "");

    for (crate_name, version) in CRATES {
        write(
            &format!("crates/{crate_name}/Cargo.toml"),
            // A dependency carrying its own `version =` is the trap the
            // [package]-section-only search exists for.
            &format!(
                "[package]\nname = \"{crate_name}\"\nversion = \"{version}\"\n\n\
                 [dependencies]\nanyhow = {{ version = \"9.9.9\" }}\n"
            ),
        );
    }

    write(
        "README.md",
        "| Crate | Version | What |\n| --- | --- | --- |\n\
         | [desert-tooling](crates/desert-tooling) | 0.6.0 | the plugin |\n",
    );
    write(
        "VERSIONING.md",
        "| `desert-core` | 0.7.0 | nothing | never |\n\n\
         Then: `git push origin desert-tooling-v0.6.0`\n",
    );
    write(
        "crates/desert-tooling/README.md",
        &format!("# Desert Tooling\n\n**Version 0.6.0**, for the game, Steam build **{BUILD}**.\n"),
    );
    // The live status card: its build is checked against the README line above
    // and paths::CALIBRATED_BUILD.
    write(
        "baise.toml",
        &format!(
            "[source]\nkind = \"steam\"\napp_id = 3321460\n\n\
             [[mod]]\nkey = \"desert-tooling\"\nlabel = \"Desert Tooling\"\n\
             build = \"{BUILD}\"\ndate = \"2026-11-01\"\n"
        ),
    );
    write(
        "crates/desert-tooling/CHANGELOG.md",
        "# Changelog\n\n## [0.6.0] - 2026-09-13\n\n- something\n",
    );
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sync-versions"))
        .args(args)
        .current_dir(root)
        .output()
        .expect("the binary runs")
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

#[test]
fn a_tree_in_sync_says_so_and_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let out = run(dir.path(), &["--check"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "sync-versions: already in sync (desert-tooling 0.6.0, desert-harvest 0.3.1, \
         desert-overlay 0.3.0, desert-dispatch 0.3.0, desert-core 0.7.0)\n"
    );
}

#[test]
fn check_names_every_stale_file_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let readme = dir.path().join("README.md");
    let before = std::fs::read_to_string(&readme).unwrap();
    std::fs::write(&readme, before.replace("0.6.0", "0.1.0")).unwrap();

    let out = run(dir.path(), &["--check"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(err.contains("sync-versions: out of date: README.md"), "{err}");
    assert!(err.contains("run `just sync-versions` and commit the result"), "{err}");
    // The whole point of --check: CI must not leave a dirty tree behind.
    assert_eq!(
        std::fs::read_to_string(&readme).unwrap(),
        before.replace("0.6.0", "0.1.0")
    );
}

#[test]
fn the_rewrite_fixes_the_table_the_version_line_and_the_tag_example() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    for (rel, from, to) in [
        ("README.md", "0.6.0", "0.1.0"),
        ("VERSIONING.md", "0.7.0", "0.1.0"),
        ("VERSIONING.md", "desert-tooling-v0.6.0", "desert-tooling-v0.1.0"),
        ("crates/desert-tooling/README.md", "**Version 0.6.0**", "**Version 0.1.0**"),
    ] {
        let path = dir.path().join(rel);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace(from, to)).unwrap();
    }

    let out = run(dir.path(), &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(stdout(&out).starts_with("sync-versions: updated README.md, VERSIONING.md, crates/desert-tooling/README.md"));

    assert!(std::fs::read_to_string(dir.path().join("README.md"))
        .unwrap()
        .contains("| 0.6.0 |"));
    assert!(std::fs::read_to_string(dir.path().join("VERSIONING.md"))
        .unwrap()
        .contains("desert-tooling-v0.6.0"));
    assert!(std::fs::read_to_string(dir.path().join("crates/desert-tooling/README.md"))
        .unwrap()
        .contains("**Version 0.6.0**"));

    // Idempotent: a second run has nothing to do.
    let again = run(dir.path(), &[]);
    assert!(stdout(&again).contains("already in sync"));
}

#[test]
fn a_bump_with_no_changelog_entry_fails_in_both_modes() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    // VERSIONING.md step 3: the entry lands in the same commit as the bump.
    // Nothing else notices a missing one until the tag has been pushed, which
    // is too late, so both modes have to go red - `just sync-versions` in
    // particular must not exit 0 having "finished".
    let manifest = dir.path().join("crates/desert-tooling/Cargo.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("0.6.0", "0.7.0")).unwrap();

    for args in [vec!["--check"], vec![]] {
        let out = run(dir.path(), &args);
        assert_eq!(out.status.code(), Some(1), "args {args:?}");
        assert!(
            stderr(&out).contains("crates/desert-tooling/CHANGELOG.md has no `## [0.7.0]` entry"),
            "args {args:?}: {}",
            stderr(&out)
        );
        assert!(stderr(&out).contains("(VERSIONING.md step 3)"));
    }
}

#[test]
fn a_numbered_changelog_entry_needs_a_date_in_both_modes() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let path = dir.path().join("crates/desert-tooling/CHANGELOG.md");
    let text = "## [0.6.0] - Unreleased\n\n- a change\n\n## [0.5.0] - 2026-09-01\n\n- older\n";
    std::fs::write(&path, text).unwrap();

    for args in [&["--check"][..], &[][..]] {
        let out = run(dir.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let err = stderr(&out);
        assert!(err.contains("## [0.6.0] - YYYY-MM-DD"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn a_manifest_with_no_package_version_is_named() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    std::fs::write(
        dir.path().join("crates/desert-core/Cargo.toml"),
        "[package]\nname = \"desert-core\"\n",
    )
    .unwrap();
    let out = run(dir.path(), &["--check"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("sync-versions: no package version in"));
    assert!(stderr(&out).contains("crates/desert-core/Cargo.toml"));
}

#[test]
fn a_status_card_on_another_build_fails_in_both_modes() {
    // A re-target that moves the README and the code but forgets the card:
    // checked, never written, so `--check` and the rewrite both exit 1.
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let card = dir.path().join("baise.toml");
    let before = std::fs::read_to_string(&card).unwrap();
    std::fs::write(&card, before.replace(BUILD, "1")).unwrap();

    for args in [&["--check"][..], &[][..]] {
        let out = run(dir.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert!(
            stderr(&out).contains("the `desert-tooling` card says build 1"),
            "{}",
            stderr(&out)
        );
    }
    assert_eq!(std::fs::read_to_string(&card).unwrap(), before.replace(BUILD, "1"));
}
