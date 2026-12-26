//! Verify Trust eligibility and identity against the extracted game tables.
//! Only regenerating English names requires the local catalogue exports.
use anyhow::{ensure, Context, Result};
use desert_tools::{paths, staticinfo};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

// Named CharacterInfo on 27471360. tribeInfoWrapper is 46 bytes into
// gen-species' CHAR_LAY, after the 8-byte prefix and 81 bytes of fields.
const TRIBE_INFO: usize = 8 + 81 + 46;
// The u8 mercenaryInfo key follows npcInfo.
const MERCENARY_INFO: usize = 8 + 81 + 140;
const PEOPLE: usize = 4203;

// A character is humanoid if its tribe or an ancestor has isHumanoid set.
// These are the fields used by the local NPC catalogue, relative to the
// start of the fields after the TribeInfo prefix.
fn tribes(tables: &Path) -> Result<BTreeMap<u32, (bool, u32)>> {
    let mut tribes = BTreeMap::new();
    for r in staticinfo::read_from_dir(tables, "tribeinfo")?.rows()? {
        let data = r.bytes.get(r.fields..r.fields + 25).context("short TribeInfo")?;
        let parent = u32::from_le_bytes(data[21..25].try_into()?);
        ensure!(data[10] <= 1, "invalid isHumanoid at {}", r.key);
        tribes.insert(u32::try_from(r.key)?, (data[10] == 1, parent));
    }
    Ok(tribes)
}

fn humanoid(tribes: &BTreeMap<u32, (bool, u32)>, mut key: u32) -> Result<bool> {
    for _ in 0..=tribes.len() {
        if key == 0 {
            return Ok(false);
        }
        let &(human, parent) = tribes.get(&key).with_context(|| format!("unknown tribe {key}"))?;
        if human {
            return Ok(true);
        }
        key = parent;
    }
    anyhow::bail!("cycle in tribe ancestry at {key}")
}

