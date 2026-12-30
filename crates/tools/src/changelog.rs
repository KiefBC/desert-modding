//! The version check and release workflow must accept the same changelog entries.

use anyhow::{ensure, Result};
use time::{format_description, Date};

/// Return the notes for this version, ignoring a separate `## [Unreleased]` section.
/// A missing version and an unfinished entry have different fixes.
pub fn entry(text: &str, version: &str) -> Result<Option<String>> {
    let heading = format!("## [{version}]");
    let mut lines = text.lines();
    let Some(line) = lines.find(|line| line.starts_with(&heading)) else {
        return Ok(None);
    };

    let body = lines
        .take_while(|line| !line.starts_with("## "))
        .collect::<Vec<_>>()
        .join("\n");
    let notes = body.trim();
    ensure!(!notes.is_empty(), "empty section under `{heading}`");

    let format = format_description::parse_borrowed::<2>("[year]-[month]-[day]")?;
    let date = line[heading.len()..].trim_end().strip_prefix(" - ");
    ensure!(
        date.is_some_and(|s| s.len() == 10 && Date::parse(s, &format).is_ok()),
        "expected `{heading} - YYYY-MM-DD` with a valid release date, found `{line}`"
    );
    Ok(Some(notes.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_and_other_versions_stay_out_of_release_notes() {
        let text = "## [Unreleased]\r\n\r\n- draft\r\n\r\n\
                    ## [1.2.3] - 2024-02-29\r\n\r\n### Added\r\n\r\n- shipped\r\n\r\n\
                    ## [1.2.2] - 2024-02-01\r\n\r\n- old\r\n";
        assert_eq!(
            entry(text, "1.2.3").unwrap().unwrap(),
            "### Added\n\n- shipped"
        );
        assert_eq!(entry(text, "1.2.4").unwrap(), None);
    }

    #[test]
    fn a_placeholder_or_invalid_date_cannot_borrow_a_later_heading() {
        for suffix in [
            "",
            " - Unreleased",
            " - 2026-02-29",
            " - 2026-1-2",
            " - 2026-12-30 draft",
        ] {
            let text = format!("## [1.2.3]{suffix}\n- draft\n## [1.2.2] - 2026-01-01\n- old");
            assert!(entry(&text, "1.2.3").is_err(), "{suffix}");
        }
    }
}
