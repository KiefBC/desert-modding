# Changelog

All notable changes to Desert Tooling. The format is [Keep a
Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows [Semantic
Versioning](https://semver.org/).

Desert Tooling is the merge of three plugins that shipped separately up to 0.2.0: Desert Looter,
Desert Gatherer and Desert Overlay. Their histories are kept below the 0.3.0 entry, one section
each, because the code did not change when they became subsystems and the reasons behind it are
still the reasons. Only `## [x.y.z]` headings name a release of *this* package.

## [0.21.0] - 2026-12-30

Steam build **27471360**. Close the game and replace only
`DesertTooling.asi`. Keep your INI and saved item limits.

- **Desert UI** is now the only in-game menu. Press **Insert**, then use
  the sidebar or **Tab** to change pages. Drag the title bar to move it.
- Your saved theme now chooses the accent colour. The menu uses embedded
  fonts and ignores any old `Font=` path. `Scale` and `FontSize` still
  control the size of the panel.

## [0.20.0] - 2026-12-30

Steam build **27471360**. To upgrade, close the game and replace only
`DesertTooling.asi`. Keep your existing INI and any saved item limits.

- **Nearby NPCs** lets you adjust Trust for people and pets. Set the
  search radius from 1 to 25 metres. Special mounts still need in-game
  testing. Move a slider and select **Apply**. **Trust changes can
  persist in your save after removing the mod.** Make a separate save
  before editing.
- **Item Limits** lets you set bag limits for 263 items. Automatic
  gathering and catches take only what you still need and resume when
  you use some. Set a limit of zero to skip an item. Rules are saved
  across game saves in `DesertTooling.limits`.
- Auto-loot leaves loose stacks intact if taking the whole stack would
  exceed your limit. With a limit of 25 Peonies, you can gather 25 from
  plants while a dropped stack of 358 stays on the ground. You can still
  pick it up by hand. Manual pickups, skinning and body loot can exceed
  your limits.

Press **Insert** to open both new tabs in the standard ImGui menu.
Desert UI remains an optional preview for source builds.

## [0.19.3] - 2026-12-18

Steam build **27471360**. You can keep your existing `DesertTooling.ini`.

### Fixed

- Restored Dispatch speed, material costs, skill requirements and worker
  counts after the game update changed how it stores missions. In-game
  testing covered all 939 missions and 221 reward tables, including turning
  Dispatch off and back on from the menu.
- Fixed misleading DX12 errors when the game resizes its window on a
  different thread. The safety check now appears only in debug logs.
  If a resize or swap-chain creation fails, the log includes the DX12
  error code.

## [0.19.2] - 2026-12-13

Steam build **27311695**, desert-core 0.16.2 and desert-harvest 0.12.2.

- Retired the standalone Desert Gatherer pack. Unmount it and disable
  DMM's built-in gathering multiplier before using Desert Tooling. DMM's
  ASI tab still works for installing the plugin.
- Added all three Tumbleweed variants to Foraging. Enable **Auto gather**
  and **Foraging** for automatic pickup. The Foraging multiplier controls
  the yield. Full-bag checks respect the 50-item stack limit.
- The player confirmed the plugin works in game on Steam build **27311695**.
  The automated checks cover all 300 gathering records, including the six
  Freshwater Clam and Tumbleweed variants.

## [0.19.1] - 2026-12-13

Steam build **27311695**, desert-core 0.16.1 and desert-harvest 0.12.1.

- Added all three Freshwater Clam variants to Foraging. The Foraging rate
  scales the quantity. Enable Auto gather and Foraging to collect them.
  Full-bag checks respect the 100-item stack limit.

## [0.19.0] - 2026-12-13

Steam build **27311695**, desert-core 0.16.0 and desert-dispatch 0.7.0.

- Added Dispatch `MaterialReduction` (0–99%, default 0%). Lowers required
  camp food, timber, stone and weapons, rounding up to whole units. Camp
  Funds stay unchanged. Works independently of speed, workers, skills and
  rewards. Costs recalculate from the original amounts on each change.
- Tested offline against all 939 missions. The player confirmed the material
  slider in game at 47% on build 27311695.

## [0.18.0] - 2026-12-13

Steam build **27311695**, desert-harvest 0.12.0.

- Added the independent Harvest `GroundItems` slider (1–100×, default 1×).
  Eligible loose food and materials scale on pickup, up to one normal stack.
  Items carrying an inventory ID, gear, currency and quest items stay unchanged.
  Confirmed in game at 10× on build 27311695.

## [0.17.2] - 2026-12-11

Steam build **27311695**. Test build with desert-core 0.15.2 and desert-harvest 0.11.1.
Reached the menu on 2026-12-11. The log confirmed 197 gather records patched, 939 missions
read and 324 drop rows remembered. In a loaded save on 2026-12-12, the player verified
gathering yields, Dispatch speed and rewards, automatic catches and flower pickups.
The retry pause, inventory recheck and paired write recovery were tested offline.

- Recognize all 141 lazy table accessors and distinguish whole-table reads in the tools.
- Decode the revised condition IDs and random-box conditions. Regenerate reward row
  indices and preserve all 1,194 quest item keys across the new storage folders.
- Restore player coordinates, auto-loot and auto-gather on builds without actor
  type names. Verify the client, actor components and event builders independently.
  Coordinates keep updating if pickup checks fail.
- Remove the **Unarmed nodes** checkbox. Each gathering category now includes
  nodes without an interaction prompt. Old `GatherUnarmed` values are ignored.
- Keep auto-gather running when a pickup gets stuck. After three attempts,
  auto-gather and F9 skip that individual target for 30 seconds. Only sent
  events count. A matching catch grant stops retries while the actor lingers.
- Clear ownership refusals when the actor disappears, its ID is reused or
  the world changes. Retry an inconclusive ownership check after 30 seconds.
- Recheck mission and step arrays and the planned field value before each
  live Dispatch edit. Skip further edits to the mission on a mismatch.
- Format gathering edit details only when the hook logs them.
- Read item grants from the existing HUD notification callback on 27311695.
  Learn a yield only for a matching output after a gather request. The
  executable and replay checks passed offline. Live quantities remain unverified.
- Recheck inventory before sending. Stop above capacity and enforce item
  limits on existing stacks when full. Scope learned yields to the game build.
- Verify paired harvest and dispatch amounts after writing. If the second
  write fails, restore the first when the same record still holds our change.

## [0.17.1] - 2026-11-30

Game build **27031466** (the Steam update of 2026-11-30). Re-targeted offline and launched once on
2026-11-30, **to the main menu only**: every hook, signature and table slot resolved, the yield
multipliers patched the gathering table as the game loaded it, and dispatch read every mission and
reward row correctly. Nothing that needs the world (looting, gathering, catches) has run yet. A PATCH with no change in behaviour: the plugin finds everything by content, and
on this build everything it looks for is still there. All 13 code signatures hit once (12 of them
0xF0 to 0x110 lower than on 26949954, `item_log` unmoved), the table accessor chain is unchanged
(139 getters, 139 accessors, the same manager layout and stream fill, the `gimmickinfo` loader
still at `+0x3E7730`), and the gathering, dispatch and drop tables the plugin edits
(`gimmickinfo`, `factionnode`, `dropsetinfo`) are byte-identical to 26949954's. Only four data
tables changed (`characterinfo`, `gimmickgroupinfo`, `iteminfo`, `stringinfo`), and none of the
tables generated from them gained, lost or reclassified a row. 0.17.0 runs on this build as it is;
this release only says so. `docs/findings/2026-11-30-build-27031466-retarget.md` is the record.

### Changed

- **Supported game build 27031466**, up from 26949954. Nothing to change in your ini.

Game build **26949954** (the Steam update of 2026-11-28). **Seen in game 2026-11-29, on its
second launch**: everything below was first checked offline against the new exe and the new
archives. On the first launch that day every hook installed, every signature and table slot
resolved and nothing crashed, but the yield multipliers and the dispatch levers changed nothing
(see "Fixed" below). The fix was made the same day, inside this still-unreleased version, and the
second launch showed it working: `[stat] records seen 14218, stream unread 0, headers unparsed 0,
key mismatches 0, gather records recognised 294, patched 294, scalars written 1212`, a moved
slider rewriting the loaded records, auto-gather catching ten critters and three fish with the
catch multipliers applied, and the dispatch hooks reading all 1120 mission records and all 324
drop-table rows they own with no walk failed. The status card says `working`. **Not seen in game
on this build**: any dispatch edit (every `[Dispatch]` lever, `Pouches` and `Breakables` were at
1), a counted gather yield, `Hunting`, `LootLogQuest`, `DumpTable`, and a record being freed and
reloaded; `LogReceived` still prints nothing. 0.16.2 does nothing useful on this build: no table is found by
name, three looter hooks cannot find their code, and every record layout it reads has moved.
A MINOR, because `[Dispatch] Enabled=0` means something different and `DumpTable` is untested;
no key is added and nothing you have set changes.

This update rewrote how the game stores and loads its data tables. A record can now be loaded on
demand, one at a time, and freed 30 seconds after its last use (at launch the game still reads
each table whole, which the first launch showed and the offline work had missed, and no record has yet been seen freed or reloaded); the table header files carry each
record's name and size; records no longer start with their name; and the parsed layouts of 199
record classes moved. `docs/findings/2026-11-29-build-26949954-retarget.md` is the record.

### Changed

- **Supported game build 26949954**, up from 26636972.
- **Dispatch edits records as the game loads them.** The mission levers (`Speed`,
  `NoSkillRequirement`, `AnyOperatorCount`, `Rewards`) and the `[Harvest]` `Pouches` and
  `Breakables` levers used to rewrite parsed records from the plugin's own thread, which relied on
  a table being parsed once per session. They now patch each `FactionNode` and `dropsetinfo` record
  in the bytes the game is about to parse, through two hooks on those tables' record loaders, the
  way the yield multipliers always have. A record is edited only when a full walk of it ends
  exactly on its last byte, which replaces the old census-based write gate. A lever moved
  mid-session is re-applied to whatever is loaded at that moment and reaches everything else at
  its next load.
- **`[Dispatch] Enabled=0` no longer means "nothing is read".** The two hooks are installed at
  launch either way, because an inline hook cannot be installed safely later, and return at once
  while `Enabled=0`. Turning it back on takes effect for every record loaded afterwards.
- **The dispatch census is cumulative.** Missions and reward rows are logged as the game loads
  them, not in one pass at startup, and the condition histogram counts condition types where it
  counted `conditioninfo` keys (the game now stores a mission's conditions inside the mission).
- **The yield hook reads a record loaded on its own as well as one inside a whole table.** The
  game reads the whole `gimmickinfo` table at launch, as before, and can reload a single record
  after freeing it; either way the record passes through the hook and is multiplied. The `[stat]`
  line's counts are of loads, so `recognised` and `patched` can grow over a session where a
  record is reloaded. No reload was seen on either launch: the counts settled at `records seen
  14218`, `recognised 294` and `patched 294` after the launch read and did not move again.
- **Live re-apply pins a record before writing it.** The game can free a parsed record at any
  time now, so the yield and dispatch re-apply passes first push the record's expiry out, wait
  50 ms and write only if it is still there. Seen in game for yields (`[live] re-applied
  Foraging=9 ...: 97 records rewritten, 197 unchanged, 0 not loaded, 0 skipped; 674 scalars
  written`, with `[live] parsed layout: key +0x8, list +0x128 -> +0x0, count +0x128 -> +0x8,
  entry 16, block item +0x80, min +0x38, max +0x40`, the layout derived offline for this build);
  no record was freed during a pass, and the dispatch pass has not run in game.
- Gimmick, item and species names come from the table manager's entries, since parsed records no
  longer carry them.
- Three looter signatures re-derived (`own_check_site`, `loot_grant`, `item_log`); the item-log
  filter reads the item type at `+0x38` and the tier at `+0x3A`.

### Fixed

- **Yields and dispatch levers did nothing on the first launch of this version (2026-11-29).**
  Both loader hooks were written to accept only a stream holding one record (cursor 0, size equal
  to the record's). At launch the game still parses `gimmickinfo`, `FactionNode` and
  `dropsetinfo` whole through the same loaders, out of one stream over the table body with the
  cursor at the record's file offset, so every record was refused: `[stat] records seen 14218,
  stream unread 14218 ... patched 0`, `[gimmick] WARN no record stream read in 1000 records`,
  `[hook] stat FactionNode: records seen 1120, stream unread 1120`, nothing remembered and a live
  re-apply of `0 records rewritten`. Both guards now accept either shape and read the record at
  the cursor. New log lines: `[gimmick] first record stream read: <one record per load | whole
  table, cursor at the record's offset> (idx N, cursor 0x.., stream size 0x.., record size
  0x..)` and `[hook] <table> first record stream read: ...`; the refusal now reads `... is
  neither a one-record stream (cursor 0, size 0x..) nor a whole-table one (cursor at ... offset
  0x..); not patching ...`; the stream-layout line says `one record per load through this
  accessor, cursor 0`, and a whole-table fill there is no longer a `WARN`. Seen in game on the
  second launch: all three tables read `first record stream read: whole table, cursor at the
  record's offset (...)`, `stream unread 0`.
- **Auto-gather no longer fails silently.** On the first launch it logged nothing at all (cause
  not established). It now logs `[gather] auto: no scene: <reason>` (at most every 30 s) when it cannot
  read the scene, and under `Debug=1` `[gather] auto: nothing eligible in N m (N on cooldown):
  <why>; N actors in the scene`. On the second launch it said `no scene: eid map rejected` once,
  while the world was still loading, and then gathered.
- **The item-log debug line names the item's key.** Under `Debug=1` it printed `key=?` on this
  build; the key is now read off the table manager's entry. Not yet seen in game.

### Removed

- `[Dispatch] DumpRaw` is accepted and does nothing.

### Not tried on this build

- **`DumpTable`.** The game reads the whole table at launch on this build too, so with
  `DryRun=1` the copy should be taken as before; the startup line says `[ini] DumpTable=1 with
  DryRun=1: the table body is copied when the game loads it at boot (not tried on this build;
  ...)`. If the first load the plugin sees holds one record, it writes nothing and says so once.
  `just extract-tables` reads the same bytes from the archives.

## [0.16.2] - 2026-11-16

Game build **26636972** (the Steam update of 2026-11-13). **Seen in game on 2026-11-16**, over
two launches: every hook installed, the yield multipliers patched every gather record at load
and the live re-apply rewrote them when a slider moved, both dispatch verdicts read right, and,
after the catch fix below, 40 of 40 bug and fish catches at x10 paid x10. Nothing you set changes and there is no new key, so a
PATCH. 0.16.1 on this build installed some hooks and then did nothing useful: the yield
multipliers patched no record, the dispatch levers and the looter's table reads found no table,
and three of the looter's hooks (Hunting, the item-log filter, the steal check) and the
`[banking]` line could not find their code.

### Changed

- **Supported game build 26636972**, up from 26480954 (`docs/findings/2026-11-13-build-26636972-retarget.md`,
  local). Unlike the last two updates this one changed how the game reaches its data tables, so
  the plugin needed new code, not only re-pinned figures:
  - **The table lookup moved.** Each table used to be reached through one block of code that
    loaded the table's manager and named the table; the game now splits that into a small getter
    (which loads the manager) and a separate function (which names the table and loads its
    records). The plugin finds all 151 tables through the new pair, by content as before.
  - **The table manager changed shape.** The record count moved, and the record offsets and the
    loaded records now share one array of 24-byte entries instead of two arrays. Every reader in
    harvest and dispatch now goes through one place (`desert_core::manager`), and three tables
    the plugin never uses, which the game lays out with 32-byte entries, are refused rather
    than misread.
  - **The gathering table's output blocks grew by one byte** (69 where they were 68): every
    drop entry gained a field. The yield multipliers walk the new size; they find the same 581
    output lists and 904 blocks, and the same 294 gather records, as on 26480954.
  - **The record loader's first instructions changed**, so the hook now takes 15 bytes, not 12.
  - **Five code patterns were re-derived**: the loot grant (Hunting), the item-log line builder,
    the steal check's call site and the two `[banking]` reads. All 13 still hit exactly once.
    The Hunting hook takes 13 bytes now (it was 15).
  - **The catch hook (Bugs, Fish, Critters) looked for the creature in the wrong register.** The
    game now keeps it in a different register at the spot the hook patches, so every catch was
    handed a garbage pointer and stayed at 1x (`[catch] debug: actor=0x1FE type=?`). The hook
    now reads which register it is from the game's own code next to that spot, and refuses to
    install, rather than guessing, if that code ever stops looking the way it does.
- The gathering table has 14,218 records (9 added, 1 removed, none a gather node), and every
  record gained two empty lists. Dispatch reward rows gained a byte that none of the plugin's
  fields sit on. None of the generated tables changed a row (collect.rs 294, species 6864,
  containers 71, dropsets 103, quest items 1194); 98 dropset rows have a new record index.

## [0.16.1] - 2026-11-06

Game build **26480954** (the Steam update of 2026-11-06). **Seen in game on 26480954**: one
launch with this build of the plugin, every hook installed and every check in the log passed.
Nothing you set changes and there is no new key, so a PATCH; the only thing you can see change
is the `tab=` value on the F11 survey's bag line.

### Changed

- **Supported game build 26480954**, up from 26361232 by way of 26423880 (the Steam update of
  2026-11-04, never launched). Both updates moved the game's code but changed none of the
  patterns the plugin finds it by: all 13 byte signatures still hit exactly once and the table
  accessors read the same, so the plugin needed no new code to keep working, only its
  build-specific test and tool figures re-pinned to each new exe and its tables
  (`docs/findings/2026-11-04-build-26423880-retarget.md` and
  `docs/findings/2026-11-06-build-26480954-retarget.md`, local). None of the generated tables
  changed a row on either update (collect.rs 294, species 6864, containers 71, dropsets 103,
  quest items 1194). `gen-dropsets` now reads the item-table layout off the records, because
  26423880 added two sound strings after `filterType`.
- The game's item table grew two (empty) sound fields on 26423880, after the two item fields the
  item-log filter reads. Five Goblin Merchant armour items got new keys on 26423880, and on
  26480954 the five old keys came back beside them. The gathering table kept its 14,210 records
  with no yield changed on either build.

### Fixed

- **The F11 survey's `tab=` shows each item's real default tab.** It was still read at
  `+0x428`, the offset from before 26361232, which reads 0 for every item on 26480954; the bag
  line flagged it as `tab= unverified`. The default tab is the first of the item record's
  inventory fields, at `+0x248` on 26480954 (`+0x240` on 26361232; the two strings 26423880
  added moved it by 8). Checked against an F11 item-record dump on 2026-11-06: 8 of 10 items
  sat in the tab they report, and the other two were collection items whose default is tab 1.
  The bag line now reads `tab= default tab, +0x248`. It feeds only that line; looting and
  yields never read it.

## [0.16.0] - 2026-11-03

**Since 0.11.0, the last tagged release, this also carries 0.12.0, 0.13.0, 0.14.0 and 0.15.0**,
which were never released on their own; their full entries are below and in the CHANGELOG inside
the zip:

- **0.12.0**: catches are classified by species from the game's own records, so raccoons and ducks
  are never multiplied, and a new `Critters` multiplier covers small animals caught by hand.
- **0.13.0**: F9 searches the bodies of dead people (`GatherBodies`, `GatherFriendlyBodies`), and
  dead bandits are no longer mistaken for animal carcasses.
- **0.14.0**: the hostile/friendly split for bodies follows the game's ally groups, so named NPCs
  are never searched as hostile bodies.
- **0.15.0**: `Pouches` and `Breakables` multiply what opened pouches and boxes, and smashed
  barrels, crates, pots and sacks, pay.

Game build 26361232. **Seen working in game 2026-11-03**: at `LootLogMinTier=0` a Zebra
Swallowtail and a Peony got their lines; at 1 a Peony (tier 0) was hidden; copper (item type 32)
showed with `LootLogMoney=1` and was hidden with 0. `LootLogQuest` has **not been seen in game
yet**. Three new `[Harvest]` keys, so a MINOR; `desert-harvest` 0.10.0, `desert-core` 0.13.0 (a new
trampoline shape, the `drop_levers` mailbox and the generated `quest_items` list) and
`desert-dispatch` 0.5.0 (its config loses two keys) with it. All three keys default to the vanilla
item log, so nothing changes until you move `LootLogMinTier`.

### Added

- **`[Harvest] LootLogMinTier`** (0..6, default 0): filters the item log at the side of the
  screen, the stacked "Item xN" lines a pickup slides in. 0 shows every line, as the game does;
  1..5 shows only items whose tier is at least that; 6 shows none. Only the line is dropped: the
  item still goes into the bag, `[recv]` lines and quests still see it. Takes effect at once.
- **`[Harvest] LootLogMoney`** (default 1): with a minimum tier set, coins and camp funds (item
  type 32) still get their line.
- **`[Harvest] LootLogQuest`** (default 1, menu "Always show quest items"; **not yet seen in
  game**): with a minimum tier set, quest and key items still get their line. Which items those
  are comes from the game's own inventory groups: everything under Equipment > Key Item (books,
  documents, contracts, posters, bounty notices, memory fragments, abyss artifacts), Item >
  Keepsake > Quest Item and Quest Reward, Item > Document > Quest Reward, and Item > Key > Key,
  1194 of the 7064 items on 26361232. The list is generated from `itemgroupinfo` and `iteminfo` by
  the new `just gen-quest-items` into `desert_core::quest_items`; the plugin turns it into one bit
  per item record on the harvest thread once the item layout is known, logs `[itemlog] quest
  items: N of M records marked (table K keys, R records read)`, and the hook reads that one bit.
  Until that line, the tier alone decides. The stat line gains `quest N` (lines kept by this key),
  and the debug line `quest=0|1|?`.
- The filter is a hook on the game's own item-log line builder (`+0x116A5B0` on 26361232, picked out in
  game by a probe of the seven builders the UI has, found by a new `item_log` signature in the looter's one signature walk, so no extra image pass), and the
  first hook in the plugin that can skip a game function rather than observe or replace part of
  it. A line is hidden by returning before the builder runs, which is the path the builder takes
  itself when its skip flag is set. Any read that fails shows the line. The 60 s summary gains
  `[itemlog] stat: seen N, shown N, hidden N, unreadable N, quest N`, and `Debug=1` logs one
  `[itemlog] debug:` line per line built (capped at 500 a session).

### Changed

- **`Pouches` and `Breakables` are `[Harvest]` keys now**, next to the other loot multipliers on
  the Harvest tab, instead of `[Dispatch]` keys on the Dispatch tab. Same range (1..100), same
  default (1), same effect: the Dispatch subsystem still does the writing, so they need
  `[Dispatch] Enabled=1`, and they follow `[Harvest] DryRun` and `[Harvest] Enabled` (0 = vanilla)
  rather than `[Dispatch] DryRun`. **Migrated automatically**: at the first launch an ini that has
  them under `[Dispatch]` gets them moved under `[Harvest]` with their values and comments (logged
  as `[ini] Pouches and Breakables moved from [Dispatch] to [Harvest], values kept`); if
  `[Harvest]` already has one, its value stands and the `[Dispatch]` copy is removed. One left
  under `[Dispatch]` by hand is ignored with a warning saying where it belongs.

## [0.15.0] - 2026-11-03

Game build 26361232. **`Pouches` seen working in game 2026-11-03**: at `Pouches=10` a Light Copper
Pouch paid 200 copper (vanilla 10..30), a Paltry Copper Pouch 21 (vanilla 1..10) and a Modest Silver
Pouch 1394 (vanilla 100..500); back at 1 the log said `[revert] back to vanilla` and a Modest Silver
Pouch paid 207. All 103 rows passed the key check at `+0x08`, with no refusal. That a pouch paid
1394, not a flat 1000, also shows that pouches pay through the roller (min..max). **`Breakables`
has not been tried in game.** Two new `[Dispatch]` keys, so a MINOR;
`desert-dispatch` 0.4.0 and `desert-core` 0.12.0 with it.

### Added

- **`[Dispatch] Pouches`** (1..100, default 1): multiplies what an item pays when it is opened,
  both ends of every item amount. 88 `dropsetinfo` rows: the silver pouches (Modest, Full,
  Overflowing and Wayfarer's, `DropSet_Money_Copper_100_500`/`_10000`/`_20000`/`_100000`), the
  copper pouches (Paltry, Light, Modest and Full, `DropSet_Money_Copper_1_10`/`_10_30`/`_50_70`/`_70_90`),
  the Box of Fortune (`DropSet_Pinball_Bag`), seed packs, chest items,
  recipe and gear boxes - every `itemuseinfo` RandomBox row an item names. Separate from
  `[Harvest] Money`, which multiplies the coin piles placed in the world; the two never touch the
  same number and do not stack.
- **`[Dispatch] Breakables`** (1..100, default 1): multiplies the loot of barrels, crates, pots and
  sacks smashed open. 15 rows, the `dropSetInfoList` of the 172 gimmick records the container
  catalogue calls "Breakable container" (`DropSet_BoxBarrel_01`, `_02`, `DropSet_Pot_01`, ...).
- **`just gen-dropsets`** writes those rows to `crates/desert-core/src/dropset_table.rs` from the
  game's archives, every record of nine tables walked to its last byte, and refuses any row another
  source also pays from: 40 refused on 26361232 - `DropSet_BoxBarrel_03`/`_04` (shared with
  chests), `DropSet_Cloth`/`_Leather` (ground items), the three ammunition packages (crafting) -
  and 33 more with no item entry to multiply (knowledge, mounts, pets). Nothing the levers touch is
  a dispatch, quest, crafting, chest or character loot row.
- Only item entries (kind 0) are multiplied. Before a row is written the plugin checks the parsed
  row at its record index against the table: the key at `+0x08`, the entry count, the weight sum,
  and `min + max` over its item entries as first seen. A row that fails any of them is logged and
  left vanilla. The log line is `[dispatch] dropset levers: pouches N rows, breakables N rows,
  written N (...)`; a refusal adds an `[apply] WARN dropset levers left rows or entries alone (...)`.
- A row is read the first time the game loads it, so the first pouch of a kind opened (or barrel
  of a kind smashed) in a session may still pay vanilla.

## [0.14.0] - 2026-11-03

Game build 26361232, the same build as 0.13.0. **0.13.0's split between hostile and friendly bodies
was wrong**, and this release replaces it. 0.13.0 used the character record's `isEnableFriendly`
flag, which means "can be befriended", not "is hostile", so named unique NPCs such as Ziane counted
as hostile bodies and `GatherBodies=1` would search them. The split now follows the game's own ally
groups (`charactergroupinfo`). Seen in game: an F11 survey classed all eight dead Bleed Bandits
(types `0x5A`, `0x66`, `0x71`) as `Body`, each with `owner=-1`, and F9 searched the one still
carrying loot (2 Very Small Copper Packs). A friendly NPC killed in town was classed `FriendlyBody`,
skipped under `GatherFriendlyBodies=0` with the once-per-session hint, and searched under `=1`
(Iron Ore and a Small Copper Pouch). Not yet seen in game: a dead protected character, and the
owner gate refusing a body.
Chests were recorded with F7 and are parked: opening one queues no event the looter can forge.

### Added

- **A generated container table, as a diagnostic.** `just gen-containers` writes
  `crates/desert-core/src/container_table.rs` from the game's archives (`gimmickinfo` tags plus
  `interactioninfo.checkLootableField`): the 71 records with a take interaction, 59 item containers
  (baskets, sacks, potion and supply boxes) and 12 furniture drops, cross-checked against the
  catalogue database where the key sets are identical. Only the F11 survey reads it; nothing targets
  these records. A `LootContainers` lever that picked them up whole was built for this release and
  withdrawn before it: in game these containers are broken apart to loot, never taken, and there is
  no take prompt to forge.
- **A `Protected` body class.** Playable characters and companions (Kliff, Damian, Oongka, Nairah) are never
  searched, caught or skinned. At startup the `[species] table:` line gains `N protected`, and a dead
  protected actor logs `[corpse] dead protected actor ...` once per session.
- **The F11 survey names containers**: `container=item-container` or `container=furniture-drop` on
  the line.

### Fixed

- **Hostile and friendly bodies were split by the wrong flag.** `gen-species` now reads
  `charactergroupinfo` for every non-`Animal_` record with `Dead_Loot`: a member of
  `CharacterGroup_Ally_Player`, or a record with `nonePlayerSubType == 3` (playable), is
  Protected; `Ally_NPC`, `Ally_Guard` or `Ally_Mercenary` is a friendly body; `Ally_Enemy` or
  `Ally_Aniaml_Wild` is a hostile body; a record in no ally group falls back to `isEnableFriendly`.
  Body is 1414 rows (was 1625), FriendlyBody 4402 (was 4232), Protected 41. 224 rows changed class:
  157 `Ally_NPC` bodies (named uniques such as Ziane) went from hostile to friendly, 16 guards and 4
  mercenaries went to friendly, 6 `Ally_Enemy` henchmen went from friendly to hostile, and Kliff,
  Damian, Oongka, Nairah and the other playable records became Protected.
- **Companions and playable characters can no longer be searched** by `GatherBodies` or
  `GatherFriendlyBodies`.

### Changed

- Seven hostile machines (drones, an air mine) carry `nonePlayerSubType 3` and so count as
  Protected too. That is deliberately conservative: they are left alone rather than risk a
  playable character.
- The README, settings and log pages describe the ally-group rule.

## [0.13.0] - 2026-11-03

Game build 26361232, the same build as 0.12.0. F9 can now search the bodies of dead people, which
the plugin never did, and dead bandits are no longer mistaken for animal carcasses. Which body is
which comes from the game's own character records. Verified in game on 2026-11-03: four Bleed
Bandit bodies classed as bodies with no owner, one searched with F9 (`Leather x2`) and then read as
empty, three living fishermen classed as friendly bodies and left alone, a dropped pair of leather
gloves skipped while `GatherItems=0` and `GatherGear=0`, and `GatherFriendlyBodies=1` searching
a friendly (white-marker) body. Not yet seen in game: the owner check refusing a body.

### Added

- **`GatherBodies` (default 0) in `[Harvest]`.** 1 = F9 searches dead hostile people and monsters
  within `GatherRange` (bandit gangs, criminals, monsters, bosses: the bodies with a grey map
  marker), with the same game event as `GatherCarcass`. Only bodies the game's records list as
  lootable count.
- **`GatherFriendlyBodies` (default 0) in `[Harvest]`.** 1 = also search the bodies of people who
  were not enemies (citizens, traders, nobles, mercenaries: the white-marker bodies). Needs
  `GatherBodies=1`.
- **An owner check.** Before searching a body the plugin reads its owner id the way the game's own
  loot prompt does. A body with an owner or quest trigger set, or one that cannot be read, is
  skipped, and the log says so once per body: `[gather] body eid=.. has an owner/trigger (id=..);
  skipped`. It is checked again on the game thread just before the event is sent.
- **The F11 survey names bodies.** New kinds `Body`, `FriendlyBody` and `BodyEmpty`, with `dd=` and
  `owner=-1|<hex>|?` on the line. The `[skin]` line says `body` or `carcass`.
- **The `[species] table:` line counts bodies** (`N body, N friendly body`).

### Fixed

- **Dead bandits were classed as animal carcasses.** Their class byte (0x5A) was not on the
  plugin's short list of people's class bytes, so `GatherCarcass=1` could have skinned a bandit as
  if it were an animal. The species table now
  decides, and a person is never a carcass.
- **Living people are never treated as catchable.**

### Changed

- **`Hunting` now visibly covers body searches.** Its hook gates on the search/skin loot method, so
  a body searched by hand or with F9 is multiplied like a carcass. Nothing in the code changed for
  this; it is now documented.
- **Items an enemy drops on the ground stay under `GatherItems`** (and `GatherGear` for armour and
  jewellery). They are ordinary `item_basic_*` props, and `GatherBodies` does not pick them up.
- **The Harvest tab's auto-loot switches are grouped.** Four short rows instead of one block of
  fourteen: Gather nodes, Loose items, Creatures (Insects, Fish, Critters) and Bodies (Animal
  carcasses, Enemies, Friendly). The ini keys are unchanged.
- **The menu's tab notices are one or two lines now.** The Dispatch tab carried a paragraph about
  the banking gates; that detail stays in the README. A test caps each notice's length.
- The generated species table grew to 6864 rows (Body 1625, FriendlyBody 4232 added), and the
  `.asi` from 2,594,816 to 2,913,280 bytes.

## [0.12.0] - 2026-11-02

Game build 26361232, the same build as 0.11.0. Which creatures count as a bag catch is now read
off the game's own species records instead of guessed from a class byte and a name, which fixes
raccoons and ducks, and a new `Critters` family covers the small animals that were never
multiplied. Verified in game on 2026-11-03: bugs, fish (the Rice Fish as a fish), critters (birds, a
chameleon, a Heloderma lizard, moles, a baby hedgehog) all multiplied and auto-caught; raccoons
and ducks left alone. Lobster and Sea Slater were not caught that session.

### Added

- **`Critters` (default 1, 1..100) and `GatherCritters` (default 1) in `[Harvest]`.** Critters are
  the small animals the game puts in the bag when caught by hand: the five small lizards
  (Chameleon, Frilled-Neck, Goanna, Heloderma, Iguana), ten small birds, four rats, frogs, toads,
  salamanders, axolotls, the Mole, Muskrat, Opossum and the Baby Hedgehog. The giant riding
  iguanas are not critters. `Critters` multiplies them with the same patch as `Bugs` and `Fish`.
  `GatherCritters=1` means F9 auto-catch now goes for them too; set it to 0 to leave them alone.
- **A `[species] table:` log line** with the counts per class (`N bug, N fish, N critter, N not
  catchable, N unknown`), and `not hand-catchable species N` on the `[catch] stat:` line. With
  `Debug=1` the catch debug line shows `species=`.

### Fixed

- **Raccoons and ducks are never a catch.** Raccoons carry the insect class byte, so F9 could walk
  up to one as if it were a bug. Ducks and raccoons are caught, carried, killed and skinned; they
  never go into the bag, so neither auto-catch nor `Bugs`/`Fish`/`Critters` touches them.
- **Lobster and Sea Slater count as fish.** Their records are named `Animal_Insect_*` but the game
  files them with the fish, so `Fish` multiplies them and `GatherFish` catches them, not `Bugs`.

### Changed

- **Species decide first, class bytes only when the species is unknown.** The 1007 creature
  records are classified by the game's own data (a bag catch has the `Insect_Catch` interaction
  and a convert item; its tribe group says bug, fish or critter). The old class-byte lists remain
  as the fallback. Squirrels and chipmunks are left out: they use another interaction and have not
  been seen caught.

## [0.11.0] - 2026-11-02

Game build 26361232, the same build as 0.10.1. The gathering families are now read off the game's
own data instead of a list taken from the DMM pack, which adds 15 records to them, and auto-skinning
works again. Nothing changes in the ini. Verified in game on 2026-11-02: the load-time patch
(`[stat] ... recognised 294`) and two carcasses skinned by auto-gather with their loot doubled.

### Changed

- **The five gathering families are decided by the game's records, not by a list.** Which family a
  gather node belongs to now comes from how the game itself treats the record: how it is
  interacted with (collected, scooped or picked up), the knowledge it teaches, and what material the
  items it pays out are. The plugin knows **294** records, up from 279: `Foraging` 97 (was 83),
  `Logging` 142 (was 141), `Mining` 36, `Ore Nodes` 16, `Money` 3. Every record you had before is
  still in the same family. Because your existing `Foraging` and `Logging` settings now reach the
  new records too, yields from those nodes change without you touching anything; set the family to
  1 to keep them vanilla. The new records have not been measured in game yet.

### Added

- **`Foraging` covers 14 more records:** four tree and bamboo branch nodes, Rubber, Razor Clam, the
  Creature Power Core and the seven Wild Rock Honey nodes.
- **`Logging` covers the firewood pile** (`gimmick_wood_firewood_0001`).

### Fixed

- **Auto-gather skins carcasses again, and no longer tries to catch a dead animal.** 26361232 moved
  the alive/dead flag in a creature's status data, so every corpse read as alive: `GatherCarcass`
  found nothing to skin, and a dead bird whose class is also a fish class was offered as a fish and
  sent a catch event that failed. The flag is read where the game now keeps it, and F11 shows a
  fresh kill as `status=00/01` and lists it as `Carcass`. Skinning by hand was never affected.
- **The shop-goods, quest-item and decoration check reads the right byte again.** The same move
  shifted the status byte that keeps those out of auto-loot, so it read unrelated values (`E0`,
  `D3`) where creatures read 0. It is read at its new place, and the survey's `status=` column is
  meaningful again.

## [0.10.1] - 2026-11-02

Game build 26361232, the same build as 0.10.0. Fixes for the auto-loot half of Desert Harvest,
which 26361232 had broken without a word, all verified in game on 2026-11-02. Nothing changes in
the ini.

### Fixed

- **Auto-loot finds gather nodes and ground items again.** 26361232 moved where a loaded
  gimmickinfo record keeps its key, name and output list, and the looter still read the old
  places: every node got a wrong key and no name, so every gather node and ground item was passed
  over and auto mode said nothing (F9 answered `no Gather node within 6.0 m`). The looter now picks
  the layout from the loaded records, as the yield half already did, and finds the name by matching
  the names it knows. Both are logged once: `[yield] parsed layout: key +0x10, list +0x128 -> ...`
  and `[yield] record name at **(rec+0x8)`. When nodes in range are skipped because their record
  will not read, the auto line now says how many instead of staying quiet.
- **Item names and the full-bag check work again.** Item records moved the same way: the bag
  survey printed every stack as `? key=<number>`, and the full-bag check, which decides whether a
  pickup can stack onto what you carry, could never find a stack. The layout is now found from the
  item ids the gather records pay out and logged once, `[item] record layout: key +0x8, name
  **(rec+0x0)`.
- **`LogReceived=1` prints `[recv] item <key> x<count>` again, and yields are learned again.** The
  game's item-received event gained a non-zero field on 26361232, so every one was rejected. Only
  the event's tag byte is checked now. A `[recv] stat: ...` line in the 60 s summary counts what
  was seen, parsed and rejected.
- **Auto-gather catches every insect in reach, not only some.** It also required a status byte to
  read 0, a leftover of the first catch rule; on 26361232 live insects read `0x3C` or `0xD3` there,
  so most were passed over while the same insects caught by hand were multiplied. The bug and fish
  classes decide alone now; dead creatures stay out through the dead flag, as before.
- **The Rice Fish is a fish.** It carries the insects' class `0x80`, so it was taken under
  `GatherBugs` and multiplied by `Bugs`. The plugin now reads the species names from the
  `characterinfo` table once it has loaded and treats a class-`0x80` creature named
  `Animal_...Fish...` (not `Animal_Insect_...`) as a fish, under `GatherFish` and `Fish`. Names, not
  row numbers, because rows move between game builds. Logged as `[species] record name at ...`,
  `[species] fish set: N rows (...)` and `[species] row N = <name>`; the F11 survey prints each
  creature's species name.

## [0.10.0] - 2026-11-01

Game build 26361232. Re-targeted on 26345091 and re-pinned to the 26356046 and then the 26361232
hotfix the same day, 2026-11-01. 26345091 and 26356046 were measured offline only; 26361232 has had
dry-run launches, which found the stream and record-header changes below, and live launches, which
found the parsed-record change below and verified the yields, the catch hook and `Hunting` in game. The harvest merge below was written on
25477059.

**Since 0.6.0, the last tagged release, this also carries 0.7.0, 0.8.0 and 0.9.0**, which were
never tagged on their own; their entries below have the detail. Keys they name under `[Looter]` or
`[Gatherer]` are under `[Harvest]` since this release.
- **0.7.0**: `GatherCarcass`, skinning animal carcasses without the animation, off by default,
  and two fixes that matter more than the feature: the looter no longer switches itself off
  part-way through a long session, and the event recorder catches the rare events it exists to
  catch.
- **0.8.0**: `Hunting`, 1..100, how much a looted carcass gives, by the gather key or by hand. It
  scales the game's own grant, a code hook rather than a table edit, so no other loot moves with
  it.
- **0.9.0**: `DumpTable`, which with `DryRun=1` writes the game's gimmickinfo table beside the log
  once, and the re-target to game build 25477059, with the DMM pack rebased as pack 1.2.

**Re-targeted to game build 26361232.** Build 26345091 (2026-10-31) changed how the game's
compiler lays out code: a frame pointer in `r11`, so the accessor every static-info table is
reached through now ends `lea rcx,[r11+0x10]` instead of `lea rcx,[rsp+0x70]`, the record-count
check before it compares `edx` instead of `edi`, and the call to the record loader dropped its
`movzx`. The gatherer's record-loader lookup, the dispatch tables and five of the looter's nine
signatures stopped matching. All of them are re-derived and found by content again: the accessor
census reads 154 copies in four encodings, every one with the new tail, and the loader hook steals
the same 12 bytes it always did. Steam shipped 26356046 while this was being done, and 26361232 later
the same day; on each of them every signature still hit exactly once and only the test pins moved
(on 26361232 every signature sits 0x50 lower than on 26356046), so this entry names the last one.
The
re-target folds into 0.10.0 the way the 25477059 one folded into 0.9.0: a re-target with no change
to what you set is a PATCH, and a PATCH before the untagged MINOR it follows folds into it.
- **The gatherer finds the record loader's stream layout in the game's code instead of assuming
  it.** 26361232 moved the buffer, size and cursor of the stream the game hands the record loader
  from `+0x10`/`+0x18`/`+0x1c` to `+0x20`/`+0x28`/`+0x2c`. With the old offsets hard-coded, the
  first launch on that build read zeros, refused the table dump and multiplied nothing, with no
  warning beyond the dump line. The layout is now read at startup off the stores the game makes
  just before it calls the loader, with a checked probe of the known layouts as a fallback, and
  logged as `[gimmick] stream layout: buffer +0x20 size +0x28 cursor +0x2c (...)`. If neither
  works, the log says `stream layout unknown on this build` and the yields stay vanilla rather than
  being written at the wrong place. Nothing changes in the ini.
- **The gatherer reads both shapes of the gimmickinfo record header.** Through 25477059 a record
  opened with its `u32` key and then its name; on 26361232 it opens with the name's length and
  the name, and the key, unchanged, comes after it, followed by a path and a flag. The old reader
  failed on every record without a word, so the gatherer recognised no gather record in game.
  It now tells the two shapes apart (they can never both read cleanly), latches the one it finds
  and says which: `[gimmick] record header: name first, key after it (26361232 shape)` or
  `[gimmick] record header: key first (25477059 shape)`. The `[stat]` line now counts every way a
  record can be missed, `[stat] records seen N, stream unread N, headers unparsed N, gather records
  recognised N, patched N, scalars written N`, and two once-only warnings say when the yields
  stay vanilla because something changed: `[gimmick] WARN no record header parsed in N records:
  the record format changed; yields stay vanilla` and `[gimmick] WARN no record stream read in N
  records: the stream layout changed; yields stay vanilla`. Nothing changes in the ini.
- **Moving a yield slider in game works again on 26361232, and the plugin finds the parsed record
  layout itself.** Changing a multiplier while playing rewrites the records the game has already
  loaded, and 26361232 moved where those records keep their key and their output list, so the first
  live launch skipped all 279 (`key mismatch 279`). The plugin now knows both layouts (through
  25477059, and 26361232's) and checks each against every remembered record before writing, with a
  general probe after them. It says which one it uses, `[live] parsed layout: key +0x10, list +0x128
  -> +0x0, count +0x128 -> +0x8, entry 16, block item +0x68, min +0x20, max +0x28 (probed against 279
  remembered records)`, and a slider move then reads `... 0 skipped; N scalars written`. If no
  layout fits: `[live] WARN parsed layout not found (...); sliders have no effect until the next
  load, the hook still multiplies at load`. A record whose current values are not a whole multiple
  of vanilla is skipped as `yield not a multiple of vanilla`. With `Debug=1` the search also
  prints where it looked (the path from a record to its item, and hex windows of the record, an
  entry and a block), which is how the 26361232 layout was read. The multiplier applied at launch
  was never affected.
- Re-derived: `alloc_event`, `enqueue`, `own_check_site`, `loot_grant` and `category fn`, so the
  log still says `[sig] 9 found, 0 missing`. The `enqueue` and `loot_grant` hooks now steal 15
  bytes (were 14 and 13), the first safe boundary on the new code.
- **The dispatch mission and reward layout moved, and dispatch now checks it before writing.**
  26345091 moved most of a mission's fields (the mission list itself from `record+0xA0` to
  `+0xC0`, the crew size from `+0xC4` to `+0xB0`, the skill requirement from `+0xDA` to `+0xC2`,
  the reward rows from `+0xA8` to `+0xA0`) and the reward row's entry list and weight total; all of
  them are re-derived. New: `[Dispatch]` writes nothing, exactly as under `DryRun=1`, until this
  launch's own vanilla census says the layout is right (real durations and crew sizes that vary,
  reward weights that add up to the row's total), and logs
  `[dispatch] writes disabled (missions): <reason> ...` (or `(reward rows)`) once per reason until
  then; once it passes it stays passed for the session. Nothing changes in the ini. The mission
  lines print the always-1 field as `+0xAC` (was `+0xC0`) and the reward slots as `+0xA0`/`+0xA2`
  (were `+0xA8`/`+0xAA`), and the reward verdict adds `weight totals: N/M fully read rows match
  record+0x38`.
- **`[banking]` finds its two gates by signature**, so it no longer depends on addresses measured
  on build 25116796 and keeps working across updates: `0x7150E18` and `0x7128CA8` on 26356046 and 26361232.
  On a build where the code moved, the line says `not found by signature on this build` instead.
  No bare game address is left anywhere in the plugin.
- The game's own table, read from one `DumpTable=1` launch on 26361232: 14,210 records (13,941 on
  25477059) in a 17,621,227-byte body. The DMM pack is rebased onto it as **pack 1.3**: the same
  275 records, 587 blocks and 1174 offsets per rate, every output list relocated inside its record.
