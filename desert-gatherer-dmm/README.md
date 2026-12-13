# The Desert Gatherer

> **Superseded.** This pack is superseded by the gathering-yield subsystem of
> **DesertTooling.asi** (see [`../crates/desert-tooling`](../crates/desert-tooling)), which does the same thing in
> memory as the game loads its data, so no game file is modified and no rebase is needed after a
> game update. The pack is kept here for people who use DMM without an ASI loader. **Do not mount
> it together with the `.asi`**: both edit the same minimum/maximum quantities, and the two
> multiply on top of each other.

A DMM module pack for choosing independent 2x, 5x, or 10x gathering yields.

## Select your rates in DMM

Enable no more than ONE rate under each category:

- Foraging: 2X, 5X, or 10X
- Logging: 2X, 5X, or 10X
- Mining: 2X, 5X, or 10X
- Ore Nodes: 2X, 5X, or 10X

Categories are independent. For example, you can enable `Mining - 2X` and `Logging - 5X` together. Leave a category unchecked to keep its vanilla yield.

Do not enable two rates for the same category. They edit the same values and the last-applied option will win, just like the rate tiers in Enhanced Dispatch.

### Mining versus Ore Nodes

Crimson Desert stores mining-style resources in two separate internal gathering families:

- **Mining** targets the `collect_mine` family, including `mine_*` rocks and veins, cave and attached variants, and breakable stalactites.
- **Ore Nodes** targets the `collect_ore` family, including `ore_*` deposits, sulfur stone, and rare collectible stalactites.

These activities may appear similar in-game, but changing one family does not affect the other. Select the same multiplier for both Mining and Ore Nodes if you want all mining-style gathering increased consistently.

## Installation

1. Import or drag `DesertGatherer-DMM-1.8.zip` into Definitive Mod Manager.
2. Check the desired module(s), using at most one rate per category.
3. Mount mods.

The zip carries a `dmm_pack.json` at its root, so DMM shows the pack's own title and description on its card rather than the zip's folder name.

Disable DMM's built-in gathering multiplier preset if it is mounted; it edits the same game table and will conflict with these modules.

## What Version

This pack changes the minimum and maximum item quantities produced by genuine foraging, logging, mining, and ore collection nodes. It does not alter enemy loot, chests, fishing, skinning, quests, Abyss objects, artifacts, gates, or fast travel.

Version 1.12 (2026-12-13) adds all three Tumbleweed records to Foraging
on Steam build **27311695**. Each combined rate covers 297 records and
1,218 quantity edits. DMM mounting remains untested.

Version 1.11 (2026-12-13) adds all three Freshwater Clam records to Foraging
on Steam build **27311695**. Each rate now covers 294 records and 1,212
quantity edits across the four categories. DMM mounting remains untested.

Version 1.10 (2026-12-11) targets Steam build **27311695**. The game changed
the size of gimmick records. All twelve modules now use the new offsets.
The generator verified 291 records and 1,206 quantity edits per combined
rate against the installed archive. A DMM mount is still unverified.

Version 1.9 (2026-11-30) is for Crimson Desert Enhanced Steam build **27031466** (the update of 2026-11-30). It is 1.8 with the new build named: that update left the `gimmickinfo` table byte-for-byte unchanged (the same 17,018,417 bytes and sha256), so every module patches the same offsets with the same original and patched bytes as 1.8, and 1.8 also mounts on 27031466. Not mounted in DMM on this build yet.

