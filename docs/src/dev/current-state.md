# Current state

Sources: `git tag`, `git ls-remote --tags origin`, `gh release list`, `git log` on `dev` and `main`, `Cargo.toml` files, `desert-gatherer-dmm/dmm_pack.json`, `crates/desert-tooling/CHANGELOG.md`, [Open design questions](open-questions.md), the GitHub branch-protection API. First collected on **2026-11-01**; the game build, branches, versions and tags were re-checked on **2026-11-29**, for the 26949954 re-target and again after its second launch, and on **2026-11-30** for the 27031466 re-target.

## Game build

**Steam build 27311695, tested in a loaded save on 2026-12-13.** The player
confirmed logging, skinning, automatic logging and skinning, mining, ore,
insects, critters, fishing and Dispatch on 0.17.2. Loose dried fish,
carrots, herbs and timber arrived at 1×. On 0.19.0 the player confirmed both new controls.
The log shows 10× carrot and potato grants and a 47% material reduction
applied to 858 missions. The second pass changed none.

**Player confirmation on 2026-12-13.** The player reported that everything
worked in game on build 27311695. The latest local session log identifies
the plugin as 0.19.0. For the later Foraging additions, the local evidence
comes from archive tests and a Windows replay. The separate DMM pack has
its own verification status below.

**Tumbleweed on 0.19.2.** All three variants use Foraging. The archive
provides the item, quantity and stack limit. The replay simulates a
nearby pickup without a prompt.

**Freshwater Clams on 0.19.1.** The earlier survey on 0.19.0 showed record
1006478 as inert at 2.1 m. Manual pickup paid item 1000431 via source
`0x1C` and raised the bag count from one to two. The three world records
1006477, 1006478 and 1006510 now use Foraging. A replay checks automatic
selection and the archive tests check the quantity edits.

**2026-12-12.** The player
confirmed manual foraging, logging, mining, ore, bug and fish yields. The log
shows the live Foraging change to 31× rewrote 97 records, one bug catch at 36×
and three fish catches at 10×.

The player also confirmed Dispatch. Changing Speed rewrote 939 mission durations
and changing Rewards rewrote 693 reward entries. Returning both to 1× restored
those values, with zero further changes on the second pass. The worker count
and skill switches stayed off in this session.

**Automatic catches and flower pickups worked on the updated ASI.** The log
showed the client actor manager after loading the save. With Auto gather and
Foraging enabled, the old `GatherUnarmed=0` filter skipped four nearby nodes
during the Marigold test. After the player switched it on, requests 4–12
collected Marigold (item 757002) and 13–16 collected False Hellebore (756901).
All thirteen nodes lacked an interaction object. Each request had a matching
item log entry and the node disappeared.

The next session, with the extra filter removed, confirmed ten Marigold
and six False Hellebore pickups. Two loose Pink Rosemary drops also worked.
One other ground item (`B010040D`) stayed in place for three attempts and
triggered the old global shutoff at 253.144 s. The revised build pauses only
that target for 30 seconds. The replay checks that it becomes eligible again.

**Inventory and catch checks on 2026-12-12.** The bag already read 146/145 at
two earlier Marigold sends. The log does not establish what caused the extra
slot. With the inventory checks installed, automatic catches stopped at
145/145 and resumed at 144/145. All 294 gather records were patched at boot.

Two Baby Hedgehog catches (`B0100126`, `B0100127`) each showed a 26× grant
and an item log entry for 1001784. The player had dropped a hedgehog from
inventory. After eight seconds the first ID became eligible again. The log
shows no second send to that ID.