- Behind it, nothing a player sees: a new `retarget` tool in `crates/tools/` (`just retarget report`,
  `triage`, `census`, `calls`, `callers`, `prologue`, `pe`) that does in seconds what the last
  re-targets did by hand, and Ghidra is out of the procedure. A hotfix build now costs one
  `just retarget report` and a re-pin of the tests, which is what 26356046 cost. 26361232 cost that and the two fixes above,
  which only a launch could find: neither the stream layout nor the record header is a signature.
  Also behind it, and also invisible: every crate now lives under `crates/`, and the offline
  tools have been Rust binaries in `crates/tools/` since 2026-09-16, before the 0.9.0 bump, whose
  entry did not say so; the Python scripts they replaced are retired.

**`[Looter]` and `[Gatherer]` become one section, `[Harvest]`. This is a breaking change to the
ini, and your file is migrated for you on the first launch.** Auto-loot and the yield
multipliers act on the same thing in the game, the nodes, ground items and creatures you gather,
and they had two sections, two log tags, two menu tabs and two of every master switch between
them. Now there is one of each. A MINOR by `VERSIONING.md`'s "what bumps what": a renamed section
is something new asked of the player, and below 1.0 a MINOR may break. No key is renamed and none
is taken away; nothing you had set is lost.

### Changed (breaking)

