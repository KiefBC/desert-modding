//! Turn a release tag into a release title and release notes.
//!
//! ```text
//! release-notes desert-tooling-v0.3.0              notes, as markdown, on stdout
//! release-notes desert-tooling-v0.3.0 --title      just the title
//! release-notes TAG --sums dist/SHA256SUMS         notes plus a table of the attached files
//! release-notes desert-tooling-v0.3.0 --changelog  just the changelog entry
//! release-notes desert-tooling-v0.3.0 --package    just the package name
//! ```
//!
//! The tag must match the version in `crates/desert-tooling/Cargo.toml`.
//! The workflow checks this before building so the release page and the
//! plugin log always report the same version.
//!
//! Release notes include the changelog entry and, with `--sums`, the archive checksum.
//!
//! `--changelog` prints that entry and nothing else. It is what the release
//! workflow sends to the mod's Nexus Mods page, where the file list and the
//! checksum table would be noise: a Nexus page carries one package, and its
//! Files tab already shows what is attached.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Parser;
use regex::Regex;

use desert_tools::paths;

const SEMVER: &str = r"\d+\.\d+\.\d+";
const PACKAGE: &str = "desert-tooling";
const HISTORY: &str = "crates/desert-tooling/CHANGELOG.md";

#[derive(Parser)]
#[command(
    name = "release-notes",
    about = "Turn a release tag into a release title and release notes."
)]
struct Cli {
    tag: String,
    /// print only the release title
    #[arg(long)]
    title: bool,
    /// print only the package name, for the dist tool
    #[arg(long)]
    package: bool,
    /// print only the changelog entry, for Nexus Mods
    #[arg(long)]
    changelog: bool,
    /// dist/SHA256SUMS, to list the attached files
    #[arg(long, value_name = "SUMS")]
    sums: Option<PathBuf>,
}

/// Die the way the Python did: the message on stderr, status 1, no `Error:`
/// prefix. The release workflow surfaces these verbatim, and a release engineer
/// reading a red step is the whole audience.
fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

