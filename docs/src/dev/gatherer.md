# Gathering yields and catches

The Harvest worker installs the yield hooks before it scans for pickups.
The game can load gathering data during startup. Late installation would
miss the original amounts needed for live edits.

## Changing a gathering yield

1. `desert-core/src/gimmick.rs` finds the `gimmickinfo` loader and checks
   the stream layout. `desert-harvest/src/gatherer/hook.rs` accepts a whole
   table with the cursor at the record or a single record starting at zero.
2. The hook checks the record against the manager entry, looks up the
   family in `collect.rs` and reads the output blocks. It remembers the
   original amounts even at 1× so a later slider change has a baseline.
3. At load time it scales the minimum and maximum before the game parses
   the record. The game still decides which output to give.
4. After a settings change, `hook::reapply` validates the parsed layout
   against remembered records and pins loaded records while editing them.
   It calculates from the originals each time. Unloaded records receive
   the new rate on their next load.

A failed layout check can prevent live updates even if the loader works.
Check `[stat]` for load results and `[live]` after moving a slider.
`DryRun=1` previews changes and can leave earlier edits in place.

## Which code controls the amount?

- Gathering nodes, including Freshwater Clams and Tumbleweed, use the
  generated family table. Wells use Foraging but require manual collection.
  Change the classification rules or `crates/tools/extra-families.json`
  and regenerate with `gen-collect-names`.
- [Loose items and body loot](looter.md#ground-item-yield) use separate
  grant callbacks. A pickup prompt alone cannot identify the source.
- Harvest publishes `Pouches`, `Breakables` and its preview flag through
  `desert_core::drop_levers`. [Dispatch](dispatch.md) edits those rows.

## Catches

`gatherer/catch.rs` changes the count when the game grants a hand catch.
The hook checks the instructions at the catch site and reads the actor
register from them. Species data distinguishes bugs, fish and critters.
An unsupported catch site leaves gathering table edits independent.

## Diagnostics

For offline checks, use `just extract-tables`. To inspect the game's own
loader buffer, set `DumpTable=1` and `DryRun=1` under Harvest before launch.
A whole-table first load can produce `DesertTooling.gimmickinfo.bin`
beside the log. A single-record first load cannot produce a complete dump.
