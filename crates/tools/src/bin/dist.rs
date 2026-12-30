//! Build or verify a flat Desert Tooling zip and SHA256SUMS in the repository's dist/.
//! Validate the optional package argument and build the DLL before replacing
//! the previous output. The archive uses fixed entry order, modes and times.

#[path = "dist/archive.rs"]
mod archive;

use std::io::Write;
use std::path::Path;
use std::process::Command;

use anyhow::{bail, ensure, Context, Result};
use clap::Parser;

use desert_tools::paths;
use desert_tools::sha256::hex_digest;

use archive::Entry;

#[derive(Parser)]
#[command(about = "Build or verify the Desert Tooling ASI release zip and SHA256SUMS.")]
struct Cli {
    /// Optional release tag prefix for compatibility with existing build commands.
    package: Option<String>,

    /// Check the existing archive and SHA256SUMS without rebuilding or writing files.
    #[arg(long)]
    verify: bool,
}

fn main() {
    if let Err(e) = run() {
        // The shell version's diagnostics, not anyhow's `Error:` chain: these
        // are messages a person is meant to read in a CI log and act on.
        eprintln!("dist: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    if let Some(name) = cli.package {
        if name != "desert-tooling" {
            bail!("unknown package '{name}'; expected desert-tooling");
        }
    }
    let root = paths::repo_root()?;
    let stamp = archive::stamp()?;
    let dist = root.join("dist");
    let manifest = paths::crate_dir_in(&root, "desert-tooling").join("Cargo.toml");
    let name = format!("DesertTooling-{}.zip", cargo_version(&manifest)?);
    let zipfile = dist.join(&name);
    let sums_path = dist.join("SHA256SUMS");
    let entries = expected_entries(&root);

    if !cli.verify {
        emit("==> cargo build --release --locked\n");
        build_plugin(&root)?;
        if dist.exists() {
            std::fs::remove_dir_all(&dist)
                .with_context(|| format!("cannot wipe {}", dist.display()))?;
        }
        std::fs::create_dir_all(&dist)
            .with_context(|| format!("cannot create {}", dist.display()))?;
        archive::write(&zipfile, &entries, stamp)?;
    }

    let bytes =
        std::fs::read(&zipfile).with_context(|| format!("cannot read {}", zipfile.display()))?;
    let listing = archive::verify_and_list(&name, &bytes, &entries, stamp)?;
    let sums = format!("{}  {name}\n", hex_digest(&bytes));
    if !cli.verify {
        std::fs::write(&sums_path, &sums).context("cannot write dist/SHA256SUMS")?;
    }
    ensure!(
        std::fs::read_to_string(&sums_path).context("cannot read dist/SHA256SUMS")? == sums,
        "dist/SHA256SUMS must contain only the SHA-256 and filename for {name}"
    );
    emit(&listing);
    emit(&format!("Verified {name} and dist/SHA256SUMS:\n{sums}"));
    Ok(())
}

/// Print, and treat a closed stdout as "the reader has seen enough".
///
/// The listing is long and `dist | head` is the obvious way to skim it. A bare
/// `println!` panics on the broken pipe and leaves a backtrace where the shell
/// version simply stopped, which reads like the build failed when it did not -
/// and by this point the zip is already on disk and correct.
fn emit(text: &str) {
    if let Err(e) = std::io::stdout().write_all(text.as_bytes()) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("dist: cannot write to stdout: {e}");
        std::process::exit(1);
    }
}

/// Build from the repository root so Cargo selects the Windows target.
fn build_plugin(root: &Path) -> Result<()> {
    let status = Command::new("cargo")
        // Host-side tools tests set a Linux target. Use the plugin workspace's target.
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--release", "--locked"])
        .current_dir(root)
        .status()
        .context("cannot run cargo - is it on PATH?")?;
    if !status.success() {
        // The build has already said why, at length. Anything added here is
        // noise between the error and the reader.
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

/// Keep the plugin, INI, guides and notices in a fixed order at the zip root.
/// The fonts are embedded in the plugin. Only their licences ship separately.
fn expected_entries(root: &Path) -> Vec<Entry> {
    let crate_dir = paths::crate_dir_in(root, "desert-tooling");
    let fonts = paths::crate_dir_in(root, "desert-ui").join("fonts");
    let name = "DesertTooling";
    let built = root.join("target/x86_64-pc-windows-gnu/release/desert_tooling.dll");
    vec![
        Entry {
            name: format!("{name}.asi"),
            source: built,
        },
        Entry {
            name: format!("{name}.ini"),
            source: crate_dir.join(format!("{name}.ini")),
        },
        Entry {
            name: "README.md".into(),
            source: crate_dir.join("README.md"),
        },
        Entry {
            name: "CHANGELOG.md".into(),
            source: crate_dir.join("CHANGELOG.md"),
        },
        Entry {
            name: "LICENSE".into(),
            source: root.join("LICENSE"),
        },
        Entry {
            name: "hudhook-LICENSE".into(),
            source: root.join("vendor/hudhook/LICENSE"),
        },
        Entry {
            name: "MinHook-LICENSE.txt".into(),
            source: root.join("vendor/hudhook/vendor/minhook/LICENSE.txt"),
        },
        Entry {
            name: "CormorantGaramond-OFL.txt".into(),
            source: fonts.join("CormorantGaramond-OFL.txt"),
        },
        Entry {
            name: "Karla-OFL.txt".into(),
            source: fonts.join("Karla-OFL.txt"),
        },
    ]
}

/// The first `version = "x.y.z"` in a Cargo.toml, which is the package's own -
/// dependencies come later in the file.
fn cargo_version(manifest: &Path) -> Result<String> {
    let text = std::fs::read_to_string(manifest)
        .with_context(|| format!("cannot read {}", manifest.display()))?;
    for line in text.lines() {
        if line.starts_with("version") {
            if let Some(v) = line.split('"').nth(1) {
                return Ok(v.to_string());
            }
        }
    }
    bail!("no version in {}", manifest.display())
}