Version 1.8 (2026-11-29) is for Crimson Desert Enhanced Steam build **26949954** (the update of 2026-11-28), generated from the game's own `gimmickinfo` table read straight out of its archives (17,018,417 bytes, sha256 `f183a204838aa67ccc1fc31d3130314eed679ebba43f8999b96d99545755cc14`, 14,218 records). It patches the same 291 records, the same output blocks and the same values as 1.7, **at new offsets**: that build moved every record's name out of the table body and changed the drop entry (below), so every patch offset moved. 1.7 and older write into the wrong bytes on 26949954, and DMM, which checks each change's original bytes at mount, will refuse them; use 1.8 on 26949954 and 1.7 only on 26636972. **1.8 mounts clean in DMM, with a DMM updated for this game version (which DMM calls 2.06).** Mounted 2026-11-29, the four 10X modules: `mount_log.txt` read `'desert-gatherer-dmm / Foraging - 10X' gimmickinfo: 674 change(s) read as 193 V3 edit(s) (made on game 2.06's own file layout)`, Logging 284 as 284, Mining 216 as 72, Ore Nodes 32 as 32, then `[RUNTIME_TABLE] gimmickinfo.pabgb: 581/581 applied, 291 record(s) changed, body 17531508 -> 17531508 bytes` and `[RUNTIME] done in 6.7s; 0 error line(s)`. **An older DMM skips every module**: with the `DMM.exe` dated 2026-11-17, from before the game update, the same pack logged `[RUNTIME_BYTES] 'Foraging - 10X' gimmickinfo: not applied (typed_blob_table: pabgh parse failed)` and the app said "made for an older game version, not applied. Needs an author update." That is DMM failing to read the build's new table header file, not the pack; update DMM and mount again. The 2X and 5X modules have not been mounted, and the yields the mounted pack gives in game have not been measured; the offsets and original values are checked against the game's file by the generator and by the plugin's own block walk.

Version 1.7 (2026-11-17) is 1.6 in a form DMM will mount on game 2.04: the same build 26636972, the same records, offsets and values. Since 2.04 the game signs its archive index, so DMM 4.5.0 and later no longer rewrite the game's files; a runtime plugin (`DmmRuntime.asi`) serves the modded table instead, and that route takes a byte patch only as a plain `offset` / `original` / `patched` change, which it reads against the game's own bytes at every mount. Through 1.6 every change also carried `entry` and `rel_offset`, DMM's keys for a change located relative to a record, and DMM 4.6.0 skips a module holding any of those: `mount_log.txt` says `[RUNTIME_BYTES] '<module>' gamedata/gimmickinfo.pabgb: inserts or record-relative changes, not applied`, and the app says `old byte-patch mod, not supported on 2.04. Needs a V3 version.` 1.7 drops both keys (the record's name stays, as `record_name`, which DMM ignores). **1.6 and older mount nothing on game 2.04; use 1.7.** It needs DMM 4.6.0 or later, which is the first to apply byte patches to the parts of a gimmick record these modules edit.

Version 1.6 was built against Crimson Desert Enhanced Steam build 26636972 (2026-11-16), from the game's own `gimmickinfo` table read straight out of its archives (17,664,283 bytes, sha256 `6527338db94b995f23bb8097c365c85b94454965e031d01429f032b77493e6da`, 14,218 records). It patches the same records with the same values as 1.4 and 1.5, but **at new offsets**: build 26636972 added one byte to every drop entry in the table, so each output block is 69 bytes where it was 68 and nearly every patch offset moved (below). Version 1.5 (and anything older) will write into the wrong bytes on 26636972; use 1.6 on that build, and 1.5 only on 26423880 or 26480954.

Version 1.4 was built against Steam build 26361232 (2026-11-02), from that build's table (17,621,227 bytes, sha256 `3aba0954725e6fc91ca490a5e1afde21357190d58aee112dc9944872ef26bf1b`, 14,210 records). The game build and the table were the same as 1.3's; what changed is where the record list comes from. Every module is now generated from the records the DesertTooling plugin multiplies, which `gen-collect-names` derives from the game's own records, so the pack and the plugin cover exactly the same nodes and the same output blocks:

- Foraging: 82 -> 97 records (322 -> 337 outputs). New: the water well (`gimmick_well_0001_parts01`), razor clams, rare rubber, the four wood and bamboo branch nodes, `docking_core_small` and the seven `seockcheong` nodes.
- Logging: 141 -> 142 records (141 -> 142 outputs). New: `gimmick_wood_firewood_0001`.
- Mining: 36 records, 108 outputs, unchanged.
- Ore Nodes: 16 records, 16 outputs, unchanged.

Every record 1.3 already patched is patched at the same offsets with the same values: 291 records, 603 output blocks and 1206 offsets per rate tier, against 1.3's 275, 587 and 1174.

Steam build 26423880 (2026-11-04) changed `gimmickinfo` only in place: the same 14,210 records, 254 of them with a same-size shift in string-pool offsets, and 3 armour drop boxes whose loot now names the re-keyed Goblin Merchant items; no gather node's yield changed in the catalogue. `just dmm-pack` on the 26423880 table regenerates every module and `VERIFICATION.txt` with identical offsets and values; only the build stamp, the pack version (1.5) and the hashes changed.

Steam build 26480954 (2026-11-06) changed 32 `gimmickinfo` records, puzzles, doors and devices with no output list; one of them grew 1,082 bytes, and every change sits past the last gather record, so no patch offset moved. `just dmm-pack` on the 26480954 table again regenerates every module and `VERIFICATION.txt` with identical offsets and values; only the build stamp and the hashes changed, and the version stayed 1.5, which was released for 26480954 on 2026-11-06.

Steam build 26949954 (2026-11-28) changed the table again, more deeply. A record no longer starts with its name (names moved to the table's header file; a record now opens with its key and its index in the table). In every drop entry the three condition keys became inline condition trees, one zero byte each when absent, so an output block is 59 bytes plus its conditions where it was a fixed 69; the 394 blocks of the 117 crop records carry a condition and are longer. No gather record, output block or vanilla value changed: 581 records and 904 blocks before and after, all with the same item, minimum and maximum. Because 1.7 had already shipped for 26636972, this is version **1.8**.

Steam build 26636972 (2026-11-13) changed the table's layout. Every drop entry gained a one-byte field after its enchant level, so each output block grew from 68 to 69 bytes, and every `gimmickinfo` record gained two optional lists, absent in all of them, which add two bytes. Nine records were added and one removed, none of them a gather node. The pack patches the same 291 records, the same output blocks and the same values as on 26480954; only the offsets changed. `just dmm-pack` regenerates every module and `VERIFICATION.txt`. Because 1.5 had already shipped for 26480954 at the old offsets, this is version **1.6**.

Version 1.3 targeted the same build 26361232. That build changed the table more than any before it: each record's header starts with its name and carries the key after it, and inside every record the output lists sit 120 to 320 bytes nearer the start of the record than in 1.2, so every list had to be found again rather than carried across. Version 1.2 targeted build 25477059; inside each record nothing had moved since 1.1, so that rebase changed only absolute offsets. Version 1.1 targeted build 25116796 and also applied unchanged on build 25246367. Version 1.0 targeted build 24994088. None of 1.0 to 1.2 applies on 26361232.

## Verified coverage

- Foraging: 103 records, 343 outputs, 686 scalar edits per rate option
- Logging: 142 records, 142 outputs, 284 scalar edits per rate option
- Mining: 36 records, 108 outputs, 216 scalar edits per rate option
- Ore Nodes: 16 records, 16 outputs, 32 scalar edits per rate option

## Regenerating for a new game build

Record positions move whenever the game updates, and DMM's automatic offset relocation only recovers some of them. The pack is not edited by hand: `dmm-pack` (`crates/tools/src/bin/dmm-pack.rs`) generates all twelve modules and `VERIFICATION.txt` from two inputs, the game's own `gimmickinfo` table and the `Foraging`, `Logging`, `Mining` and `Ore` rows of `crates/desert-core/src/collect.rs`. For every row it finds the record by key, checks the record's name, walks its output blocks exactly the way the plugin does, and writes each block's minimum and maximum times the rate (the two `u64`s past the block's inline conditions: +33 and +41 on a block with none since 26949954, +42 and +50 through 26636972). To regenerate:

1. `just extract-tables`. Writes the game's static-info tables out of its archives into `analysis/tables/`, where the pack oracle reads them. (`dmm-pack` itself reads the archives directly; `--tables analysis/tables` makes it read the extracted copies instead.) If the game update changed which records gather, run `gen-collect-names` first so `collect.rs` follows it: the pack takes its records from there.
2. `just test-game`. Its `multiply_reproduces_the_dmm_pack_edits` (in `crates/desert-core/tests/gimmick_real.rs`) runs the plugin's own `gimmick::multiply` against every record the committed pack names and asserts it edits exactly the pack's record-relative offsets with exactly the pack's values. Before regenerating, that says whether the block format the generator assumes (since 26949954 a 59-byte block plus its inline conditions, found by its fixed tail; a fixed 69 bytes on 26636972) still holds on this build; after it, that the new pack and the plugin agree.
   - **The table is a precondition: if `analysis/tables/` is empty the oracle passes by skipping**, printing a banner saying it did not run and proved nothing. Do not read that `ok` as a check.
   - If it fails on a mismatch, the block format likely changed. Only then is it worth decompiling the loader to see what moved.
3. `just dmm-pack --dry-run`. Builds everything in memory, prints per-category coverage against the published pack and the full `VERIFICATION.txt`, and writes nothing. The build id comes from `steamapps\appmanifest_3321460.acf` (`CD_APPMANIFEST`, or `--build ID`); there is no fallback.
4. `just dmm-pack`. Writes the twelve modules and `VERIFICATION.txt`. It checks every row and every module before writing any, so a row whose record is missing, renamed or pays no output block writes nothing at all, and so does an overlap between two categories (which would make mixing rates unsafe).
5. Diff the result (`git diff --stat desert-gatherer-dmm`). Records already in the pack should only move offsets; records added or removed should be the ones `collect.rs` added or removed. Then bump the pack version in `dmm_pack.json`, rerun `just dmm-pack` (it stamps that version into every module), run `just sync-versions`, and update the paragraph under "What Version" above, which is also the release notes.