- **One `[Harvest]` section replaces `[Looter]` and `[Gatherer]`.** Every key keeps the name,
  default, range and meaning it had, except the two below that there used to be two of. Only
  `[Harvest]` is read: a `[Looter]` or `[Gatherer]` header left in a file that already has
  `[Harvest]` is ignored, with a WARN in the log saying so.
- **The ini is migrated on first launch.** A `DesertTooling.ini` with the old sections and no
  `[Harvest]` is rewritten once, in place and atomically: the two old sections become one
  `[Harvest]` section where `[Looter]` was, the looter's keys first, then the gatherer's, with
  your comments and any key you added by hand travelling with their lines. `[Overlay]`,
  `[Dispatch]` and everything outside the old sections are left byte for byte as they were, and
  the line endings are kept. The log says so once:

  ```text
  [tooling] [ini] [Looter] and [Gatherer] were merged into [Harvest] (Enabled is on only if both were, Debug if either was)
  ```

  A file that already has `[Harvest]` is never touched, so the migration runs once and a freshly
  written ini is already in the new shape.
- **One `Enabled` and one `Debug`, read by both halves.** `Enabled=0` idles the whole section: no
  gathering, no hotkeys, vanilla yields. Every hook still goes in at load, as before, so it can be
  turned back on mid-session. On migration `Enabled` comes out on **only if it was on in both old
  sections**, so nothing starts that you had switched off, and when the two disagreed a comment
  above the new `Enabled` line says so and what to set. `Debug` comes out on if it was on in
  either.
- **Multipliers without auto-loot is `AutoGather=0`.** That used to be `[Looter] Enabled=0`; with
  one switch it is now the auto mode left off, which is the default anyway. The hotkeys stay live.
- **`DryRun` and `DumpTable` act on the yield multipliers only**, as they always did; the help
  text now says so, since they sit in a section that also holds the auto-loot.
- **One log tag, `[harvest]`**, for every line `[looter]` and `[gatherer]` used to write. The
  lines themselves are unchanged, and the order at startup is the yield hooks first, then the
  looter's: `[gimmick] record loader`, `[hook] record loader ... -> stub`, `[catch] hook`,
  `[sig] 9 found`, `[hook] area_sweep`, `[hook] enqueue`, `[hunting] loot_grant`, `[event] ...`.
  Anything matching on the old tags has to match on the new one.
- **One menu tab, Harvest**, instead of Looter and Gatherer: the presets, `Enabled`,
  `AutoGather`, what auto-loot takes, `Hunting`, the ranges and pacing, then the yield
  multipliers `Foraging` to `Fish`. The four keys stay on Settings; `Debug`, `LogReceived`,
  `SurveyLines`, `BagTab`, `DryRun` and `DumpTable` stay on Debug.
- The banner line names three versions: `Desert Tooling 0.10.0 loaded, pid N (harvest 0.6.0,
  overlay 0.3.0, dispatch 0.3.0)`.
- The `[ini]` summary line is one line, the looter's fields then `DryRun=`, `DumpTable=` and the
  seven multipliers.
- `GatherMoney`'s help says "the Money multiplier below" instead of naming `[Gatherer]`.
- Library bookkeeping, nothing a player sees: `desert-looter` and `desert-gatherer` are merged into
  one crate, `desert-harvest` 0.6.0, run on one thread named `desert-harvest`. The
  `DesertTooling.yields` cache keeps its header, so the yields it learned are kept too.

### Fixed