fn main() -> Result<()> {
    let root = paths::repo_root()?;
    let tables =
        std::env::var_os("CD_TABLES").map(Into::into).unwrap_or_else(|| root.join("analysis/tables"));
    let table = staticinfo::read_from_dir(&tables, "characterinfo")?;
    let kinds = staticinfo::read_from_dir(&tables, "mercenaryinfo")?
        .split()?
        .into_iter()
        .map(|r| Ok((u8::try_from(r.key)?, r.name)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let tribes = tribes(&tables)?;
    let check = std::env::args().any(|a| a == "--check");
    let path = root.join("crates/desert-harvest/src/looter/trust/names.rs");
    let mut roster = BTreeMap::new();
    let (mut pets, mut mounts) = (0, 0);
    let mut npc_records = BTreeMap::new();
    for r in table.split()? {
        // Named header, key and staticInfoIndex, followed by the 64 flags.
        let data = table.body.get(r.offset..r.end).context("missing record")?;
        ensure!(
            data.starts_with(&(r.key as u32).to_le_bytes())
                && data.get(4..8) == Some(&(r.index as u32).to_le_bytes()[..]),
            "unexpected character prefix"
        );
        let flags = data.get(8..72).context("missing flags")?;
        let kind = *data.get(MERCENARY_INFO).context("missing mercenaryInfo")?;
        ensure!(matches!(kind, 0 | 0xff) || kinds.contains_key(&kind), "unknown mercenaryInfo at {}", r.key);
        if flags[49] == 3 {
            continue;
        }
        let key = u32::try_from(r.key)?;
        let tribe = u32::from_le_bytes(data[TRIBE_INFO..TRIBE_INFO + 4].try_into()?);
        let human = humanoid(&tribes, tribe)?;
        if human {
            npc_records.insert(key, (r.name, flags));
        }
        if flags[39] != 1 {
            continue;
        }
        if !human {
            // isEnableFriendly alone would include fish and unrelated actors.
            if flags[10] != 1 || flags[49] != 2 || flags[0] != 0 {
                continue;
            }
            match kinds.get(&kind).map(String::as_str) {
                Some("Pet") => pets += 1,
                Some("Vehicle_Special") => mounts += 1,
                _ => continue,
            }
        }
        ensure!(
            flags[60] <= 1 && roster.insert(key, flags[60] == 1).is_none(),
            "invalid or duplicate Trust character at {key}"
        );
    }
    ensure!((pets, mounts) == (229, 47), "review the animal roster ({pets} pets, {mounts} mounts)");
    let people = roster.len() - pets - mounts;
    ensure!(people == PEOPLE, "review the humanoid roster ({people} keys)");

    let english_path = root.join("analysis/strings/character.eng.tsv");
    let npc_path = root.join("analysis/npcs/npcs.tsv");
    if check {
        let source = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        check_keys(&source, &roster)?;
    }
    if check && !english_path.try_exists()? && !npc_path.try_exists()? {
        println!("Trust keys and identity flags match. Local English name exports are absent.");
    } else {
        let english =
            fs::read_to_string(&english_path).with_context(|| format!("read {}", english_path.display()))?;
        let input = fs::read_to_string(&npc_path).with_context(|| format!("read {}", npc_path.display()))?;
        let out = render(&roster, &npc_records, &english, &input)?;
        if check {
            ensure!(fs::read_to_string(path)? == out, "stale Trust roster or names");
        } else {
            fs::write(path, out)?;
        }
    }
    println!("Nearby Trust roster includes {people} people, {pets} pets and {mounts} special mounts");
    Ok(())
}

const HEADER: &str = "// Generated by crates/tools/src/bin/gen-trust.rs. Sorted by CharacterInfo key.\n\
                     pub(super) const NPCS: &[(u32, &str, bool)] = &[\n";

// Clean checkouts have no localised strings. Match each generated row in
// order against the game's key and uniqueness flag, leaving only the name.
fn check_keys(source: &str, roster: &BTreeMap<u32, bool>) -> Result<()> {
    let body =
        source.strip_prefix(HEADER).and_then(|s| s.strip_suffix("];\n")).context("invalid Trust roster")?;
    let mut rows = body.lines();
    for (key, unique) in roster {
        let label = rows
            .next()
            .and_then(|s| s.strip_prefix(&format!("    ({key}, \"")))
            .and_then(|s| s.strip_suffix(&format!("\", {unique}),")));
        ensure!(label.is_some_and(|s| !s.trim().is_empty()), "stale Trust roster at {key}");
    }
    ensure!(rows.next().is_none(), "extra entries in Trust roster");
    Ok(())
}

fn render(
    roster: &BTreeMap<u32, bool>,
    records: &BTreeMap<u32, (String, &[u8])>,
    english: &str,
    input: &str,
) -> Result<String> {
    let mut labels = BTreeMap::new();
    for line in english.lines().skip(1) {
        let mut columns = line.splitn(3, '\t');
        let key = columns.next().context("missing character key")?.parse::<u32>()?;
        if columns.next() == Some("0x30") {
            let label = columns.next().context("missing character name")?;
            ensure!(labels.insert(key, label).is_none(), "duplicate character name at {key}");
        }
    }
    let mut people = BTreeMap::new();
    let mut lines = input.lines();
    let header: Vec<_> = lines.next().context("missing NPC header")?.split('\t').collect();
    for line in lines {
        let row: BTreeMap<_, _> = header.iter().copied().zip(line.split('\t')).collect();
        let field = |k: &str| row.get(k).copied().context("missing NPC column");
        let key = field("key")?.parse::<u32>()?;
        let (name, flags) = records.get(&key).with_context(|| format!("unknown NPC key {key}"))?;
        let enabled = field("accepts_gifts")?.parse::<u8>()?;
        let unique = field("unique")?.parse::<u8>()?;
        ensure!(
            field("record")? == name
                && enabled <= 1
                && unique <= 1
                && flags[39] == enabled
                && flags[60] == unique,
            "stale NPC catalogue at {key}"
        );
        if enabled == 1 {
            let label = field("name")?;
            ensure!(people.insert(key, label).is_none(), "duplicate NPC {key}");
        }
    }
    ensure!(people.len() == PEOPLE, "incomplete NPC catalogue");
    let mut out = String::from(HEADER);
    for (key, unique) in roster {
        let label =
            people.get(key).or_else(|| labels.get(key)).with_context(|| format!("missing name at {key}"))?;
        ensure!(!label.trim().is_empty() && !label.contains(char::is_control), "invalid name at {key}");
        writeln!(out, "    ({key}, {label:?}, {unique}),")?;
    }
    out.push_str("];\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humanoid_ancestry_rejects_broken_chains() {
        let tribes = BTreeMap::from([(1, (true, 0)), (2, (false, 1)), (3, (false, 0)), (4, (false, 4))]);
        assert!(humanoid(&tribes, 2).unwrap());
        assert!(!humanoid(&tribes, 3).unwrap());
        assert!(humanoid(&tribes, 4).is_err());
        assert!(humanoid(&tribes, 5).is_err());
    }

    #[test]
    fn checks_every_key_and_identity_flag_without_private_catalogues() {
        let roster = BTreeMap::from([(451, true), (1000368, false)]);
        let person = "    (451, \"Delkin\", true),\n";
        let dog = "    (1000368, \"Brown Dog\", false),\n";
        let source = format!("{HEADER}{person}{dog}];\n");
        check_keys(&source, &roster).unwrap();
        for stale in [
            source.replace("451", "452"),
            source.replace("false", "true"),
            source.replace(dog, ""),
            source.replace(dog, &dog.repeat(2)),
            source.replace("Brown Dog", ""),
        ] {
            assert!(check_keys(&stale, &roster).is_err());
        }
    }
}
