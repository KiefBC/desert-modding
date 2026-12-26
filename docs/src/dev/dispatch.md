# Dispatch missions and rewards

Dispatch edits two kinds of game data. `FactionNode` holds the missions.
`dropsetinfo` holds reward amounts, including separate rows for the
Harvest settings `Pouches` and `Breakables`.

## Load and reload

1. `crates/desert-dispatch/src/scan.rs` reads the settings and installs
   both loader hooks at startup. When Dispatch is off, the hooks return
   immediately. Records loaded while off may need to reload before the
   plugin can edit them.
2. `hook.rs` checks the manager entry, stream bounds and key. It accepts
   a whole table or one record. `desert_core::dispatch_walk` must reach
   the exact end of a targeted record before `patch.rs` can change it.
   `remember.rs` keeps the original values for later edits.
3. When a setting changes, `apply.rs` edits the affected loaded records
   and the worker repeats the pass to catch loads in progress. Before each
   mission write it checks the pin, keys, counts, pointers and expected
   value. A mismatch stops further writes to that mission. Earlier writes
   may already have succeeded.

## Settings

| Setting | What changes |
| --- | --- |
| `Speed` | Divide the middle step's duration, with a minimum of one tenth of an in-game hour. |
| `MaterialReduction` | Reduce food, timber, stone and weapons from their original amounts. Round remaining costs up. |
| `NoSkillRequirement` | Clear the required skill with key `0` in the load buffer and index `0xFFFF` in memory. Keep the bonus skill. |
| `AnyOperatorCount` | Set the minimum to one worker. Zero would require every worker at the node. |
| `Rewards` | Scale both ends of the reward range, skipping kind 13. |
| `Pouches`, `Breakables` | Scale kind 0 entries in the exclusive rows selected by `just gen-dropsets`. Both subsystems must be enabled. |

Dispatch preview skips live writes and restoration for missions and rewards.
Harvest preview independently controls pouches and breakables. Turning
a subsystem off requests the original amounts outside preview.

## Material costs

The loader keeps the original counts and item keys in order. A supported list
has one to five unique keys in 11–15, positive amounts and no alternate
gimmick, character, coupon or enchant fields. The percentage applies only
to keys 12–15. Subtract the whole-unit part of the discount from each original
amount. This rounds the remaining cost up and avoids compounding.

A material-only change schedules a separate pass over loaded missions. The
worker resolves each parsed item index through `iteminfo` and checks the
entire vector against a single possible previous percentage. Both paths
verify the amounts before writing. A refused write triggers a best-effort
rollback while the original list and item identities still hold. A live pass
reports a partial edit if recovery cannot be verified.

## Diagnostics

Check `[hook]` for parse failures and `[live]` for skipped writes.
The mission and reward summaries describe the records seen so far.
The loader validates each record before the summary is available.
`[banking]` reports the game's deferred reward and surplus-worker switches.
`DumpBuffs` enables a separate read-only report. `DumpRaw` has no effect.

## Mission layout

Each dispatch mission is a `FactionScheduleInfo` inside a `FactionNodeInfo` record.
Build 27471360 replaced the inline localized `operationName` with a four-byte key.
Both the plugin and the dropset generator read that key before the two-byte group.
In memory the game stores the resolved name index at `+0x6C` and the group at
`+0x6E`. Mission entries shrank from `0x128` to `0x100` bytes. The node still
holds the list at `+0xC8` and its count at `+0xD0`. The Windows live-edit test
targets the second mission to catch errors in the entry size.

### Checking the mission layout after an update

Run these commands inside `nix develop` with a fresh extraction. The full
verification recipe also requires the reviewed hashes for that build.

```bash
export CD_TABLES="$(mktemp -d)"
just extract-tables --out "$CD_TABLES"
CD_REQUIRE_TABLES=1 cargo test --locked --release \
    --target x86_64-unknown-linux-gnu -p desert-core -p desert-dispatch \
    --test dispatch_walk_real --test banking_real --test patch_real -- --ignored --nocapture
```

On build 27471360 all 1,120 nodes must parse, including 705 nodes with 939 missions.
The executable tests check the game's field reads, mission stride, loader prologues
and banking gates. The table tests check edits against copies of the archived records.