- **A live land animal of fish class `0x23` is no longer taken for a fish.** The class byte is
  not a species: on 25477059 a type-06 fish (item 29805, species row 4000) and a type-03 land
  animal (species row 3458) both read `0x23`, and a class-`0x23` carcass paid Animal_Bone, Meat_II
  and Deer_Leather. Until now `GatherFish=1` with AutoGather on would have aimed the catch event
  at that animal once it came within `GatherRange`. A fish class now counts only on type 06, the
  type every fish ever read has had; the Firefly Colony's type-03 insect class is unaffected.

### Added

- **Tench (fish class `0x65`) is caught with `GatherFish=1`.** It was passed over as an unknown
  class until a hand catch recorded it: `00 08 FF 21 0A 10 B0 03`, `class=65`, item 29809.
- **Fish class `0x44` (item 29810) is caught with `GatherFish=1` and multiplied by `Fish`.** Two
  hand-caught type-06 fish have carried it, on 25477059 and on 26361232. A type-06 class-`0x44`
  carcass that paid Bird_Meat and Feather on 25246367 remains the one observation against it.
- **The catch hook counts what it sees**: `[catch] stat: grants seen N, type unreadable N, not a
  catchable type N, class unreadable N, unknown class N, multiplied N, left at 1x N`, printed with
  the 60-second summary when it moved, plus a once-only line when its 500-line cap is reached.
- **`Debug=1` logs one line per creature caught** (`[Gatherer]` until the merge above, `[Harvest]` now):
  `[catch] debug: actor=0x.. type=06 class=65 chr=4005`, just before its `[recv]` line. The other `[catch]`
  lines are once per class per session, so a second species on an already-logged class was
  silent; this one names every catch.
- **The F11 survey prints each creature's species row** as `chr=`, beside `type=` and `cat=`.

### Changed

- `[gather] auto:` lines for fish, bugs and carcasses carry `type=` after `cat=`, and the
  "not a known bug/fish class" skip lines (looter and gatherer both) name the type, since a class
  can now be known on one type and not another.

### Known

- **The Rice Fish is caught as a bug.** It reads the insect class `0x80` on type 06, the same pair
  as the insects, so `GatherBugs` and `Bugs` take and multiply it, not `GatherFish` and `Fish`.
- **A fish class is still not a species.** The type-06 class-`0x44` carcass of 25246367 above
  means the type may not separate a fish from a bird on that class the way it does for `0x23`.

## [0.9.0] - 2026-09-24

Built against an install on game build 25477059 (0.8.0 was 25246367). The plugin resolved
everything it needs at runtime on that build in the 2026-09-24 log - the record loader hook, the
catch site, all nine looter signatures and the manager slots - and multiplied yields as before.
**The re-target landed in this commit.** `just test-game`'s six pins (the record loader and catch
site addresses, the manager slots, the accessor census) are re-derived against 25477059 and green
again, and the offline tools' calibration anchors moved with them. Still 0.9.0, not a separate
entry: `VERSIONING.md`'s "what bumps what" calls re-targeting a build with no interface change a
PATCH, and a PATCH that lands before the MINOR it follows is tagged folds into that MINOR rather
than earning its own number. The MINOR itself is unchanged: one new ini key, defaulted off, so an install that
upgrades behaves exactly as it did.

### Added

- **A `DumpTable` key under `[Gatherer]`: write the game's gimmickinfo table to a file, once.**
  Ships at 0. With `DumpTable=1` **and** `DryRun=1`, the next launch copies the whole gimmickinfo
  table body - the raw bytes of every gimmick record, about 22 MB - and writes it beside the log as
  `DesertTooling.gimmickinfo.bin`. Once per session: the copy is taken on the record loader's first
  call and never again, so a change to the key mid-session waits for the next launch. It sits on
  the menu's Debug tab, on the same row as `DryRun`.

  **Why it needs `DryRun=1`.** The copy comes out of the same buffer the gatherer multiplies
  records in, and several game threads load records at once - so with the multipliers live, some
  records in the copy could already be multiplied, and nothing in the bytes would say which. Under
  `DryRun=1` the hook writes nothing at all, so every byte is the one the game read off disk.
  Without it the key is ignored, and the log says so twice: at startup under `[ini]`, and again as
  `[dump]` at the moment the copy would have been taken, because the ini can change in between.

  **Why it exists.** The offline tools that check the gatherer's record list against the real
  table (`items`, `gen-collect-names`) read that table from the backup copy DMM keeps of it - and
  DMM deletes that copy from its backups folder at will, so a tool run could find it gone. The
  game itself parks the identical bytes in the record loader's stream buffer while it loads the
  table, and frees them a couple of seconds later; the plugin already hooks that loader, so it
  copies them once, on a game thread, and writes the file from its own thread a second later. The
  tools and the justfile now prefer this file when it exists: `CD_DMM_TABLE` if it is set, else
  `DesertTooling.gimmickinfo.bin` in `bin64`, else DMM's copy.

- **`[dump]` log lines.** `[dump] gimmickinfo table body: <n> bytes -> <path>` when the file is
  written, `[dump] write FAILED: <path>: <error>` when it is not, and a `[dump]` line naming the
  reason whenever a requested copy was not taken: `DryRun` off, a stream size of 0 or over 256 MiB
  (the stream layout this relies on no longer holds on that game build, so nothing is guessed), or a read or
  allocation that failed.

### Changed

- The `[gatherer] [ini]` summary line gained `DumpTable=`, right after `Debug=`.

## [0.8.0] - 2026-09-15

Game build 25246367. A MINOR by `VERSIONING.md`'s "what bumps what": one new ini key, defaulted to
vanilla, so an install that upgrades behaves exactly as it did.

### Added

- **A `Hunting` key under `[Looter]`: how much a looted carcass gives, 1..100.** Ships at 1. It
  does **not** need `GatherCarcass` - that key decides what the gather hotkey aims at, while this
  one changes what a carcass pays however you loot it, by the gather key or by skinning one by hand.
  Like `[Gatherer] Money`, it starts at 1 on purpose: it changes how much you get rather than how
  many trips you make.

  **It is not a table edit, and that is the point.** Carcass loot does not come from one table. It
  comes from two arrays on the animal's own species record, and a species can use either: some
  carry their drops directly, others carry a key into `dropsetinfo` - the game's general-purpose
  reward table, which chests and dispatch missions read too. Editing that table to raise one
  species' leather would have raised whatever else happened to share the row, and would have
  collided with the `[Dispatch]` `Rewards` lever writing the same fields. So instead this waits
  until the game has rolled that one corpse's drops and scales the amounts in place, a moment
  before they reach your bag. Nothing static is edited, nothing has to be put back, and no
  other loot in the game moves with it.

  It is also why it lives under `[Looter]` rather than with the `[Gatherer]` multipliers: what it
  scales is a corpse being looted, not a node being gathered, and carcass loot is not in the
  `gimmickinfo` table `[Gatherer]` edits at all.

  **Where it hooks, and why it had to be there.** The first build of this scaled the drops from the
  plugin's own thread, just before it sent the skinning event - and it was wrong in exactly the way
  this feature was investigated to avoid: it worked on the species that happened to be tested and
  silently did nothing for the rest. The roll is lazy. Most species have nothing rolled at all while
  they lie there dead (`cat=D9` and `cat=85` both read `0/0/0`); the game rolls and grants in one
  call when the loot is taken. Only some species are pre-rolled when they die. So the multiply now
  sits on the game's own grant, after every roll path, which is also what makes it work when you
  skin by hand. Its gate is the loot method - method 0, the one the game calls searching or
  skinning - and each row is checked against that same method bit before it is touched. That is the
  honest limit of the key: it can tell which method is in play, not what is lying on the ground.

  Being a code patch rather than a table edit, it is one of the first things a game update breaks.
  The log says so once at startup and everything else keeps working.

- **A `[hunting]` line per carcass, saying what it multiplied.** `[hunting] comp=0x... x3: 4 item
  rows, 0 drop-set rows multiplied (0 not skinning's, 0 refused)`. A multiplier that silently does
  nothing for some species is the exact failure this was built to avoid, so the log can tell
  "multiplied 4 rows" from "found none to multiply".

### Known

- **Confirmed in game on build 25246367**, at `Hunting=44`: a `cat=85` carcass paid Large_Bone x44,
  Chicken_Meat x176 and Feather x88 - every amount an exact multiple of 44, against 2/3/3 for the
  same species at 1. That carcass went through the `dropsetinfo` half of the split (`0 item rows,
  3 drop-set rows multiplied`), which was the half read only out of the decompile; the per-species
  item-row half has not yet been measured in game, and the `[hunting]` line is what says which half
  a given species used.
- An inventory add that fails on a full bag puts the refused stacks back on the carcass at their
  multiplied counts, and the carcass stays a target. A ring of the last 64 *multiplied* carcasses
  stops the retry multiplying them a second time. The ring holds heap addresses, which the game
  reuses, so a second carcass landing on a remembered address inside that window pays vanilla - it
  says so in the log rather than passing in silence, which is the property that matters.

## [0.7.0] - 2026-09-15

Game build 25246367. A MINOR by `VERSIONING.md`'s "what bumps what": one new ini key, defaulted
off, so an install that upgrades behaves exactly as it did. It also carries two fixes that matter
more than the feature does - the looter had been switching itself off part-way through every long
session, and the event recorder had been unable to catch the rare events it exists to catch.

### Added

- **A `GatherCarcass` key under `[Looter]`: skinning animal carcasses without the animation.**
  Off by default. With `GatherCarcass=1` the gather hotkey and auto mode also loot dead animals
  within `GatherRange`, the same way they mine a vein - the game's own "search the carcass" event
  is queued directly, so the loot arrives without the skinning animation playing. What you get is
  what the animal would have given you by hand: this grants the carcass's own drops and does not
  multiply them.

  Two things worth knowing. Skinning does **not** ask the game's take-or-steal check, unlike every
  other thing the looter picks up - a carcass cannot be stolen, and the game's own carcass path
  does not ask it either. And an already-emptied carcass is left alone rather than fired at
  repeatedly, so a corpse you have skinned stops being a target while still lying there.

  It is animals only: the classes known to belong to people are refused, so this does not strip
  bodies. That check is a blacklist of the four NPC classes on record, not a whitelist of animals,
  because the species it works on are classes no catch has ever been recorded for - so a dead NPC
  of some class nobody has surveyed yet could still be taken for an animal.

- **A `[skin]` line per carcass, naming what it gave.** One line as each carcass finishes:
  `[skin] carcass cat=D9 eid=B010022D gave (within 0.5s): Animal_Bone key=795009 x3; Short_Horn
  key=1000663 x4; ...`, with names resolved the same way the survey's bag listing resolves them.
  It is a **correlation, not attribution**: the game reports every item you receive through one
  event whatever produced it, so anything picked up by hand inside the window lands in the line
  too - which is why the line says how long a window it had rather than claiming the drops came
  from that carcass. Over one run of 8 carcasses with `LogReceived=1` the lines accounted for all
  78 items received, key for key.

- **The survey prints the dead-drop state of every dead animal it lists**, as
  `dd=<rolled>/<item rows>/<drop-set rows>`, or `dd=none` when the corpse carries no such
  component. It is the difference between "skinning did nothing" and "there was nothing left to
  skin".

### Fixed

- **The looter stopped working part-way through every long session, silently.** The entity-id map
  it reads to find anything at all was rejected whenever one of its header words grew past 65536.
  That word is the key hash's bucket count, it grows with how long the session has been running,
  and nothing reads it - four presses about ninety minutes in read 74997, 75283, 78305 and 78942
  while the actual entry count sat unchanged at 2394. Every gather, every survey and every
  auto-gather tick went through that one check, and the auto path threw the error away without
  logging it, so the only symptom was that F9 stopped doing anything and F11 printed a rejection.

- **The event recorder could not catch a rare event.** `F7` logged everything the game queued
  under a single 300-line cap, and one descriptor is most of that traffic - 1046 of the 1200 events
  in the session this was found in, 87% - so the cap filled in about three seconds and one of the
  four events actually being hunted was lost. Lines are now capped per event type as well as in
  total (25 and 300), every event is still counted, and the census of what was seen is printed when
  recording ends - **including when the cap ends it**, which it never was before. A later session
  with the cap in place observed 2067 events, logged 53, and kept all eight of the rare ones.

- **The gather hotkey could fire a "catch" event at a dead animal.** A corpse satisfied every test
  the insect-and-fish path makes, so one was offered as catchable prey whenever its class was a
  known one. Never seen happen - it needs the hotkey pressed beside a corpse of a catchable
  species - but it was reachable. Dead animals are now their own thing, and a catch is never aimed
  at one.

## [0.6.0] - 2026-09-13

Game build 25246367. A MINOR by `VERSIONING.md`'s "what bumps what": one new ini key, defaulted
off, so an install that upgrades behaves exactly as it did, and a menu that is now a row of tabs
instead of a stack of collapsing sections. Nothing in this release changes anything in the game:
the one new key is a diagnostic that reads, and the menu change is where a setting is drawn plus
two things the menu now tells you that it did not before - same sections, same keys, same
defaults, same hotkeys.

### Added

- **A `DumpBuffs` key under `[Dispatch]`, and the `[buffs]` log tag: a read-only census of the
  game's buff table and stat table.** With `DumpBuffs=1` the dispatch subsystem's existing watch
  loop also walks the parsed `buffinfo` and `statusinfo` records and writes what it finds to the
  log. It reports:

  - every `buffinfo` entry whose `BuffData` object is one of ten classes -
    `VaryCollectDropRate`, `VaryStaticStat`, `VaryStaticStatLevel`, `VaryStat`,
    `VaryStaticStatRate`, `VaryStatRate`, `Loot`, `RegisterItemSellPriceRate`,
    `RegisterCrimePriceRate` and `RegisterFactionOperationRewardRate` - decoded per class, with
    the stat classes narrowed to the entries that reference a money or equipment-drop stat
    (a vanilla table holds thousands of plain stat changes, and printing them all would bury the
    handful that matter). Both are counted in full either way, seen against logged, so the log
    says what it left out.
  - every `statusinfo` row whose name is one of the 19 the game itself resolves by hash at
    startup, `AddMoneyDropRate` above all - the row that name resolves to is what the census
    exists to get - plus a histogram of the unnamed `_statType` byte over every loaded row, so
    the log can say whether that byte is the same 19-value enum the names are.
  - a class histogram, per-class counts, the counted skips, a per-pass line budget (`MaxLines`
    covers it, as it covers every other line this section writes) and a verdict line saying
    whether the layout still looks right at all.

  **It edits nothing, and that is structural rather than a promise.** No hook, no patched code,
  nothing written to the game, no call into a game function: the census is guarded reads and
  `format!`. It is off by default because it is a diagnostic for one investigation over two of
  the largest tables in the game, and its lines carry their own `[buffs]` tag rather than
  `[dispatch]`, so one search finds all of it and none of the mission levers' output.

  The class of a buff effect is read out of the object's own RTTI at runtime, because the kind
  byte the game's constructor switch dispatches on comes off the stream and is not known to be
  stored in the object at all.

- **Two more tables resolved by content: `buffinfo` and `statusinfo`.** Both are found through
  the same accessor template that already finds `gimmickinfo`, `iteminfo`, `FactionNode` and
  `dropsetinfo`, and through the same single scan the dispatch subsystem already makes - so the
  two extra lookups cost nothing measurable at startup and there is still not one bare image
  address in the resolution path. On build 25246367 their manager slots are `0x6C367C8` and
  `0x6C2E328`; `desert-core`'s `#[ignore]`d exe test now asserts both, and that each name is
  still a unique NUL-delimited literal in the image.

### Changed

- **One tab per subsystem, plus Settings and Debug.** The menu used to be four collapsing headers
  on one long page. It is now a tab bar: `Looter`, `Gatherer`, `Dispatch`, `Settings`, `Debug`,
  each tab labelled with the same word as the `[Section]` it draws. A subsystem's tab holds that
  subsystem's own settings and its presets; every page is far shorter than the old scroll, and the
  window opens 700 px tall at scale 1.0 instead of 770.
- **Every key you can bind is on the Settings tab, whichever subsystem owns it.** That is the
  looter's four hotkeys (toggle auto gather, survey, gather nearest, record events) and the
  overlay's menu key, grouped under the name of the subsystem they belong to, along with the rest
  of how the menu looks: open at startup, scale, font size, theme, colour space, HDR paper white,
  and the overlay's own `Enabled`. The overlay has no tab of its own any more, because everything
  it declares is on one of the two shared tabs.
- **Every logging switch is on the Debug tab**, grouped the same way, with one line at the top
  saying that all of it goes to `DesertTooling.log` beside the game: the looter's `Debug`,
  `LogReceived`, `BagTab` and `SurveyLines`, the gatherer's `DryRun` and `Debug`, the dispatch
  subsystem's `LogRecords`, `MaxLines`, `DryRun`, `Debug`, `DumpRaw`, `DumpRewards` and the new
  `DumpBuffs`, and the overlay's `Debug`. The `Diagnostics:` headings they used to sit under are
  gone - on that tab the subsystem's name is the heading.
