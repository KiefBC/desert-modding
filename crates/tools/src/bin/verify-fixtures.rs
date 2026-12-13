//! Check the exact game inputs before running the ignored offline suites.
//! The reference lives in Git, outside the extraction being verified.
use anyhow::{ensure, Context, Result};
use desert_tools::{paths, sha256};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

const EXE: &str = "CrimsonDesert.exe";

fn digest(path: &Path) -> Result<String> {
    let mut input = std::fs::File::open(path)?;
    let mut hash = sha256::Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            return Ok(sha256::hex(&hash.finish()));
        }
        hash.update(&buf[..n]);
    }
}

fn table(name: &str) -> bool {
    name.ends_with(".staticinfobody") || name.ends_with(".staticinfoheader")
}

fn verify(build: &str, manifest: &str, exe: &Path, tables: &Path) -> Result<usize> {
    let marker = tables.join("build-id.txt");
    let label = std::fs::read_to_string(&marker).with_context(|| format!("read {}", marker.display()))?;
    ensure!(label.trim() == build, "{} says {:?}, expected build {build}", marker.display(), label.trim());
    let mut names = BTreeSet::new();
    for line in manifest.lines() {
        let (expected, name) = line.split_once("  ").context("invalid SHA-256 manifest line")?;
        ensure!((name == EXE || table(name)) && !name.contains(['/', '\\']) && names.insert(name),
            "invalid or duplicate fixture {name}");
        let path = if name == EXE { exe.to_owned() } else { tables.join(name) };
        let actual = digest(&path).with_context(|| format!("hash {}", path.display()))?;
        ensure!(actual == expected, "{} differs from build {build} (expected {expected}, got {actual})", path.display());
    }
    ensure!(names.remove(EXE) && !names.is_empty(), "incomplete reference manifest");
    for entry in std::fs::read_dir(tables)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        ensure!(!table(&name) || names.contains(name.as_ref()), "unexpected table {name} for build {build}");
    }
    Ok(names.len())
}

fn main() -> Result<()> {
    let build = paths::CALIBRATED_BUILD;
    let root = paths::repo_root()?;
    let reference = root.join(format!("crates/tools/fixtures/{build}.sha256"));
    let manifest = std::fs::read_to_string(&reference).with_context(|| format!("read {}", reference.display()))?;
    let tables = std::env::var_os("CD_TABLES").map(Into::into).unwrap_or_else(|| root.join("analysis/tables"));
    let count = verify(build, &manifest, &paths::game_exe(), &tables)?;
    println!("Build {build} verified by SHA-256, executable and {count} static-info files");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mixed_stale_or_incomplete_extractions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let exe = root.join("other-location.exe");
        let table = root.join("iteminfo.staticinfobody");
        let marker = root.join("build-id.txt");
        let manifest = format!("{}  {EXE}\n{}  iteminfo.staticinfobody\n",
            sha256::hex_digest(b"exe"), sha256::hex_digest(b"items"));
        let check = || verify("42", &manifest, &exe, root);
        std::fs::write(&exe, "exe")?;
        std::fs::write(&table, "items")?;
        for label in ["incomplete", "41", "unknown"] {
            std::fs::write(&marker, label)?;
            assert!(check().unwrap_err().to_string().contains("build-id.txt"));
        }
        std::fs::write(&marker, "42\n")?;
        assert_eq!(check()?, 1);
        std::fs::write(&exe, "old")?;
        assert!(check().unwrap_err().to_string().contains("other-location.exe"));
        std::fs::write(&exe, "exe")?;
        std::fs::write(root.join("extra.staticinfoheader"), "")?;
        assert!(check().unwrap_err().to_string().contains("extra.staticinfoheader"));
        std::fs::write(&table, "ITEMS")?;
        assert!(check().unwrap_err().to_string().contains("iteminfo.staticinfobody"));
        std::fs::remove_file(table)?;
        assert!(check().unwrap_err().to_string().contains("iteminfo.staticinfobody"));
        Ok(())
    }
}