**Follow-up with revised catch matching.** All 23 automatic sends had a
nearby item log entry. Both bugs and the fish matched their grants by entity
ID and character row despite different client and grant addresses. No target
was sent twice. The [offline replay](build-and-test.md#test-without-launching-crimson-desert)
uses those 23 payloads as expected results. It also simulates the lingering
hedgehog and the 30-second retry pause. Paired write failure recovery has
offline coverage.

**Offline follow-up.** The new item notification reader passed the layout
check against the installed executable and the Marigold replay with synthetic
counts. On December 13 a False Hellebore receipt of 86 matched the bag change from zero to 86. A fresh extraction
of all 272 static-info files matched the local fixtures byte for byte.

Desert Tooling 0.17.1 targeted Steam build **27031466** (exe dated 2026-11-30). **Launched once, 2026-11-30, to the main menu only** (findings note §8.1): every hook, signature and slot resolved, the boot pass patched 197 gather records (`Foraging=1`) with `stream unread 0`, and dispatch walked 1120/1120 and 324/324 with both verdicts `LOOKS RIGHT`; nothing that needs the world (looting, gathering, catches, `Hunting`, the item-log filter) has run, so `baise.toml` stays `wip`. It is a re-pin of 26949954, recorded in `docs/findings/2026-11-30-build-27031466-retarget.md`: every signature pattern still hits once (twelve of the thirteen 0xF0 to 0x110 lower, `item_log` unmoved), the accessor census is identical in every count, every manager slot is 0x80 lower with every loader unmoved (the gimmickinfo loader still `+0x3E7730`), the `[banking]` gates are `0x738A208` / `0x7361548`, and the exception directory is all of `.data`. Only `characterinfo`, `gimmickgroupinfo`, `iteminfo` and `stringinfo` changed in the archive; `gimmickinfo`, `factionnode` and `dropsetinfo` are byte-identical, no generated table moved a row, and pack 1.9 patches 1.8's offsets. `just retarget report` `Verdict: clean`, `just test-game` green (2/2, 11/11, 4/4, 2/2, 2/2), `just ci` green. Nothing in shipped code changed; 0.17.0 would run on it as it is.

Before it, Steam build **26949954** (exe dated 2026-11-28, a 2.27 GB update), the build desert-tooling 0.17.0 was re-targeted to. **It was seen in game 2026-11-29, on its second launch** (below). **The first launch that day patched nothing**: every hook installed (gimmick loader 12 bytes, `FactionNode` and `dropsetinfo` loaders 16, catch `actor in rsi`, `area_sweep`, `enqueue`, `loot_grant`, `item_log`), `[sig] 10 found, 0 missing`, the five dispatch slots and both `[banking]` gates (`0`) resolved, and nothing crashed, but at boot the game parses `gimmickinfo` (14218 loader calls), `FactionNode` (1120) and `dropsetinfo` (15420) whole through the hooked loaders, one stream over the table body with the cursor at the record's file offset, and both hooks, written for one-record streams, refused every one (`stream unread 14218 ... patched 0`). The guards were fixed the same day to read either shape, inside 0.17.0, and **the second launch showed the fix working** (findings note §15; `Debug=1`, the gathering multipliers at 10, every dispatch lever at 1): `[stat] records seen 14218, stream unread 0, headers unparsed 0, key mismatches 0, gather records recognised 294, patched 294, scalars written 1212`; a slider move logged `ParsedLayout::LAZY`'s offsets against 294 records and `97 records rewritten, 197 unchanged, 0 not loaded, 0 skipped; 674 scalars written`; the dispatch hooks walked 1120 of 1120 `FactionNode` records and all 324 owned `dropsetinfo` rows (`walk failed 0`, `remembered 939 missions (0 refused), 324 rows (0 refused)`), and the census and rewards verdicts both read `LOOKS RIGHT`; auto-gather caught ten critters and three fish and the catch hook multiplied 14 of 16 grants. `baise.toml` says `working`. **Not seen in game on this build**: any dispatch edit (load-time or live; `Pouches` and `Breakables` included), the dispatch parsed offsets, a record evicted or reloaded (`records seen` never moved after boot on either launch), `manager::pin` against a real eviction, a gather node auto-gathered or a yield counted (the player reported a hand-picked plant "working", no number), `Hunting`, `LootLogQuest`, `DumpTable`; `[recv]` still parses nothing. Everything else about the build below is CONFIRMED-STATIC unless §14 or §15 of the findings note says otherwise. 0.16.2 does nothing useful on it. The game rewrote its static-info system: by its code a record can be loaded lazily, one per load, with its parsed object freed 30 s after its last access and re-parsed from disk on the next one (not observed in either launch's ~6 minutes after the boot pass); the manager's entries moved to `+0x18` (48 bytes each: key `+0`, name `+8`, file offset `+0x10`, size `+0x14`, object `+0x20`, expiry `+0x28`), count `+0x20`; the manager slot left the getter, so the accessor scan finds getters by their prologue (139) and settles each one's slot by the unanimous vote of the `mov rcx,[rip+slot]; call getter` pairs that reach it (25,489 such pairs exe-wide; 122 `lea` + 17 `mov` accessors, five with no settled slot); the table header files carry each record's name and size, and a record opens `u32 key, u32 index, 0x00` (`gimmick::HeaderShape::KeyOnly`); every on-disk drop entry is a 59-byte frame plus inline condition trees, so an output block is found by its fixed tail; and 199 parsed record classes moved (`gimmick::ParsedLayout::LAZY`; `ItemInfo` type/tier `+0x38`/`+0x3A`). Because a parsed dispatch record no longer lives for the session, `desert-dispatch` now installs two record-loader hooks (`FactionNode` `+0x530050`, `dropsetinfo` `+0x5ADDC0`, 16 stolen bytes each) and patches raw bytes at load, gated by a walk that must end exactly on the record's last byte; `node::WriteGate` and `gate.rs` are gone. `DumpTable` is untried on this build (it refuses a one-record stream; the boot whole-table stream is what it copies, so it should work as before) and `[Dispatch] DumpRaw` does nothing. Three looter signatures were re-derived (`own_check_site`, `loot_grant` with `GRANT_STOLEN` 15, `item_log`); all 13 hit once. The gimmick record loader is `+0x3E7730` (12 stolen bytes), the `[banking]` gates `0x738A288` / `0x73615C8`, and the exception directory is all of `.data2`. No generated table changed a row (the raw-record diff found 581 records / 904 blocks, every item, min and max the same, and 939 missions unchanged). `just retarget report` `Verdict: clean`; `just test-game` green (game_exe 2/2, gimmick_real 11/11, dispatch_walk_real 4/4, banking_real 2/2, patch_real 2/2). The Python catalogue database was not built for this build: 13 of the 14 catalogue scripts fail on the new layouts, and a raw-record diff (`docs/findings/2026-11-29-catalog-diff.md`) stands in for `catalog_db.py diff`. It is recorded in `docs/findings/2026-11-29-build-26949954-retarget.md`. No REA and no Ghidra were used.

Before it, Steam build **26636972** (the supported build of desert-tooling 0.16.2), installed 2026-11-13 (the exe was replaced at 17:01 UTC; a 3.3 GB update) and launched twice on 2026-11-16: every hook installed, the yields were patched at load and re-applied live (`ParsedLayout::NEW` held), and both dispatch verdicts read `LOOKS RIGHT`. On the first launch the catch multipliers stayed at 1x because the creature actor had moved from `r15` to `rsi` at the catch site; the hook now reads that register off the game's code, and on the second launch 40 of 40 bug and fish catches at x10 paid x10 (findings note §9). Unlike the last three updates it was not a pure shift. Players reported 0.16.1 broken on it: `just retarget report` counted 0 accessor sites where 154 had been, because the static-info accessor template split into a getter (159 copies) and an accessor function (151: 131 `lea` heads, 20 `mov`), the record manager's layout moved (count `+0x08` -> `+0x28`; the offsets table and the object array merged into one array of 24-byte entries at `+0x20`, file offset at entry+4, object at entry+8; four getters on three tables the plugin never uses use 32-byte entries and are refused), the record loader's prologue grew to 15 stolen bytes, and every drop entry gained a byte so the gathering table's output block went from 68 to 69 bytes (the same 581 lists / 904 blocks / 294 gather records walk again). Five signatures were re-derived (`own_check_site`, `loot_grant`, `item_log` and both `[banking]` gate reads; the Hunting hook steals 13 bytes again), and all 13 hit once. The `[banking]` gates are `0x71DED98` / `0x71B6768`, the loader is `+0x3DC7F0`, and the exception directory is all of `.rodata`. `gimmickinfo` has 14,218 records (9 added, 1 removed, none a gather node); no generated table changed a row. `just retarget report` `Verdict: clean`, `just sigscan` 13 signatures once, `just test-game` green (game_exe 2/2, gimmick_real 11/11, banking_real 1/1) and `just ci` green. It is recorded in `docs/findings/2026-11-13-build-26636972-retarget.md` (the in-game checklist is its §8), with the catalogue diff in `docs/findings/2026-11-13-catalog-diff.md`. No REA and no Ghidra were used.

Before it, Steam build **26480954**, installed 2026-11-06 and launched the same day with the 26423880 build of the plugin: every hook installed (record loader `+0x3D9280`, stream layout parsed, catch hook `+0x2DDCBD8`), the `[banking]` gates resolved (`0x715A1D8` / `0x7131ED8`), the steal check `+0x28061C0` and its context `+0x58F4960` resolved, the live parsed layout was the 26361232 one, and both dispatch verdicts read `LOOKS RIGHT`. Offline, `just retarget report` found all 13 signatures once again (each moved up by between 0x7B0 and 0xDB0 from 26423880) and the census unchanged; the re-pin is again pure, and none of the generated tables changed a row. 32 `gimmickinfo` records changed (none with an output list) and the five Goblin Merchant item keys 26423880 retired came back beside their replacements. It is recorded in `docs/findings/2026-11-06-build-26480954-retarget.md`; `just test-game` green (game_exe 2/2, gimmick_real 11/11, banking_real 1/1).

Before it, Steam build **26423880**, installed 2026-11-04 and never launched. `just retarget report` found all 13 signatures once (each moved up by between 0x600 and 0x5A60) and the accessor census unchanged at 154 = 132 + 20 + 2 + 0 with the stream fill at `+0x20`/`+0x28`/`+0x2C` on all 154 sites, so the plugin side is a pure re-pin of the build pins, the walk calibrations and the generated files; no constant in shipped code was re-derived. On the table side two record layouts grew (`ItemInfo` gained two strings after `filterType`, `SpawningPoolAutoSpawnInfo` a `u8`), 17 `House_Construction_*` conditions name a game variable no table defines, and five Goblin Merchant items were re-keyed; the event ids did not change. It is recorded in `docs/findings/2026-11-04-build-26423880-retarget.md`, with the catalogue diff in `docs/findings/2026-11-04-catalog-diff.md`. **26423880 has not been launched yet**: everything verified in game below was verified on 26361232. `just test-game` green (game_exe 2/2, gimmick_real 11/11, banking_real 1/1)

Before that, Steam build **26361232**, installed 2026-11-01 about 16:55 UTC, the second hotfix of the day: **26345091** (2026-10-31) was followed by **26356046** (2026-11-01 05:07 UTC) and then by 26361232. 26345091 changed the compiler's codegen under the accessor template and five looter signatures, so 0.10.0 carries a re-target: derived on 26345091 with the new `retarget` tool and re-pinned to 26356046 and then to 26361232 the same day, each time when `just retarget report` came back clean on the hotfix (on 26361232 every signature sits 0x50 lower and the only verdict item was the build pin). It is recorded in `docs/findings/2026-11-01-build-26345091-retarget.md`; the one before it, 25477059, in `docs/findings/2026-09-24-build-25477059-retarget.md`. 26361232 has been launched in game, in dry runs only (`DryRun=1` in both sections). The first resolved and hooked everything and both dispatch verdicts passed, but the record loader's stream layout had moved, so the table dump was refused and no gather record was patched; 0.10.0 now reads that layout off the game's code (findings note §7.7). The dump then landed (2026-11-01 18:46 UTC: 17,621,227 bytes, 14,210 records, both `[banking]` gates `0`, dispatch back to vanilla with 0 changes) and exposed a second break: the gimmickinfo record header changed shape and every output list moved inside its record. 0.10.0 reads both header shapes (findings note §7.8). From that dump the walk calibrations are re-pinned (`paths::CALIBRATED_BUILD` is 26361232), `collect.rs` regenerates byte-identical. DMM pack 1.3 was rebased onto 26361232 the same day; since 2026-11-02 the pack is generated from the archive table and `collect.rs` by `dmm-pack` (1.4), see below. `just test-game` passes on 26361232: `game_exe` 2/2, `gimmick_real` 10/10, `banking_real` 1/1. Live launches followed (19:28 to about 21:15 UTC, findings note §7.9 and §7.10). **Verified in game on 26361232:** the load-time patch (`[stat] ... recognised 279, patched 224, scalars written 928` with `Foraging` and `Logging` at 2x), the live re-apply (the parsed record layout moved and is now probed: `[live] parsed layout: key +0x10, list +0x128 -> +0x0, ...`, then `0 skipped` on every slider move, and the user saw yields change on the next pick), the catch hook (a bug, class `0x80`, and a fish, `0x23`, both multiplied; `0x44` is now a fish class), `Hunting` (one carcass, 4 drop-set rows multiplied) the dispatch read side (both verdicts `LOOKS RIGHT`, `[banking]` 0 / 0) and, on a ninth launch, the dispatch write path: 32 lever changes through the in-game menu, every mission pass `939 entries visited, 0 skipped`, the reward pass at `Rewards=36` writing `693 changed, 0 skipped; 1386 amounts written`, `NoSkillRequirement` and `AnyOperatorCount` writing their fields, the revert rewriting all 939 missions, no `[apply] WARN`, and the user confirmed durations and payouts in game. Remaining notes: F9's manual gather was not exercised, and one launch-4 bug grant (`cat=2E type=03`) that logged nothing is unexplained and not reproduced.

## Branches

| Branch | Head | What it holds |
| --- | --- | --- |
| `main` | `a166149`, 2026-11-16 | PR #15 (the DMM pack's v3 schema, pack 1.7). Same as `origin/main`. The re-target branches since 26423880 (PRs #13, #14, #15) were cut from and merged into `main`. |
| `dev` | `baef642`, 2026-11-02 | Same as `origin/dev`; an ancestor of `main`, 38 commits behind it. |
| `chore/retarget-27311695` | Based on `16d3818` | Retarget through 27311695 (0.19.2, pack 1.12). |

`main` is the release branch: `release.yml` refuses a tag whose commit is not on `main`. `ci.yml` runs on pull requests, on pushes to `main` and weekly; not on pushes to `dev`. As of 2026-11-01 `main` had **no branch protection** (the API answered "Branch not protected"), so the `ci` check reports but does not block a merge; not re-checked since.

## Versions in source

| Package | Version | Source |
| --- | --- | --- |
| `desert-tooling` (the plugin) | 0.19.2 | `crates/desert-tooling/Cargo.toml` |
| `desert-core` | 0.16.2 | `crates/desert-core/Cargo.toml` |
| `desert-harvest` | 0.12.2 | `crates/desert-harvest/Cargo.toml` (the merge of `desert-looter` 0.5.0 and `desert-gatherer` 0.4.0) |
| `desert-overlay` | 0.3.0 | `crates/desert-overlay/Cargo.toml` |
| `desert-dispatch` | 0.7.0 | `crates/desert-dispatch/Cargo.toml` |
| DMM pack | 1.12 (27311695, untagged, Tumbleweed, mount pending) | `desert-gatherer-dmm/dmm_pack.json` |

`just check-versions` prints the same list from the sources and is the answer to trust over this table.

## Tags and releases

On `origin` as of 2026-11-30: plugin `desert-tooling-v0.6.0`, `v0.10.0`, `v0.10.1`, `v0.11.0`, `v0.16.0`, `v0.16.1`, `v0.16.2`, `v0.17.0`; pack `desert-gatherer-dmm-v1.1`, `v1.3`, `v1.4`, `v1.5`, `v1.6`, `v1.7`, `v1.8`; and the four pre-merge tags `desert-looter-v0.1.0`, `v0.1.1`, `desert-gatherer-v0.1.0`, `v0.1.1`, which name crates that no longer exist and stay as history. GitHub's Latest release is DMM pack 1.7 (2026-11-17); the newest plugin release is 0.16.2 (2026-11-16). Versions between the tags have CHANGELOG entries and were never tagged; 0.17.0 and pack 1.8 are in source, untagged. Since 2026-11-02 no tool reads anything from the DMM tool: every offline tool reads the game's own archives, and `dmm-pack` generates the pack from them. The `Tagged` column in `VERSIONING.md` and the release links in the root `README.md` name `desert-tooling-v0.17.0` and `desert-gatherer-dmm-v1.8`: `just sync-versions` writes them from the sources, so they name the next release by design (see [Known drift](known-drift.md)). Re-read the remote (`git ls-remote --tags origin`) rather than this paragraph.

## Open design questions

[Open design questions](open-questions.md) lists what is still open or decided and not yet built, each with its status and the one check that would settle it: first the 26949954 items (the in-game confirmation, the unconfirmed parsed layouts, `manager::pin`, the dropset hook's per-load cost, records loaded before the hooks, the catalogue scripts), then the design questions from the item-instance lever to the item display-name table.