- **The theme picker that sat at the top of the window is now the `Theme` setting on the Settings
  tab.** It works the way the old picker did - the menu repaints as soon as you choose, listing the
  themes by their full names with a line on each explaining itself - and, being a setting, it is
  written to `Theme=` under `[Overlay]` at once, so the choice sticks. It follows the file the
  other way too: edit `Theme=` by hand while the game runs and the menu repaints within a second.
  There is no longer a picker and a key that could disagree.
- **A tab is dimmed while its subsystem is switched off.** `Enabled=0` under `[Looter]` greys out
  the word `Looter` in the tab bar, so the bar says what is running without opening anything.
- **The footer says whether the ini is saved.** One row along the bottom, always in view: your
  position on the left, as before, and on the right `DesertTooling.ini · saved`, or
  `DesertTooling.ini · saving…` while an edit is still in the debounce. If a read or a write fails,
  that turns red and says why - hovering shows the whole reason, the OS error included. It replaces
  the red line that used to appear under whichever section noticed; every subsystem writes the same
  file, so there was never more than one thing to say. The line "Changes are saved to the ini as
  you make them." is gone with it: the footer says it better.
- The themes name their own tab colours, so the bar is part of each look rather than Dear ImGui's
  blend of it - which came out brown on Enhanced Banner. Enhanced Banner, Gilded Ash, Steel and Blood
  and Crimson Splash were given tab colours (Parchment already had them; Classic keeps Dear ImGui's
  stock ones, as it does for everything), and all six a corner rounding for them (square on
  Enhanced Banner, matching each other theme's frames).
- Library bookkeeping, nothing a player sees: `desert-core` 0.7.0 (a `Field` carries which tab it
  is drawn on, and the two table accessors under *Added*) and `desert-overlay` 0.3.0 (the new window); `desert-looter` 0.3.1 and
  `desert-gatherer` 0.3.1, each of which only says where its fields go (`desert-dispatch` 0.3.0 is
  the `DumpBuffs` key above).

### How to check it

Press **Insert** in game. Expect five tabs, `Looter` first and `Debug` last, and the footer
reading `DesertTooling.ini · saved`. Open Settings, change `Theme` - the menu repaints on the
spot - and watch the footer go to `saving…` and back to `saved`; `DesertTooling.log` carries
`[overlay] [menu] theme: <name> (Theme=<name> under [Overlay], already written to the ini)`, and
`Theme=` under `[Overlay]` in the ini is the theme you picked. Then set `Enabled=0` under
`[Looter]` in the ini by hand: within a second the word `Looter` in the tab bar goes dim.

For the census, set `DumpBuffs=1` under `[Dispatch]` (the last switch on the Debug tab) and
restart: the log gains a run of `[buffs]` lines, the last of them the verdict on whether the
layout still holds. Set it back to 0 afterwards; the pass is the most expensive thing the
section does.

## [0.5.0] - 2026-09-13

Game build 25246367. A MINOR by `VERSIONING.md`'s "what bumps what": two new ini keys, both
defaulted so an install that upgrades behaves exactly as it did, and one label in the F11 survey
that changes (under *Changed*). **Measured on this build on 2026-09-13, both halves:** three
*vanilla* coin pickups paid 15, 14 and 15, and then, with 0.5.0 installed, one pickup at `Money=3`
paid `[recv] item 1 x30` against a bag delta of exactly +30 between two F11 surveys. "A coin
prop reads its block, and the multiplier reaches it" is CONFIRMED IN GAME; the check at the end
of this entry is the one that was run.

### Added

- **A `Money` multiplier under `[Gatherer]`: the coins you find lying in the world, and nothing
  else.** A fifth family, `Money`, beside Foraging, Logging, Mining and Ore, holding the three
  records in the game's gather table that are placed money props:

  | record | key | vanilla |
  | --- | --- | --- |
  | `gimmick_item_common_coin_0001` | 1000183 | 10..15 |
  | `gimmick_item_common_coin_0002` | 1006419 | 100..150 |
  | `gimmick_item_common_silverbar_0001` | 1000712 | 2500..2500 |

  All three pay item `1`, which is the game's **one** money item: the bag names it `Money_Copper`,
  and copper, silver and gold are display units over that one count (2500 copper reads as 25
  silver). So the amount a prop pays *is* the denomination, and a multiplied pickup may show on
  screen as a different denomination than the vanilla one did - that is the display threshold,
  not a fault. The lever is nothing new: it is the same block edit the plugin makes for a bush,
  applied to these three records, and the live re-apply pass reaches them the same way, so a
  change in the menu counts from the next coin you pick up.

  **Read this before raising it.** `Money` multiplies money *lying in the world* and nothing else.
  It does **not** touch what enemies drop, what quests pay, what a coin pouch opens to, what a
  chest holds, what anything sells for, or what a dispatch mission returns; all of those pay as
  they did. And it is the first setting in this plugin that is a *balance* lever rather than a
  convenience one - it changes how fast you accumulate money, not how many berries a bush gives -
  which is why it ships at `1` on purpose and the ini says so in more words than the others get.

  The evidence it rests on (`docs/findings/2026-09-12-water-wells.md` section 13.7): three hand
  pickups of `coin_0001` on 2026-09-13 paid `[recv] item 1 x15`, `x14`, `x15` - every one inside
  its `10..15` block, and varying - against a bag delta of exactly +44 between two F11 surveys.
  Every prop that hands over a pre-built item instance has ever been seen to carry a count of 1, so
  one prop paying 14 and then 15 is its block being rolled, which is the one thing a table edit
  needs. The multiplied half, taken the same day: `Money` moved from 1 to 3 in the menu at 54 s
  (`[live] re-applied ... Money=3: 3 records rewritten, 276 unchanged, 0 skipped; 6 scalars
  written` - the three Money rows and nothing else), an F11 showed ten coin props as `Unarmed`
  with `family=Money` and `Money_Copper x11889` in the bag, one hand pickup logged `[recv] item 1
  x30`, and the next F11 showed the nearest coin gone and `x11919`: a roll of 10 on the `10..15`
  block, times 3, delivered by the live re-apply pass since the table had loaded long before the
  slider moved. The three `gimmick_box_donation_reward_coin_*` records also pay item 1 and are
  deliberately **not** rows: the donation box is where you *give* items to the camp, and what
  comes back is a token, not a payout from that block. A generated test keeps them out. The
  silver-bar record is a row because it is a placed money record, but nobody on this project has
  seen one placed and the player reports there are none; if one exists and ignores its block the
  row is inert, not wrong.

  The generator that owns `collect.rs` used to refuse *any* record paying item 1, so money could
  never ride into `Foraging` by accident. That refusal is now two-way: every family except `Money`
  still refuses item 1, and `Money` refuses anything *but* item 1, both checked against the stored
  rows and again against DMM's clean table body. Neither half is shipped code; it is listed
  because it is the guard rail on the one family that can move the economy.

- **`GatherMoney` under `[Looter]`, default `0`.** The coin props surveyed as `Inert` until now
  only because no family covered them - they carry neither an interaction object nor an item
  instance, and a gimmick like that with a known family is what the looter calls `Unarmed`. With
  `Money` a family, they are, and `GatherUnarmed=1` (the default) plus `GatherMoney=1` would
  forge a pickup at one exactly as it does at an ore dropping. That has never been tried in game,
  and `0` is also what keeps this upgrade behaviour-preserving, so it is off. It is only the
  auto-loot switch: the amount is `[Gatherer]`'s `Money`, which applies to the coins you pick up
  by hand whether or not this is on. No preset touches it.

### Changed

- **The F11 survey lists the placed coin props as `Unarmed` instead of `Inert`.** Same actors,
  new label: they now print in the second group of the listing rather than last, and count under
  `Unarmed` in the census line. Nothing is sent at them unless `GatherMoney=1`.
- The `[gatherer] [ini]` and `[live] re-applied` lines carry `Money=` after `Ore=`, and the
  `[looter] [ini]` line carries `GatherMoney=` after `GatherOre=`. Every other field is where it
  was.
- The record count is 279: the DMM pack's 275, the water well, and the three money records.
- Library bookkeeping, nothing a player sees: `desert-core` 0.6.0 (a new `Family` variant is a
  breaking change for anything matching on it), `desert-gatherer` 0.3.0 and `desert-looter`
  0.3.0 (a new config field each).

### How to check it

This is the check that was run on 2026-09-13 and paid 30. Set `Money=3` under `[Gatherer]` and
`LogReceived=1` under `[Looter]`, then pick up **one** common coin prop by hand. Expect one line
`[looter] [recv] item 1 x30..45` (vanilla paid 15, 14 and 15). If the amount is inside `10..15`, the prop did not read its block and the row is inert;
if it is outside `30..45`, something else paid. Either way the log also shows what was written:
`[gatherer] [gimmick] gimmick_item_common_coin_0001 key=1000183 Money x3 blocks=1 applied 2/2:
10->30/15->45` at load, or `[gatherer] [live] re-applied ... Money=3: 3 records rewritten ...`
right after the ini change.

## [0.4.1] - 2026-09-12

Game build 25246367. The work below is dated 2026-09-12 and **was taken into the game the same
day, on that build** - but not uniformly, and the difference is the point. The water well under
*Added*, the live re-apply pass and the parsed-side offset correction under *Fixed* were exercised
and are confirmed. The four families' plants, wood, rocks and ore are still unmeasured on this
build. `Bugs` is: on 2026-09-13 the same insect item went `x1` at `Bugs=1` to `x3` at `Bugs=3`,
twice (`1000583`, `1004880`), and the Firefly Colony's variable second item came in at `x5`
against a `x3` first - the once-per-unit roll 0.2.0's changelog describes, not a fault.

### Added

- **`Foraging` now also multiplies the water you draw from a water well.** One new record in the
  family, `gimmick_well_0001_parts01`, the filled bucket at the top of the well's crank sequence,
  and the one record in the table the DMM pack never had. The well pays a fixed amount - its
  block's minimum and maximum are both 5 - so unlike a bush there is no roll to widen and the
  multiple is exact: at x3 a well pays **15** water where vanilla pays 5. Measured on 2026-09-13
  under `Foraging`: the vanilla `x5` as a `[recv]` line, and the x3 as a bag delta of exactly +15
  between two F11 surveys either side of the take (`Water x33` -> `x48`). The slider is read when
  the water is **taken**, not when the bucket fills - a full bucket raised at 3 and taken at 6
  paid 30 - because the live re-apply pass rewrites the parsed record and the game rolls the
  amount at grant time.
  Water from a well is gathered out of the world like everything else in `Foraging`, which is why
  it lives there rather than under a key of its own; the `Foraging` help in the menu, the ini
  comment and the README all say so, because "plants, fruit, berries, mushrooms, crops" would not
  make a player guess it.

  **What it does not reach, stated so nobody goes looking.** The breakable water pot
  (`Background_Breakable_66`) and the goods sitting on market stalls (`gimmick_item_trade_*`) are
  *not* multiplied, and are not in any family. They hand the player a **pre-made item instance**
  that already carries its own count, and the game only rolls an amount out of a record's output
  block when there is no such instance to hand over; the well has none, so it rolls its block, and
  the pot has one, so its block is read by nobody. Measured the same day: the pot paid 5 at x3, 1 and
  then 5 at x1 (a partial pickup, then a full sweep), 6 at x10 and 4 at x100 - flat, with no
  relation to the multiplier - while its block read up to 500, and two patched pepper stalls logged
  their `1 -> 3` edit and still granted `[recv] item 1000608 x1`. An unpatched pickup points the
  same way: item `755015` has exactly two source records, both with a **vanilla** `2..2` block, and
  it arrived as `x1` - so whichever prop it came from, the block was not the count (the receipt
  names the item, not the prop, so this is corroboration rather than proof). Reaching those props needs a different lever
  entirely; the open design questions page (`docs/src/dev/open-questions.md`) carries it. The sixteen records are recorded, with the evidence, as
  `records_not_enabled` in `crates/tools/extra-families.json`, and a generated test keeps them out of the
  table.

- **Desert Looter's `GatherForaging` covers the well too**, since its record is a `Foraging` record
  and the looter gates on the family. The well is a four-step sequence - lower the bucket, crank it
  up, the water then sits in the bucket as its own interactable, take it - and the looter only ever
  sends that final pickup, the same one it sends at a bush, so the player still does the cranking.
  **Untested in game**: whether the filled-bucket record shows up as a gather node *before* the
  bucket is raised is an open question on the open design questions page (`docs/src/dev/open-questions.md`), with the check that settles it.

### Changed

- The retired `gen-collect-names.py` (now the `gen-collect-names` tool) owns every row of `crates/desert-core/src/collect.rs`, including the
  hand-written parts it used to drop, so regenerating that file no longer silently loses content.
  Its second input, `crates/tools/extra-families.json`, is **record-keyed**: it names the well by record
  key, stores the item ids the record pays as derived data, and the generator re-derives those from
  DMM's clean table body on every run and refuses to write on any mismatch (or on a record that
  pays item 1, which is money). An earlier item-keyed form of that file expanded water to both of
  its source records and put the pot in the table, which is exactly the mistake the record keying
  exists to prevent. The retired `items.py` (now the `items` tool) is a new offline item cross-reference with a `--loose` mode.
  None of this ships; it is listed because the generator overwriting `collect.rs` wholesale is a
  hazard a future editor will meet.

### Fixed

- **The F11 survey no longer cuts the actors it exists to show.** Its listing was capped at a
  hard-coded 64 lines and sorted by distance, so with a heap of smashed pottery underfoot it
  printed 64 inert shards a metre away and dropped the gather nodes and items further out -
  silently, with the census line at the foot still counting them. Three investigations on
  2026-09-12 read that window as the world (the "5 cups for 5 water" and "36 new actors" figures
  were withdrawn for exactly this). Now: the cap is a `[Looter]` setting, `SurveyLines`
  (default **200**, 16..2000), the listing is ordered **kind-first** - gather nodes, then unarmed
  nodes, items and equipment, interactables, catchables, characters, and scenery last, each by distance - so
  raising the budget only ever adds the least interesting actors and cutting it only ever removes
  them, and a final `[survey] listing capped at N lines ... M more not printed` line names what
  was cut, by kind. A far-off inert prop that prints nothing outside `Debug=1` no longer spends a
  line of the budget either. The kind census was never truncated and is unchanged. Exercised the
  same day in a crowded area (`analysis/logs/DesertTooling-2026-09-13-survey-lines.log`): 192
  actors in range, 192 lines printed in the order `Equipment 9, Item 22, Interactable 11, Catchable
  24, Character 4, Inert 122`, matching the census exactly, no cap line because 192 < 200. And
  once more at `ScanRange=165` in Hernand, 699 actors in range: every piece of equipment, every
  item and every interactable printed (9 + 17 + 21), then 153 of 339 catchables to the cap, and
  the line `listing capped at 200 lines ([Looter] SurveyLines): 499 more not printed -
  Catchable=186 Character=39 Inert=274` - which is the whole fix in one line.
- **The looter refuses the water well's bucket, by record key, before any family switch is
  consulted.** Putting the well under `Foraging` made it a gather node in the looter's eyes too,
  and the 0.4.1 draft shipped that as a QoL guess: "auto-gather saves you the last interact at a
  well, untested". Tested on 2026-09-13 (`analysis/logs/DesertTooling-2026-09-13-well-coin-bugs.log`,
  `t=197`): F9 at a well forged the pickup at `gimmick_well_0001_parts01`, the player received
  `[recv] item 22008 x5` - the first well receipt ever logged, vanilla 5 at `Foraging=1`, in **one**
  `x5` grant rather than five `x1`s - the bucket actor was gone 0.1 s later, and **the well never
  produced another one**. The crank sequence is what respawns the bucket; a pickup from outside
  it leaves the well permanently empty. That is a broken world object, not a duplication exploit.
  `desert-looter/src/config.rs` now carries `WELL_BUCKET_RECORD_KEY` and `never_forge_pickup`,
  `nearest_gather` checks it first, the F9 "nothing to gather" line says a well was refused, and
  the `GatherForaging` help says the switch never covers it. The multiplier is untouched: draw the
  water yourself and `Foraging` still scales it.
- **The item id in a raw `gimmickinfo` output block was read four bytes too high.**
  `desert_core::gimmick::ITEM_AT` and `ITEM_TAIL_AT` pointed at `+5` and `+64`, which are two
  four-byte zero pads; the item id is at `+1` and echoed at `+60`. Confirmed over **all 896**
  output blocks of DMM's clean table body: `u32@+1` is nonzero and equal to `u32@+60` on
  896/896, and `u32@+5` and `u32@+64` are zero on 896/896. Nothing caught it because the unit
  tests built their synthetic blocks at the same wrong offsets the code read them at, so the
  code and its tests agreed with each other about a layout neither shared with the game.

- **The same mistake on the parsed side**: `desert-gatherer`'s `BLOCK_ITEM` pointed at `0x6C`,
  which is always zero, and is now `0x68`. The list entry's `ENTRY_ITEM` field is not a second
  copy of the item id at all - it is the entry's own key, zero on every gather record - and the
  live re-apply now checks it against the zero it should be instead of against an item id.