/// Python's `repr` of a string, because these messages quoted their inputs with
/// `{x!r}` and the workflow logs from before the port are still the reference.
fn py_repr(s: &str) -> String {
    // Python prefers single quotes, switching to double only when the string
    // contains a single quote and no double quote.
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python's `re.escape`, whose output ends up inside an error message.
///
/// Since 3.7 it escapes only the characters below, so `re.escape("0.6.0")` is
/// `0\.6\.0` and not `0\.6\.0` with the digits escaped too. The difference is
/// visible: the "no heading matching ..." message prints the pattern.
fn py_re_escape(s: &str) -> String {
    const SPECIAL: &str = "()[]{}?*+-|^$\\.&~# \t\n\r\x0b\x0c";
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if SPECIAL.contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The body of a manifest's first `[section]`, which is `[package]`.
///
/// Stopping at the next header matters: `[dependencies]` entries carry
/// `version = "..."` too, and the first one in the file is not the package's.
fn first_section(text: &str) -> &str {
    let mut starts = text
        .match_indices('[')
        .filter(|(i, _)| *i == 0 || text.as_bytes()[i - 1] == b'\n')
        .map(|(i, _)| i + 1);
    let Some(begin) = starts.next() else {
        return "";
    };
    &text[begin..starts.next().map_or(text.len(), |next| next - 1)]
}

fn cargo_version(root: &Path, crate_name: &str) -> Result<String> {
    let manifest = paths::crate_dir_in(root, crate_name).join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest)
        .with_context(|| format!("cannot read {}", manifest.display()))?;
    let version = Regex::new(&format!(r#"(?m)^version\s*=\s*"({SEMVER})""#)).unwrap();
    match version.captures(first_section(&text)) {
        Some(found) => Ok(found[1].to_string()),
        None => fail(&format!(
            "release-notes: no package version in {crate_name}/Cargo.toml"
        )),
    }
}

fn parse_tag(tag: &str) -> String {
    let pattern = Regex::new(&format!(r"\A{PACKAGE}-v({SEMVER})\z")).unwrap();
    match pattern.captures(tag) {
        Some(found) => found[1].to_string(),
        None => fail(&format!(
            "release-notes: tag {} must match {PACKAGE}-v<version>",
            py_repr(tag)
        )),
    }
}

/// The body under the first `## ` heading matching `heading`, up to the next `## `.
fn section(root: &Path, history: &str, heading: &str) -> Result<String> {
    let path = root.join(history);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    // Anchored, like Python's `re.match`: a `## [0.3.0]` heading must start the
    // line, so a changelog bullet that mentions one does not open a section.
    let anchored = Regex::new(&format!(r"\A(?:{heading})")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|line| anchored.is_match(line)) else {
        fail(&format!(
            "release-notes: no heading matching {} in {history}",
            py_repr(heading)
        ));
    };
    let body: Vec<&str> = lines[start + 1..]
        .iter()
        .take_while(|line| !line.starts_with("## "))
        .copied()
        .collect();
    let entry = body.join("\n").trim().to_string();
    if entry.is_empty() {
        fail(&format!(
            "release-notes: empty section under {} in {history}",
            py_repr(heading)
        ));
    }
    Ok(entry)
}

fn sums_table(sums: &Path) -> Result<String> {
    let text =
        std::fs::read_to_string(sums).with_context(|| format!("cannot read {}", sums.display()))?;
    let mut rows = vec!["| File | SHA256 |".to_string(), "| --- | --- |".to_string()];
    for line in text.lines() {
        // `sha256sum` writes digest, two spaces, name. Anything else here means
        // the file is not the one `sha256sum --check` was going to read.
        let (digest, name) = line.split_once("  ").unwrap_or((line, ""));
        if digest.is_empty() || name.is_empty() {
            fail(&format!(
                "release-notes: unreadable line in {}: {}",
                sums.display(),
                py_repr(line)
            ));
        }
        rows.push(format!("| `{name}` | `{digest}` |"));
    }
    let name = sums
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    rows.push(format!(
        "| `{name}` | the list above, for `sha256sum --check` |"
    ));
    Ok(rows.join("\n"))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = paths::repo_root()?;

    let tagged = parse_tag(&cli.tag);
    let actual = cargo_version(&root, PACKAGE)?;
    if tagged != actual {
        fail(&format!(
            "release-notes: tag {} says {tagged}, but the source says {actual}. \
             Bump the version (VERSIONING.md step 1) or fix the tag; never release the mismatch.",
            cli.tag
        ));
    }

    if cli.package {
        println!("{PACKAGE}");
        return Ok(());
    }

    let title = format!("Desert Tooling {tagged}");
    if cli.title {
        println!("{title}");
        return Ok(());
    }

    let heading = format!(r"## \[{}\]", py_re_escape(&tagged));
    let entry = section(&root, HISTORY, &heading)?;
    if cli.changelog {
        println!("{entry}");
        return Ok(());
    }

    let mut parts = vec![
        entry,
        String::new(),
        "## Files".to_string(),
        String::new(),
        format!("{title} built from the tagged commit."),
    ];
    if let Some(sums) = &cli.sums {
        parts.push(String::new());
        parts.push(sums_table(sums)?);
    }
    println!("{}", parts.join("\n"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_matches_python_for_the_strings_these_messages_quote() {
        assert_eq!(py_repr("desert-tooling-v9.9.9"), "'desert-tooling-v9.9.9'");
        // The heading pattern is full of backslashes, and repr doubles them.
        assert_eq!(py_repr(r"## \[0\.6\.0\]"), r"'## \\[0\\.6\\.0\\]'");
        assert_eq!(py_repr("it's"), "\"it's\"");
    }

    #[test]
    fn re_escape_leaves_digits_alone() {
        assert_eq!(py_re_escape("0.6.0"), r"0\.6\.0");
        assert_eq!(py_re_escape("1.1"), r"1\.1");
    }

    #[test]
    fn first_section_stops_before_the_dependencies() {
        let manifest =
            "[package]\nversion = \"0.6.0\"\n\n[dependencies]\nanyhow = { version = \"1.2.3\" }\n";
        assert!(first_section(manifest).contains("0.6.0"));
        assert!(!first_section(manifest).contains("1.2.3"));
    }

    #[test]
    fn plugin_tag_supplies_the_version() {
        assert_eq!(parse_tag("desert-tooling-v0.6.0"), "0.6.0");
    }

    #[test]
    fn sums_table_names_the_sums_file_itself_last() {
        let dir = tempfile::tempdir().unwrap();
        let sums = dir.path().join("SHA256SUMS");
        std::fs::write(&sums, "abc123  DesertTooling-0.6.0.zip\n").unwrap();
        assert_eq!(
            sums_table(&sums).unwrap(),
            "| File | SHA256 |\n| --- | --- |\n| `DesertTooling-0.6.0.zip` | `abc123` |\n\
             | `SHA256SUMS` | the list above, for `sha256sum --check` |"
        );
    }
}
