# Checking a game update

Use the installed executable and tables from the same Steam build. The
[tools guide](../repo/tools/index.md) lists path overrides and generators.

## Inspect the new files

```sh
just retarget report
export CD_TABLES="$(mktemp -d)"
just extract-tables --out "$CD_TABLES"
```

Keep the previous extraction for comparison. A clean report covers the
executable checks. Table layouts and behavior in a loaded save still
need separate checks.

1. Review changed signatures, table accessors and loader checks. Use
   `just retarget triage` and `just retarget census` to narrow down failures.
   A unique match alone cannot establish that a function still does the
   same job.
2. Review the actor manager and event checks in
   `desert-harvest/src/looter/native.rs`. On builds without type names,
   the player and logout routines must agree on the client. Coordinates
   can work while pickup, catch or skinning checks fail independently.
   Check the gathering grant, catch count, ground stack reader and
   loose item grant for Item Limits.
   For Nearby NPCs, check both the Trust reader and the change event.
3. Check the gathering header, output lists and all generated tables.
   Review the [mission layout](dispatch.md#mission-layout) and test
   both the raw records and their in-memory representation.
4. Update measured expectations in `crates/tools/src/bin/retarget/expect.rs`,
   the relevant generator checks and the real-file tests. Review the
   hashes for `crates/tools/fixtures/<build>.sha256` and update
   `paths::CALIBRATED_BUILD`. The [version checks](../repo/VERSIONING.md)
   also compare the player guide and status card.
5. Run `just verify` on the new files. It runs `gen-trust --check` to
   compare the eligible people, pets and special mounts and how their
   Trust records are identified. It also compares the item keys for
   gathering nodes and catches with the Item Limits catalogue.
   Run `just tools-check-game` with
   the matching local inputs and built plugin. Investigate mismatches
   before accepting new reference values.

## Confirm in game

Start with a fresh session in the [log](../using/log.md). Check that the
loaders actually see records and that the banking checks resolve. Load a
save and try a manual gather, F9, automatic gathering and a catch. Compare
a receipt with the inventory change.

Move a yield slider, then restore it. Change a mission setting and reward
rate, then disable and re-enable Dispatch. Check the live summaries, costs
and results. Record which checks ran offline, at the menu or in a save.
Update [Current state](current-state.md) with the latest evidence.