- **What this did and did not break, stated plainly.** Load-time yields were never affected:
  `multiply` only ever writes the two `u64` scalars at `+42` and `+50`, and those offsets were
  right. The live re-apply was **not** broken either, but only by accident - every field
  involved read zero, so its "is this the block I remembered" guard compared zero against zero
  and passed trivially. That is the trap worth recording: correcting only the disk half would
  have made `remember` store real item ids while `reapply` kept reading zeros, turning a
  working feature into a silent no-op. Both halves move together for that reason.

- The detected population is unchanged, and deliberately so. `block_ok` gained the real
  item-id comparison and **kept** the old one as a pad-equality check, which is not redundant:
  dropping it grows the detector from 573 lists / 896 blocks to 589 / 1038, and the 16 extra
  lists are chests, dig sites and dungeon loot rather than gather nodes. So the correction
  changes no yield anywhere. The DMM pack oracle still reproduces every edit exactly - 275
  records, 587 blocks, 1174 offsets.

- A new `#[ignore]`d test in `crates/desert-core/tests/gimmick_real.rs` asserts the item offsets
  against the real table: `peony_01`'s first block must read item 757006 at 4..=7 - a number
  learned from the game's own pickup event, not from these bytes - and **no** block anywhere in
  the body may have an item id of 0, which is what every one of them had before. It skips with
  a banner when the clean body is absent, like the pack oracle beside it.

- **The parsed-side offset is now verified in game.** It could never be tested natively - it is a
  read into memory the game itself parsed - and the check named here was the `[gatherer] [live]
  re-applied` line after changing a multiplier while playing. That line was produced **nine** times
  over the session of 2026-09-12 on build 25246367, across nine slider changes, and reported
  **`0 skipped` every time**, with no `[live] WARN` naming a block item id. **That confirms two
  things and no more**: the live re-apply path works end to end, and `BLOCK_ITEM = 0x68` is right,
  since a wrong one is exactly what would have surfaced as a jump in `skipped`. It says nothing
  about whether any given family multiplies correctly in play - that is measured one record at a
  time, and on this build only the water well has been (see *Added*). The disk-side
  `ITEM_AT`/`ITEM_TAIL_AT` correction is carried by the 896/896 check against DMM's clean body,
  which needs no running game at all.

## [0.4.0] - 2026-09-11

Game build 25116796.

### Added

- **A fourth subsystem, `[Dispatch]`.** It watches the dispatch missions ("faction
  operations") the game parses, and the reward rows those missions name in the `dropsetinfo`
  table, logs what is in them tagged `[dispatch]`, and edits five of their fields - four
  settings over five fields, because the reward multiplier writes both ends of a min/max
  pair - to whatever the ini asks for. It installs **no hook** and patches **no game code**:
  everything runs on its own thread over records the game has already parsed.

  It is on by default and costs a pointer read per record every two seconds. Set
  `[Dispatch] Enabled=0` before launch and nothing in the game is read at all - and that holds
  for the whole session: turning it back on mid-game, from the ini or from the menu, does nothing
  until the next launch, because there is no pass left to wake up. (`Enabled=0` *while the game
  runs* is the revert, and that does work both ways.) `LogRecords`, `MaxLines`, `Debug`,
  `DumpRaw` and `DumpRewards` are the diagnostic half; `MaxLines` caps every line one pass
  writes, raw hex dumps included, and a pass logs only the missions and reward rows it has not
  logged before.

- **Four settings that change dispatch missions**, all shipping at vanilla so a fresh install
  changes nothing until you ask:

  - `Speed` (1..100) divides every mission's duration. Vanilla runs 2h to 96h; `Speed=4` turns
    a 16h mission into a 4h one. No mission ever goes below 6 minutes. It reaches missions
    already under way: the game compares a mission's progress against the duration in the table
    on every tick, so lowering the duration can finish a mission that is already out.
  - `Rewards` (1..100) multiplies how much of each item a mission pays. Both ends of every
    reward range are scaled together, so 2-3 becomes 6-9 at x3, and only the 219 reward rows
    dispatch missions actually name are touched - never the game's wider drop table. It is not
    subject to the game's 10x reward clamp, which sits further downstream. It applies to rewards
    already waiting to be paid, because the game reads the amounts out of the table at the moment
    the items land.
  - `NoSkillRequirement` clears the skill a mission demands of an assigned worker, on the 147
    missions that demand one. The bonus a mission pays for a *skilled* worker is a different
    field two bytes away and is deliberately left alone.
  - `AnyOperatorCount` lets every mission start with a single worker. 693 of the game's 936
    missions already ask for one, so this changes the other 243.
  - `DryRun` logs every change that would be made and writes nothing, exactly like the
    `[Gatherer]` key of the same name.

  A change takes effect within about a second. `NoSkillRequirement` and `AnyOperatorCount` are
  checked when a mission *starts*, so a mission already out keeps running under the rules it
  started with - except a **repeating** mission, which re-checks on every restart and so stops
  with an error message at its next restart once the plugin is gone.

  Turning a setting back - or `Enabled=0` while the game runs - puts every mission and reward
  row back to the value it had before the plugin touched it: each one is remembered the first
  time the pass sees it and never re-derived, so applying twice is applying once and reverting
  is exact.

- One line per mission carries its node, key, group, duration in tenths of an hour and in hours,
  operator counts, combat power, step count, the skill it **requires**, the skill it pays a
  **bonus** for, the reward rows it names and its condition keys. The pass ends with the counts,
  a condition-key histogram, a skill census and a verdict saying whether the offsets still look
  like the right ones at all.

### Fixed

- The static-info accessor scan in `desert-core` saw only one of the four encodings the compiler
  emitted for the same template, reaching 111 of the game's 149 tables. All four are scanned now,
  which is what makes `FactionNode` and `dropsetinfo` reachable by content rather than by
  address.

### Note on saves

- **The `[Dispatch]` settings are not saved into your game.** The mission and reward tables are
  read from the game's own files every launch, so setting everything back to 1 and 0 restores
  vanilla, and removing the plugin leaves nothing to undo. `Rewards` banks nothing either: a
  reward still waiting on you is worked out from the table at the moment it lands, so set it back
  to 1, or remove the plugin, and what is waiting pays vanilla.

- **Nor, on this game build, does anything else.** The game has code to bank a single percentage
  figure for a finished mission in the save, and part of that figure is a bonus for sending more
  workers than the mission needed - which is the one thing `AnyOperatorCount` could have
  inflated, since it tells the game every mission needs only one worker. **Both of the switches
  that code sits behind are off on build 25116796**, measured in game: no mission defers a
  payout, and the figure ignores the worker count entirely. So nothing any `[Dispatch]` setting
  does reaches your save on this build.

  The plugin reads both switches at startup and prints them on the `[banking]` line of
  `DesertTooling.log`. **That line is the check after a game update**, because these are the kind
  of switch an update can flip, and it is the only thing that would tell you.

  The warning is kept rather than dropped because the code path is real. If a future build turned
  those switches on, finishing a mission with `AnyOperatorCount=1` would bank a bigger figure
  than you earned, on the 142 of the game's 936 missions that can repeat, and it would pay out
  later even with the plugin gone - bounded to the missions finished with the setting on,
  clearing itself as those rewards landed, and not a corrupted save. `Speed` and
  `NoSkillRequirement` are nowhere in that figure and leave nothing behind either way.
  `DesertTooling.ini`, both READMEs and the in-game menu all say so, and
  `docs/reference-internals.md` section 20.18 carries the measurement and its evidence level.

## [0.3.0] - 2026-09-08

Game build 25116796.

**Three plugins become one. You must delete the old files.** `DesertLooter.asi`,
`DesertGatherer.asi` and `DesertOverlay.asi` are replaced by a single `DesertTooling.asi`, their
three ini files by a single sectioned `DesertTooling.ini`, and their three logs by a single
`DesertTooling.log` whose every line carries the subsystem that wrote it. Nothing is migrated:
the old ini files are not read, and the new one is written with every key at its default the
first time the plugin runs.

### How to upgrade

1. Delete `DesertLooter.asi`, `DesertGatherer.asi` and `DesertOverlay.asi` from `bin64`, along
   with their `.ini`, `.log` and `.overlay.ini` files.
2. Extract this release into `bin64`: `DesertTooling.asi` and `DesertTooling.ini`.
3. Re-enter your settings, either in the ini or from the in-game menu (`Insert`). Your old
   multipliers and hotkeys are not carried over.

**Leaving an old `.asi` in place is worse than untidy.** Two copies of the same plugin patch the
same game function, and the second trampoline overwrites the first one's stolen bytes: that is a
crash to desktop, not a degraded mod. So the plugin now asks the Windows loader for
`DesertLooter.asi`, `DesertGatherer.asi` and `DesertOverlay.asi` before it installs anything, and
if any of them answers it installs *nothing*, starts no subsystem, and writes the file to delete
into the log:

```text
[tooling] REFUSING TO START: DesertLooter.asi still loaded in this process alongside DesertTooling.asi
```

The session then runs on the old plugin alone - playable, just not this one.

### Changed

- **One `.asi`.** `desert-tooling` is the workspace's only `cdylib` and the only `DllMain`.
  `desert-looter`, `desert-gatherer` and `desert-overlay` are `rlib`s linked into it, entered
  through `start()`, and are no longer versioned or released on their own. The host-exe gate
  (`crashpad_handler.exe` gets nothing), `DisableThreadLibraryCalls`, the hand-off to a thread and
  the never-panic rules are all in that one place now instead of three.
- **One ini, in sections.** `DesertTooling.ini` carries `[Looter]`, `[Gatherer]` and `[Overlay]`,
  and every key keeps the name, default, range and meaning it had. Each subsystem reads only its
  own section through the new `desert_core::ini::lines_in_section`, so the three `Enabled` keys -
  and the two `Debug`s, and `DryRun` - no longer collide. Each still polls the file once a second
  and picks its own section back up, exactly as before, and the in-game menu still edits it in
  place, replacing only the values of the keys it draws and only under the right header.
- **One log, tagged.** `DesertTooling.log` replaces the three. Every line now reads
  `[  12.345] [tid  1234] [gatherer] ...`, so `just log | grep '\[gatherer\]'` is what the three
  files were for. The tag comes from the calling crate's own `LOG_TAG`, which is what let hundreds
  of existing log call sites move without being touched.
- **No more `*.overlay.ini`.** The schema *file format* is gone, along with the overlay's
  once-a-second scan of `bin64` for it. Each subsystem still declares its settings as a
  `desert_core::schema::Section` in its own `config.rs` - that is still the one place a menu
  setting is added - but `desert-tooling` now collects all three at startup and hands them to the
  menu directly. Delete any `DesertLooter.overlay.ini` or `DesertGatherer.overlay.ini` you have;
  nothing writes or reads them any more.
- The menu no longer greys a section out as "not installed". Every subsystem ships in the one
  `.asi`, so the question answers itself; the mechanism is still there for a section that comes
  from somewhere else.
- The overlay's own settings (`Enabled`, `Debug`, `KeyMenu`, `ShowOnStart`, `Scale`, `FontSize`,
  `HdrBrightness`, `ColorSpace`, `Theme`) now have a menu section of their own, under `[Overlay]`,
  like the two subsystems it draws. They are still read once at startup, so a change to them still
  needs a restart, and the section says so. `Font` is the one key that stays hand-edited only: its
  value is a file name, an absolute path or an empty string, optionally suffixed `:N` for a `.ttc`
  face, which no menu widget can express. It is read as before and the menu leaves it alone.
- **A subsystem only reacts to its own section.** One file means the menu's write of a `[Looter]`
  key moves the modified time the gatherer's thread is watching, and vice versa. Each subsystem now
  compares the section it just parsed against the values it is already running on and does nothing
  when they match, so dragging a slider in one section no longer fills the log with another's
  `[ini] reloaded:` lines - or, worse, fires the gatherer's re-apply pass over every remembered
  record once a second for a setting that has nothing to do with it.
- The release zip is one package again: `DesertTooling.asi`, `DesertTooling.ini`, this changelog,
  the README and the licence, flat at the archive root. The DMM data pack
  (`DesertGatherer-DMM`) is unchanged and still has its own tag and its own zip.

### Added

- The stale-`.asi` guard described above, and a matching warning from `just install` when one of
  the three old files is still sitting in `bin64`.
- One thread per subsystem, started from `desert-tooling`'s own thread after the log is open and
  the ini has been seeded. The gatherer is started first and is never made to wait behind
  anything: it hooks the gimmickinfo record loader, which the game reads while the level is still
  loading, so the timing of the three separate DLLs is reproduced exactly rather than being
  serialised into one thread with the looter's 20-second boot grace in front of it.
- `DesertTooling.ini` is seeded from all three schemas at once when the file is absent
  (`schema::create_ini_if_missing_all`), before any subsystem thread starts - which is also what
  keeps the looter's once-a-second ini poll from firing a spurious reload on its first tick.
  The create is `create_new`, the OS's own atomic "only if absent", so an existing ini is never
  read, rewritten or replaced.
- The banner line names all four versions: `Desert Tooling 0.3.0 loaded, pid 1234 (looter 0.2.0,
  gatherer 0.2.0, overlay 0.2.0)`.
- A test in `desert-tooling` parses the shipped `DesertTooling.ini` - the very bytes that go into
  the release zip - with all three subsystems' own parsers and requires each one to read back its
  `Config::default()` with no warnings. Each plugin used to carry that test against its own
  template, where it repeatedly caught a default changed in code and not in the ini; with one
  shipped file it is stronger, because a key that landed under the wrong `[Section]` fails it
  twice over.

### Fixed

- The overlay's `ui.rs` and `trace.rs` wrote straight to the logger instead of through the tagged
  macro, so their lines - including everything hudhook says - came out untagged while every other
  line carried its subsystem. Invisible when the overlay had a log to itself; an inconsistency in
  a shared one. They are `[overlay]` now like the rest.

## Desert Looter, before the merge

The auto-loot subsystem, released on its own up to 0.2.0. Its `.asi`, its `DesertLooter.ini`
and its `DesertLooter.log` are what 0.3.0 above folded into `DesertTooling.asi`; everything
these entries describe about what it *does* is still true, under `[Looter]`.

### [0.2.0] - 2026-09-08

Game build 25116796. Verified in game on 2026-09-08: all eight signatures resolved
(`[sig] 8 found, 0 missing, 1 actor-manager vtable(s)`), the two info-manager slots resolved by
content, `DesertLooter.overlay.ini` was current, insects and fish were caught by hand and by auto
mode, and the session logged no warnings.

#### Added

- **Catches insects and fish.** Auto mode and the gather key now also target
  the small creatures the game lets you catch by hand, inside the same
  `GatherRange`. A catch is not a pickup: it is the game's own
  `TrocTrPushCharacterToInventoryOnceTimer` event with an 8-byte payload,
  forged byte for byte from catches recorded live with `KeyRecord` (F7) on
  build 25116796. Fish use the identical event and payload; nothing about the
  send differs between the two. The steal check runs for a catch exactly as it
  does for a node or a ground item, so a creature the game counts as someone
  else's is refused and remembered. New keys `GatherBugs` and `GatherFish`,
  both default `1`, each switching its own kind off. Both are in Desert
  Overlay's menu as *Catch insects* and *Catch fish*, and no preset button
  touches either.

  **Only creatures of a class seen caught by hand are targeted.** Which kind
  a creature is comes from the interaction-category byte on its own status
  component (`ClientStatusActorComponent+0x5A`), which turns out to be a
  species class rather than per-actor noise: insects read `0x80` (six
  catches, four item ids), fish read `0x23` and `0x83` (four catches, item
  ids 29817, 29805 and 29804). Anything else is skipped, and says so once per
  class per session:

  ```text
  [gather] catchable creature cat=2C at 8 m is not a known bug/fish class; skipped (catch one by hand with F7 recording to add it)
  ```

  This replaces the first cut, which took any actor with type byte 6 and
  status kind 0. That rule would have grabbed birds in flight - lake surveys
  found them 9-25 m overhead reading `cat=20`, passing the type-and-status
  test perfectly - along with three unidentified ground and water species
  (`cat=2C`, `44`, `65`). The type byte still gates, because the class byte
  alone does not: type-05 characters read `cat=80`, `8C` and `90`.

  What to expect in the log:

  ```text
  [event] TrocTrPushCharacterToInventoryOnceTimer id=2048 payload=8 dispatch=1 (as expected)
  [gather] auto: bug cat=80 (Bug) eid=B01002C3 at 3.4 m -> request #7 parked
  [event] enqueued PushCharacterToInventory (Catch) for eid=B01002C3: event 0x...
  ```

  If the descriptor is not found the line reads
  `[event] TrocTrPushCharacterToInventoryOnceTimer: ...; bugs will not be caught`
  and everything else carries on unchanged.

  **Insects verified in game on build 25116796 (2026-09-08):** the first field
  session caught six insects in a row with no false positives - no non-insect
  was ever targeted - and all six read interaction category `cat=80`.
  **Fish verified in game the same day:** with `GatherFish=1` and every other
  switch off, auto mode caught **seven fish in a row** at 3.6-5.8 m, each one
  running the full path - `[gather] auto: fish cat=23 (Fish) eid=...`, then
  `[event] enqueued PushCharacterToInventory (Catch)`, then `[recv] item 29805
  x1` for the first and `[recv] item 29804 x1` for the other six, then
  `[gather] fish cat=23 eid=... gone after 0.1 s`. No false targets, no
  refusals and no `ownership unknown`. All seven read class `0x23`; `0x83` is
  on the fish list from hand catches, but the plugin has not yet been watched
  taking one. Two unknown classes were in range at 5 m, `cat=57` and `cat=2C`,
  and both were skipped with the once-per-class line exactly as designed.

  **The class lists grow from field logs, not from guesses.** A creature is
  recognised structurally, with no name lookup: type byte 6, status kind byte
  0, and a class byte on one of the two lists above. Only classes that have
  been caught by hand and logged are on those lists, so the failure mode is
  passing something over, never grabbing it. The survey (F11) prints `type=`,
  `cat=` and `status=` for every character-shaped actor, and the skip line
  names the class directly, which is all the evidence a new entry needs.
  The reference mod's own test for this (`ClientStatusActorComponent+0x273 == 6`)
  reads 0 on this build for a confirmed insect and is not used.

  **Type-3 creatures with a known class are included too (2026-09-08).** The
  Firefly Colony is caught by hand with the same event as every other insect
  but surveys as `type=03 cat=80`, where every creature caught before it read
  `type=06`; it was classified as a plain `Character` and never targeted. The
  type gate is now the set {3, 6} rather than the single value 6, so a colony
  is `Catchable` and is taken under `GatherBugs` like any other insect. The
  class byte still decides everything - type 3 is mostly NPCs (`cat=21`, `33`,
  `66`, `71`), and none of those is a known catch class, so nothing about
  which creatures are taken changes apart from the colony itself. Note that a
  colony grants a second, variable-count item by a separate path; both items
  do follow Desert Gatherer's `Bugs` multiplier, the second one with variance
  - see Desert Gatherer's changelog for what to expect from it.

  The pre-check in front of the game's own steal check moved with it. It used
  to run only for type bytes 4, 5 and 6, since those are the branch that reads
  a target's owner record; the status-component and transform reads that
  follow that branch happen for **every** non-gimmick type, so a type-3
  creature was reaching them unchecked. The owner-record check is still asked
  only of types 4-6, and the other two are now asked of everything except
  gimmicks, whose path is untouched.
- `Debug`, `LogReceived` and `BagTab` are now in Desert Overlay's menu, grouped at the bottom of
  the Desert Looter section under a `Diagnostics:` heading, and so are also present in a
  plugin-generated ini. `Debug` and `LogReceived` are checkboxes; `BagTab` is a number input over
  -1..15, where `-1` is the "auto" the parser has always accepted (the tab with the largest
  capacity). Nothing about what the keys do has changed - they were simply invisible to anyone who
  had not read the shipped ini.
- The plugin now writes `DesertLooter.ini` itself when the file is not there at all, with every
  key at its default and a short header saying where it came from. Dropping `DesertLooter.asi`
  into `bin64` on its own is now enough: the first launch leaves a file to edit, either by hand or
  from Desert Overlay's menu, instead of nothing. The commented template that explains every key
  still ships in the release zip and is still the better starting point; the generated file is
  bare. An existing ini is never read, rewritten or replaced, so this cannot touch your settings.
  Logged as `[ini] DesertLooter.ini was missing, so it was created with every key at its default`,
  or `[ini] WARN could not create DesertLooter.ini: ...; the defaults are in effect` if the folder
  is not writable - in which case the plugin runs on its built-in defaults exactly as before.
- Per-family gather switches `GatherForaging`, `GatherLogging`, `GatherMining` and `GatherOre`,
  default `1`, the same kind of gate `GatherItems` and `GatherGear` are for ground items. When a
  family is switched off, the "nothing found" message now says how many nearby nodes were skipped
  for that reason.
- `config::schema()` declares every ini key, its default and its widget for Desert Overlay's menu,
  including the four `Key*` bindings as key pickers and the four gather presets, which moved here
  from the overlay. The plugin writes it as `DesertLooter.overlay.ini` beside `DesertLooter.ini` at
  every start, logging `[schema] wrote ...` / `[schema] ... is current` / `[schema] WARN could not
  write ...`; editing that file has no effect, and the overlay redraws its section from it within a
  second of a change. This is what lets Desert Overlay draw the Desert Looter section without any
  Desert-Looter-specific code of its own.

#### Changed

- The release zip now bundles Desert Overlay: `DesertOverlay.asi` and `DesertOverlay.ini` sit at
  the archive root beside the plugin's own four files, so extracting into `bin64` installs the
  in-game settings menu along with the plugin. Press `Insert` to open it. It is optional, changes
  nothing about the hotkeys or editing `DesertLooter.ini` by hand, and greys out the section of any
  plugin that is not loaded. Desert Overlay is versioned and released separately; a mod zip carries
  whichever version was current when the mod was released.
- `DesertLooter.ini` is now re-read while the game runs: the plugin thread checks the file's
  modified time once a second and reloads on change, logging `[ini] reloaded: ...` in the same
  format as the startup `[ini]` line. Every key is live, including the hotkey bindings. A file that
  is missing, empty or caught mid-write is skipped and retried on the next check. `AutoGather` only
  takes effect on a reload when its value actually changed, so reloading for another key does not
  undo an F10 toggle.
- `Enabled=0` no longer keeps the plugin out entirely. The two game hooks are always installed at
  load, since that can only be done safely while the game is still loading, and `Enabled` now gates
  everything else: scanning, gathering, hotkey actions, `[recv]` logging and the startup beep.
  Setting it back to `1` in the ini while the game runs brings the plugin back without a restart.

#### Fixed

- Gather nodes are now put to the game's own steal check exactly like ground items, which were the
  only thing asked about before. The fruit trees and food plants inside a settlement, which the game
  counts as stealing and offers as "Steal" rather than "Gather", are skipped instead of harvested;
  the same plants in the wild are unaffected. A node the game says is owned is logged as `[event]
  NOT sent for eid=...: the game says taking this would be stealing; skipped` and is left alone for
  the rest of the session.

### [0.1.1] - 2026-09-07

Game build 25116796.

#### Fixed

- At a full bag, a node whose item was already stacked in the bag was refused until the plugin had
  seen one pickup of that node type with a free slot ("yield of this node not learned yet"), which a
  full bag never allows. The stacking rule now reads the items a node can give from the node's own
  gimmick record (its resource-output list, `record+0x278` on this build) and requires a stack of
  every one of them; `DesertLooter.yields` only refines the amount. The first time a node type is
  considered at a full bag, the log lists what its record declares (`[yield] record N name
  declares ...`).
- A full bag logged only the first refusal reason per fill, so a ground item's "needs a free slot"
  hid the real reason for the gather nodes beside it. Each distinct reason is now logged once, with
  the node's name.

#### Changed

- Clippy-clean on both build targets: nine lints fixed mechanically (`map_or` to `is_none_or` /
  `is_some_and`, range checks to `contains`, one redundant closure) and `# Safety` sections added to
  the two hook callbacks. No behaviour change.
- The never-panic rule is now enforced by the compiler: workspace lints deny `unwrap`, `expect`,
  unchecked indexing and slicing, `panic!` and undocumented `unsafe` blocks in shipped code, and the
  sites that relied on review (byte helpers, the heap-scan loops, the built-in signature parse) were
  rewritten to bail out instead. No behaviour change on any input the old code handled; inputs that
  would have panicked now take the function's existing failure path.

### [0.1.0] - 2026-09-07

Game build 25116796. The first tagged release (`desert-looter-v0.1.0`): the plugin does what it
exists to do and has been verified in game on that build. Development before this was untagged and
unreleased; the working numbers used along the way are abandoned rather than renumbered.

#### Added

- Automatic gathering of the four gather families: Foraging, Logging (the firewood cut from felled
  logs), Mining and Ore. It works by sending the game its own `PickUpItem` event, forged byte for
  byte, so nothing is simulated and no input is faked. Ore veins and rocks are mined outright,
  without a swing.
- Plain ground items (`GatherItems`) and, off by default, dropped weapons and armour (`GatherGear`).
  Every ground item is put to the game's own steal check first, so nothing the game would count as
  stealing is taken.
- A bag gate: `BagTab`, `StackLimit` and a full-bag check that mimics the game's own inventory
  behaviour. At a full bag only a stack the player already carries is grown, and repeated refusals
  switch auto mode off.
- Yield learning: `DesertLooter.yields` caches which item a node gives, learned while playing, and
  the stacking rule at a full bag reads it. It relearns itself if deleted.
- Hotkeys, all rebindable: F9 gathers the nearest eligible node once, F10 toggles auto mode, F11
  writes a survey of everything nearby to the log, and F7 is the event recorder. It records every
  event the game queues until pressed again.
- `LogReceived`, default `0`. With `LogReceived=1` the plugin logs every item the game hands the
  player as `[recv] item <key> x<count>`, whether or not the plugin caused the pickup, capped at 500
  lines a session. It is how Desert Gatherer's yield numbers were measured.
- Pacing and reach settings: `GatherRange`, `GatherInterval`, `NodeCooldown`, `GatherUnarmed`,
  `ScanRange`, `Enabled`, `Debug`, and the four key names.

#### Known limitations

- The signature scanning is content-based, but `desert-looter/src/tables.rs` still holds hard-coded
  RVA slots (`GIMMICK_INFO_SLOT` and friends) for build 25116796. They are what a game update breaks
  first.
- Creature catching is undecided: neither implemented nor ruled out.

### Pre-release history

Everything before 0.1.0 is development, not releases. The plugin was written on 2026-09-06 in a run
of untagged commits: the ASI skeleton and the eight byte signatures, the `ClientActorManager` RTTI
vtable lookup and record classification, the survey and single-gather hotkeys, then automatic
gathering, the unarmed-node path that mines veins outright, ground items with the steal check, and
the bag rules. The workspace split came last: the plumbing shared with Desert Gatherer (logger,
guarded reads, hooks, PE/RTTI, patterns, ini, the gather-record table) moved to `desert-core` with
no behaviour change. None of this was tagged or released, and no version number from that period is
meaningful; 0.1.0 is where the history starts.

## Desert Gatherer, before the merge

The gathering yield multiplier, released on its own up to 0.2.0. Its settings are the
`[Gatherer]` section now; nothing about the multipliers, the hooks or the re-apply pass
changed in the merge.

### [0.2.0] - 2026-09-08

Game build 25116796. The catch multipliers were verified in game on 2026-09-08 with `Bugs=10` and
`Fish=10`: the record-loader and catch hooks both installed, and the session logged 14
`[catch] bug class=80 -> x10` and 12 `[catch] fish class=23 -> x10` lines with no warnings.

The live re-apply was verified in game on 2026-09-08: changing `Foraging`
from the overlay while playing logged `[live] re-applied ... 82 records rewritten, 193 unchanged,
0 skipped; 644 scalars written` within 150 ms of the ini change, the next gather paid out at the
new rate, and setting it back to 1 restored vanilla the same way.

#### Added

- **Bugs and Fish: two more multipliers, for the creatures caught by hand.**
  Insects and fish are not gather nodes - they are characters taken with
  `TrocTrPushCharacterToInventoryOnceTimer`, and the amount granted is a hard-coded
  constant in the game's code, not a field of any record. So this pair is not a table
  edit like the four families: it is a 13-byte inline patch on the instruction that
  loads that constant (`docs/reference-internals.md` section 17), installed at startup
  after the plugin has scanned for a 21-byte signature that hits exactly once and
  checked, byte for byte, that what it is about to overwrite is the `mov r8d,1` and the
  `lea` it expects. A stub calls back into the plugin with the creature's actor, the
  callback reads the type byte and the interaction class byte through
  `desert_core::safe`, and the value it returns becomes the count. New keys `Bugs` and
  `Fish`, both `1..100`, both defaulting to 1, both in the in-game menu under the same
  **Yield multipliers:** heading as the four families.

  Unlike the families, a change here needs no re-apply pass of any kind: the multiplier
  is read at the instant of the catch, so it takes effect on the **next catch**.

  Log lines to expect: `[catch] hook at +0x2A74151 -> stub 0x...; original bytes: 41 B8
  01 00 00 00 48 8D 95 D0 01 00 00` once at startup, then one `[catch] bug class=80 ->
  x3` or `[catch] fish class=23 -> x3` per multiplied catch (capped at 500 lines a
  session). `DryRun=1` logs `[dry] fish class=23 would be x3, granting 1` and grants
  one; `Enabled=0` grants one silently.

  Only insects and fish the plugin has a **recorded hand catch** for are multiplied -
  class bytes `0x80` (insects) and `0x23`/`0x83` (fish), the same lists Desert Looter
  targets from. Anything else that reaches the same code is left completely alone and
  reported once per class per session (`[catch] class=2C not a known bug/fish class;
  vanilla`). That matters because the function this patches has five callers and only
  one of them is the catch event; the class gate is what keeps the multiplier off the
  other four.

  **Type-3 creatures with a known class are multiplied too (2026-09-08).** The Firefly
  Colony is caught by hand with the same event as every other insect but its actor reads
  `type=03 cat=80`, where every creature caught before it read `type=06`; the hook saw a
  type it did not recognise, returned the vanilla 1 and said nothing at all, so `Bugs=10`
  quietly did nothing for it. The type gate is now the set {3, 6} rather than the single
  value 6, and the class byte still decides everything, so the colony's first item now
  follows the `Bugs` multiplier exactly. **Its second item, the variable one, is verified
  to scale too** (measured in game, `docs/reference-internals.md` section 17.10.7): the
  game rolls it once per unit of the first item, so the multiplier turns one roll of its
  own 1-3 drop into N independent rolls. That lands it at roughly **twice** the slider on
  average, with real variance rather than a fixed number - `Bugs=10` gave 19, 20, 22 and
  27 across four colonies where vanilla gave 1 or 2. Nothing there needs fixing; it is
  the game's own drop rule applied to a multiplied count.

  To stop that costing a field session again, a **known** bug or fish class byte arriving
  on a type outside the set is now reported once per `(type, class)` pair per session:

  ```text
  [catch] type=05 class=80 is a known class on a non-catchable type; vanilla (logged once)
  ```

  Nothing is multiplied on the strength of that line - the creature is still granted
  vanilla - and everything else stays as silent as it was, so the four non-event callers
  of the patched function still say nothing.

  **The game-update caveat, stated plainly: this is the one part of Desert Gatherer that
  is a patch on code rather than on data, so it is the first thing a game update breaks.**
  When it does, the plugin refuses to patch and says so once (`[catch] signature not
  found; catch multipliers off`, or a line printing the bytes it found instead of the
  ones it wanted), and everything else - the four family multipliers, the live re-apply -
  carries on unaffected.

  **Verified in game on 2026-09-08**, build 25116796, with `Bugs=10` and `Fish=10`. Three
  insects caught by hand before auto mode was switched on each arrived as a single
  `[recv] item 1001323 x10`; auto mode then took three more insects (`1001245` once,
  `1001323` twice) and seven fish - six of class `0x23` (`29805`) and one of class `0x83`
  (`29816`), the first class-`0x83` fish the plugin has taken itself - every one of them
  at `x10`. Each count arrived as **one** `xN` receipt: the game's inventory add neither
  clamps a count above 1 nor splits it into separate `x1` lines, so the multiplied amount
  lands in a single pickup. Every creature vanished normally, 0.1-1.2 s after the catch.
  The signature, its uniqueness and the thirteen stolen bytes are checked against the real
  `CrimsonDesert.exe` by `just test-game` and `just sigscan`, and every byte of the stub
  was verified against a disassembler.

  **The multiplier applies to catches you make by hand too**, not only to the ones Desert
  Looter takes for you - the patch sits in the game's own grant routine, downstream of
  whatever asked for the catch. That is intended behaviour, not a side effect to work
  around: `Bugs=10` means ten insects per insect, however you caught it.

- **A changed multiplier now reaches the game on the next gather, not the next launch.** For every
  gather record the load-time hook already remembers the vanilla minimum, maximum and item id of
  each output block, plus the record's index, in a fixed table - even at `Enabled=0` and `1x`,
  since vanilla is the only fixed point a later change can be computed from. When
  `DesertGatherer.ini` changes, right after the `[ini] reloaded:` line the plugin walks those
  remembered records through the game's own record manager, finds each already-parsed object and
  its output list, checks the record's key and each block's item id against what was remembered,
  and writes vanilla times the current multiplier - never a value already sitting in the block
  scaled again. Blocks already at the wanted value are left alone, and a mismatch (not loaded yet,
  key or item id changed, list count changed, unreadable) skips that record or block rather than
  guessing. `Enabled=0` now means vanilla yields even for records the game already loaded;
  `DryRun=1` logs what would be written and writes nothing. Logged as `[live] re-applied
  Foraging=10 Logging=1 Mining=1 Ore=1: 82 records rewritten, 193 unchanged, 0 skipped; 246
  scalars written` (`[dry]` under `DryRun`, and `Foraging=1 Logging=1 Mining=1 Ore=1 (Enabled=0)`
  at `Enabled=0`), with a `[live] WARN ...` line naming the reasons whenever something was
  skipped, and, under `Debug=1`, one line per rewritten record.

#### Fixed

- The README, the shipped ini's header and the menu notice originally said a changed multiplier
  shows on the next gather because the game reloads its table a few seconds after use. That was
  never true: the game reads all 13,906 `gimmickinfo` records in one preload pass about nine
  seconds after launch and keeps the parsed objects for the whole session, and the load-time hook
  only runs inside that read. Earlier in this cycle the docs were corrected to say "next game
  start" instead, which was accurate for what the plugin did at the time. The re-apply mechanism
  under Added above makes "next gather" true again, this time for real, so the docs now say that
  throughout.

#### Changed

- **The shipped `DesertGatherer.ini` now sets all four multipliers to `1` (vanilla) instead of
  `2`.** The plugin's built-in default has always been `1`, and the README's settings table has
  always documented `1`, so the template was the odd one out: installing the mod quietly doubled
  every yield before you had chosen anything. Raise the families you want, in the ini or from
  Desert Overlay's menu. **If you extract a new release zip over an existing install it replaces
  your `DesertGatherer.ini`**, so back it up first or re-enter your multipliers afterwards - this
  is true of any release, but it is the one that will change your yields.

#### Added

- `Debug` is now in Desert Overlay's menu, at the bottom of the Desert Gatherer section under a
  `Diagnostics:` heading, and so is also present in a plugin-generated ini. `DryRun` stays where it
  was, near the top. Nothing about what the key does has changed - it was simply invisible to
  anyone who had not read the shipped ini.
- The plugin now writes `DesertGatherer.ini` itself when the file is not there at all, with every
  key at its default and a short header saying where it came from. Dropping `DesertGatherer.asi`
  into `bin64` on its own is now enough: the first launch leaves a file to edit, either by hand or
  from Desert Overlay's menu, instead of nothing. The commented template that explains every key
  still ships in the release zip and is still the better starting point; the generated file is
  bare. An existing ini is never read, rewritten or replaced, so this cannot touch your settings.
  Logged as `[ini] DesertGatherer.ini was missing, so it was created with every key at its
  default`, or `[ini] WARN could not create DesertGatherer.ini: ...; the defaults are in effect`
  if the folder is not writable - in which case the plugin runs on its built-in defaults exactly
  as before.
- `DesertGatherer.ini` is now re-read while the game runs, the same mechanism as Desert Looter: the
  plugin thread checks the file's modified time once a second and reloads on change, logging
  `[ini] reloaded: ...`. A changed multiplier applies to records the game loads from then on; the
  game reloads its own gather table a few seconds after use, so the change is seen on the next
  gather.
- `config::schema()` declares every ini key, its default and its widget for Desert Overlay's menu.
  The plugin writes it as `DesertGatherer.overlay.ini` beside `DesertGatherer.ini` at every start,
  logging `[schema] wrote ...` / `[schema] ... is current` / `[schema] WARN could not write ...`;
  editing that file has no effect, and the overlay redraws its section from it within a second of a
  change. This is what lets Desert Overlay draw the Desert Gatherer section without any
  Desert-Gatherer-specific code of its own.

#### Changed

- The release zip now bundles Desert Overlay: `DesertOverlay.asi` and `DesertOverlay.ini` sit at
  the archive root beside the plugin's own four files, so extracting into `bin64` installs the
  in-game settings menu along with the plugin. Press `Insert` to open it. It is optional, changes
  nothing about editing `DesertGatherer.ini` by hand, and greys out the section of any plugin that
  is not loaded. Desert Overlay is versioned and released separately; a mod zip carries whichever
  version was current when the mod was released.
- `Enabled=0` no longer keeps the plugin out entirely. The record-loader hook is always installed at
  load, and `Enabled=0` now makes it a pass-through that reads and writes nothing. Setting
  `Enabled=1` later in the ini turns the plugin on without a restart.

### [0.1.1] - 2026-09-07

Game build 25116796.

#### Changed

- `DryRun` is now shipped as `0`. The dry-run-first install step is gone: the plugin multiplies
  yields on its first launch. `DryRun=1` stays available for troubleshooting and for checking what
  the plugin would do on a new game build. It was never the safety net it looked like: the record
  parser already refuses any output block whose markers do not match or whose vanilla minimum and
  maximum are implausible, so a layout shift after a game update leaves the record vanilla and says
  so in the log rather than writing garbage.
- The never-panic rule is now enforced by the compiler: workspace lints deny `unwrap`, `expect`,
  unchecked indexing and slicing, `panic!` and undocumented `unsafe` blocks in shipped code
  (`desert-core` included, whose byte parsers gained proptest properties). No behaviour change.

### [0.1.0] - 2026-09-07

Game build 25116796. The first tagged release (`desert-gatherer-v0.1.0`), verified in game on that
build. That is the whole of the evidence behind the number: it does what it exists to do, on one
game build, and has not yet seen a game update.

#### Added

- Gathering yield multiplier as a single `.asi`. It hooks the game's `gimmickinfo` record loader and
  multiplies the minimum and maximum quantities in the raw record bytes as each record is loaded, so
  no game file is ever modified.
- Four independent multipliers, `1..100`, all defaulting to `1` (vanilla): `Foraging` (82 records),
  `Logging` (141), `Mining` (36, the `collect_mine` family) and `Ore` (16, the `collect_ore`
  family). Both the minimum and the maximum of every resource-output block are scaled, so the whole
  distribution moves.
- `DryRun`: shipped as `1` in `DesertGatherer.ini` so the first run is provably harmless. The hook
  logs a `[dry]` line per record with each block's old and new min/max and writes nothing. The
  built-in default is `0`.
- `Debug`: also log the records that are not gather nodes, capped at 400 lines.
- `Enabled`: `0` loads the plugin, writes one log line and hooks nothing.
- `[gimmick]`, `[dry]` and `[stat]` log lines: one per record as the game loads it, plus a running
  summary of the counters.
- The loader is found by content, through the accessor that names `gimmickinfo`, and the hook
  refuses to patch unless the twelve prologue bytes are exactly what it expects. A refusal is a
  plugin that does nothing and vanilla yields, never a wrong patch.

#### Changed

- Replaces the DMM module pack "The Desert Gatherer" 1.1 (kept in `desert-gatherer-dmm/` for people
  who use DMM without an ASI loader). The two edit the same scalars and must not be mounted
  together: they multiply on top of each other. The same goes for DMM's built-in gathering
  multiplier preset.

#### Known limitations

- Verified on build 25116796 only. The resolution is content-based by design, but no game update has
  yet tested that claim.

## Desert Overlay, before the merge

The in-game menu, released on its own up to 0.2.0. It is the `[Overlay]` section now, and it
is handed its sections at startup instead of discovering `*.overlay.ini` files - see 0.3.0
above for what that removed.

### [0.2.0] - 2026-09-08

Game build 25116796. **The first published release.** 0.1.0 was prepared and verified but never
tagged, so this is the version that reaches players first. Its entry in
[the changelog](CHANGELOG.md) is where the menu itself, the fonts, the themes, the HDR handling
and the vendored hudhook are described; the notes below cover only what changed after it.

Verified in game on 2026-09-08: the menu drew and took input, the cursor hooks installed
(`[cursor] ClipCursor and SetCursorPos are hooked`), both `DesertGatherer.overlay.ini` and
`DesertLooter.overlay.ini` were discovered and drawn as sections, and the session logged no
warnings.

#### Changed

- The menu no longer hard-codes Desert Looter's and Desert Gatherer's ini keys, defaults, ranges
  and widgets. Each plugin now declares a `desert_core::schema::Section` in its own `config.rs` and
  writes it as `<Name>.overlay.ini` beside its ini at every start; the overlay scans `bin64` for
  `*.overlay.ini` once a second, parses each through the new `desert_core::schema` module, and
  builds one collapsible section per file (`sections.rs` for discovery, `dynmodel.rs` for the
  values, replacing `model.rs` and `presets.rs`). Widgets, labels, ranges, headings, same-line rows,
  tooltips, presets and the notice line all now come from the schema, so a new mod appears in the
  menu by shipping a schema file - this crate needs no change. The header, the logo, the fonts, the
  themes and HDR handling are untouched.
- Desert Looter's section gained the four `Key*` bindings (`KeyToggle`, `KeyScan`, `KeyGather`,
  `KeyRecord`) as key pickers over the same key names the ini accepts; they were not editable from
  the menu before.
- New log lines: `[schema] <file>: <title>, N fields, M presets` when a section loads, `[schema]
  WARN <file>: <why>` when a schema file will not parse (once per modified time), `[schema] <file>
  is gone; <title> left the menu` when one disappears, and `[schema] no *.overlay.ini beside the
  game exe; the menu has nothing to show` when nothing is found. An empty menu now shows one dim
  line saying so instead of an empty window.

#### Fixed

- The mouse pointer could not move while the menu was open: pressing the menu key drew the menu
  but left the pointer pinned in place, and the only way to free it was to press the Windows key
  to leave the game, click, and come back (which worked because a window that has lost and
  regained focus with its input blocked by the overlay does not resume pinning until the menu
  closes). The game claims the hardware cursor every frame for camera control, through user32
  `ClipCursor` (clip to a point or rect) and `SetCursorPos` (re-centre it), and hudhook feeds
  imgui's pointer from both raw-input deltas (`WM_INPUT`) and absolute `WM_MOUSEMOVE`
  coordinates, so every re-pin snapped the imgui pointer straight back to the same spot. The
  overlay already released the clip once when the menu opened, but the game re-applied it on the
  next frame. `crates/desert-overlay/src/cursor.rs` now installs two MinHook inline hooks on user32's
  `ClipCursor` and `SetCursorPos` right after `Hudhook::apply` succeeds (the builder initialises
  MinHook and `apply` enables its hooks, so this is the first moment ours can go in): while the menu is open, `ClipCursor` is forwarded with a null rectangle
  (no clip) and `SetCursorPos` returns success without moving anything; while it is closed, both
  pass straight through. This is the same fix ReShade's own overlay uses (`HookClipCursor` /
  `HookSetCursorPos` in its `input.cpp`), which is why ReShade's menu never had the problem. New
  log lines: `[cursor] ClipCursor and SetCursorPos are hooked; the game cannot pin the pointer
  while the menu is open` on success, and `[cursor] WARN could not hook <what>: <why>; the
  pointer may not move while the menu is open (Win key out and back frees it)` on failure, which
  is not fatal - the menu still works, just with the old symptom.
- `DesertOverlay.ini` was never created for a new install: Looter and Gatherer each seed a
  missing ini from their schema (`schema::create_ini_if_missing`), but the overlay only logged
  `DesertOverlay.ini not found, using defaults` and ran on defaults, so a user had no file to
  edit unless they copied one out of the zip by hand. `main_thread` now writes the shipped, fully
  commented `DesertOverlay.ini` (embedded with `include_str!`) beside the exe if it is absent,
  using an atomic create-only open (`create_new`), so an existing file is never read, rewritten
  or replaced. It can't go through the schema path the other two use: the overlay's own `Font`
  key is free text, which `desert_core::schema::Kind` cannot express, and none of its keys are
  live in the first place. New log line: `[ini] DesertOverlay.ini was missing, so it was created
  with every key at its default`; on failure, `[ini] WARN could not create <path>: <err>; the
  defaults are in effect`. Nothing changes for anyone who already has the file.

### [0.1.0] - 2026-09-08

Game build 25116796. Verified in game on 2026-09-07: the menu draws, moves and resizes, a preset
click reaches `DesertLooter.ini` and Desert Looter reloads it within a second.

#### Added

- The menu window is titled "Desert Tooling" and opens with a header row: the goblin logo beside
  the name in a larger size of the menu font. The picture is embedded in the plugin as raw RGBA
  pixels, generated from `assets/logo.svg` by the retired `logo-to-rgba.py` (`just logo`); it is uploaded
  to the renderer once per graphics pipeline, and a failed upload is a warning in the log and a
  header with only its title.
- The menu is drawn in a real TrueType font instead of Dear ImGui's 13 px bitmap face blown up by
  the scale factor, which is what made it hard to read on a 4K display. Two ini keys steer it:
  `FontSize` (pixels before `Scale`, default `20`, `8` to `72`) and `Font` (default `segoeui.ttf`,
  a bare name looked up in `%WINDIR%\Fonts`, an absolute path taken as it stands, empty for the
  built-in font, and an optional `:N` suffix to pick a face out of a `.ttc` collection).
  `georgia.ttf`, `constan.ttf` and `cambria.ttc:0` are the serif options. The file is read once on
  the plugin's own thread; a missing or unreadable one is a warning in the log and the built-in
  font, never a failure to draw.
- Colour themes. A `Theme` picker at the top of the menu switches the look live and logs the name
  to put in the ini; the `Theme` ini key (default `banner`, gold lettering on the game's black banner; `classic` is the stock Dear ImGui dark look) makes
  it stick. Five themes drawn from the game's key art (off-white poster ground, antique gold
  lettering, the blood-red splash, the black banner, steel armour): `parchment`, `gilded`,
  `splash`, `banner` and `steel`. Themes are plain data, one file each under
  `src/themes/`, checked by unit tests for range and unique names.
- A section whose plugin is not loaded in the game is greyed out and titled "not installed", with
  a note under the header. The check asks the Windows loader for `DesertLooter.asi` and
  `DesertGatherer.asi` once a second, so a file that is present but failed to load counts as
  absent. The presets follow the Desert Looter section.
- `Scale` ini key: menu size, `0` follows the Windows display scaling, otherwise a fixed factor
  from `0.5` to `4`. Fonts, spacing and the window geometry all follow it.
- First version of the plugin: an in-game settings menu for Desert Looter and Desert Gatherer,
  drawn with Dear ImGui inside the game's DirectX 12 frame (hudhook 0.9.2) and toggled with
  `Insert` (`KeyMenu`).
- Desert Looter section: `Enabled`, `AutoGather`, the four gather families, `GatherItems`,
  `GatherGear` and `GatherUnarmed` as checkboxes; `ScanRange` and `GatherRange` as sliders;
  `GatherInterval`, `NodeCooldown` and `StackLimit` as number fields. Every widget's range is the
  range the plugin accepts, so the menu cannot write a value that would be refused.
- Desert Gatherer section: `Enabled` and `DryRun` as checkboxes, and the four yield multipliers as
  1..100 sliders.
- Presets: `Everything`, `Plants only`, `Wood only`, `Rock and ore only`. Each sets the four gather
  families and `GatherItems` and leaves every other setting alone.
- Live in both directions. The ini files are the only channel to the plugins: a change in the menu
  is on disk within 250 ms and the plugins apply it within about a second, and a file edited by hand
  while the game runs shows up in the menu within a second.
- Writes preserve the file. Only the values of the keys the menu owns are replaced; comments, blank
  lines, section headers, key order, key spelling and unknown keys survive. A write is staged in
  `<name>.ini.tmp` and renamed over the original, so a plugin reading the file mid-write cannot see
  a partial one. A missing file is created with a short header rather than failing.
- Failures are visible, not fatal: a read or write that fails puts one red line under its section
  and one line in `DesertOverlay.log`, and nothing retries in a loop.
- hudhook's own `tracing` output is forwarded into `DesertOverlay.log`, so a graphics hook that
  fails to install says why: WARN and ERROR always, and every level including DEBUG and TRACE when
  `Debug=1`, capped at 20000 forwarded lines per session so a long game cannot fill the disk.
- hudhook is built from `vendor/hudhook`, a patched copy of 0.9.2. The released crate holds a
  reference to the game's swapchain across `ResizeBuffers` and across the game creating a
  replacement swapchain, which made Crimson Desert fail to launch: the resize failed with
  E_INVALIDARG and the retried `CreateSwapChainForHwnd` with E_ACCESSDENIED, because DXGI will not
  give a window a second swapchain while one is still alive. The patched copy releases everything
  before those calls and rebuilds on the next frame. See `vendor/hudhook/DESERT-CHANGES.md`.

#### Fixed

- The menu is no longer blown out and oversaturated on an HDR display. The game presents an HDR10
  (PQ) swapchain, and hudhook wrote imgui's sRGB colours into it unconverted; the vendored hudhook
  now tracks the swapchain's colour space (`IDXGISwapChain3::SetColorSpace1`, DXGI's default for
  the back buffer format when the game never calls it) and converts in its pixel shader. Two new
  ini keys steer it: `HdrBrightness` (paper white in nits, default `203`, `80` to `1000`) and
  `ColorSpace` (`auto`, `sdr`, `hdr10`, `scrgb`, default `auto`). SDR is untouched: the shader's
  passthrough mode is byte for byte what it did before.
- The window drew enlarged and clipped to part of itself whenever Windows display scaling was
  not 100%: the vendored hudhook set imgui's framebuffer scale to the DPI factor while its DX12
  renderer only scaled the viewport, not the scissor rectangles. The framebuffer scale is now 1
  and DPI is applied as font and style scaling instead.
- Two mouse cursors while the menu was open in the game's own screens: imgui now draws its own
  cursor only while Windows is not showing a hardware one.
