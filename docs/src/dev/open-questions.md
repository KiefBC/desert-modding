# Open design questions

This page replaces the root TODO file the repo carried until 2026-11-01, kept to what is still open or decided and not yet built. The full history, with every argument, refutation and confidence label, is archived locally in `docs/archive/` under that date (gitignored).

The findings notes cited below live in `docs/findings/`, which is gitignored and local-only, so they are named as paths rather than linked. Offsets quoted from before build 26361232 use that era's record layout (see [Known drift](known-drift.md)).

## Build 27311695

In a loaded save, verify that coordinates follow movement and clear across a
reload. Verify that three timeouts on one item let other items through
during its 30-second pause. Check a carcass against
the inventory and the event log. Verify that owned goods stay put. The item notification reader passes the executable check and replay. During
the next release session, compare one `[recv]` quantity and learned yield with
the change in the bag. The older named descriptor remains unavailable.

## Build 26949954 in game

**Build 27031466 (2026-11-30) is a re-pin of 26949954, launched to the menu** (`docs/findings/2026-11-30-build-27031466-retarget.md` §8 is its checklist). Everything below is about 26949954 and carries over unchanged.

**Seen in game 2026-11-29, in part; what is left is listed here.** 0.17.0 was re-targeted to 26949954 offline (`docs/findings/2026-11-29-build-26949954-retarget.md`) and launched twice that day (that note's §14 and §15). The first launch installed every hook and patched nothing: at boot the game parses `gimmickinfo`, `FactionNode` and `dropsetinfo` whole through the hooked loaders (one stream over the table body, cursor at the record's file offset), and both hooks, written for one-record streams, refused every one. Both guards were made to read either shape the same day, inside 0.17.0, and the second launch (`Debug=1`, the gathering multipliers at 10, `Critters=26`, every dispatch lever at 1) showed:

- yields patched at load: `[gimmick] first record stream read: whole table, cursor at the record's offset (idx 0, cursor 0x0, stream size 0x103AE31, record size 0x21B)`, `[gimmick] record header: key and index first, no name (26949954 shape)`, `[stat] records seen 14218, stream unread 0, headers unparsed 0, key mismatches 0, gather records recognised 294, patched 294, scalars written 1212`, and `applied` lines such as `begonia_01 key=17020001 Foraging x10 blocks=4 applied 8/8: 4->40/7->70, 2->20/3->30, 1->10/1->10, 1->10/1->10`;
- the live re-apply and `ParsedLayout::LAZY` (next section);
- the dispatch hooks reading and walking everything they own: `FactionNode` `records seen 1120, stream unread 0, key mismatch 0, walked ok 1120, walk failed 0`, `dropsetinfo` `records seen 15420, ... walked ok 324, walk failed 0, ... not a lever row 15096, refused 0`, `remembered 939 missions (0 refused), 324 rows (0 refused)`, `dropset levers: pouches 88 rows, breakables 15 rows loaded so far (of 88 and 15)`, `[census] verdict: the layout LOOKS RIGHT - 939/939 ...` and `[rewards] verdict: the dropset layout LOOKS RIGHT ... weight totals: 221/221 fully read rows match record+0x30`;
- auto-gather on creatures (ten critters and three fish through forged `PushCharacterToInventory (Catch)` events, until `bag full (145/145 in tab 1)`) and the catch hook (`grants seen 16, ... multiplied 14, left at 1x 2`);
- `[species] ... 7315 of 7315 characterinfo names read off the manager entries` and `[itemlog] quest items: 1194 of 7068 records marked`.

`baise.toml` says `working`. **Still open on this build:**

- **Any dispatch edit.** Every `[Dispatch]` lever, `Pouches` and `Breakables` were at 1, so `records edited 0` and `rows edited 0`: the load-time write into the stream buffer, the live path, `node::parsed` and the dispatch pin have not run in game.
- **A counted yield.** No `[recv]` line prints (below), no gather node was auto-gathered, and the one hand-picked plant at a multiplier above 1 was reported as "working" with no number. What the log proves is what was written, not what the bag received.
- **The lazy path.** `records seen` stayed at 14218 / 1120 / 15420 for the whole ~6 minute session and every live pass read `0 not loaded`: no record was seen evicted or reloaded, so the one-record stream shape has never been read in game.
- `Hunting`, `LootLogQuest`, a tier actually hidden by `LootLogMinTier`, `DumpTable`, and auto-gather or F9 on a gather node (with its steal check).

**Settles it:** one session that moves a dispatch lever (`Speed=2`: `[hook] stat FactionNode: ... records edited N` at the next load or `[live] missions (...)` at once, and a mission screen showing half the vanilla duration), opens a pouch at `Pouches=2`, and counts one single-block gather (firewood or ore) at x2 by the bag, before and after.

## `[recv]` parses nothing

**OPEN since 26361232, unchanged on 26949954.** The looter's receive decoder rejects every `HandleGameEvent` by tag: on 2026-11-29, `[recv] stat: enqueue calls 2315, handle events seen 2224 (descriptor resolved), parsed 0, rejected size 0 / unreadable 0 / tag 2202 / kind 22 / range 0`. So `LogReceived=1` prints no `[recv] item <key> x<count>` line and yield learning adds nothing (`[yield] 24 learned record->item pairs loaded` is the cache from older builds). Every "measure it with `LogReceived`" check on this page is therefore blocked on this build; count the bag by hand instead.

**Settles it:** the `Debug=1` `[recv] debug: after send, size=115 bytes: ...` dumps from one pickup of a known item and count, read against the old payload layout (`payload.rs` `decode_received`) to find where the tag and the item/count pair moved.

## The parsed layouts on 26949954

**`ParsedLayout::LAZY` CONFIRMED in game 2026-11-29; dispatch's `node::parsed` OPEN.** The load-time patches (gatherer and dispatch) write raw bytes and need no parsed layout. Only the live re-apply writes into parsed objects, and every offset it uses on 26949954 was derived offline from the deserializers and `analysis/field-offsets-26949954`:

- `gimmick::ParsedLayout::LAZY` (key `+0x08`, the `+0x128` list header, block item `+0x80`, min `+0x38`, max `+0x40`): **confirmed.** A Foraging slider move logged `[live] parsed layout: key +0x8, list +0x128 -> +0x0, count +0x128 -> +0x8, entry 16, block item +0x80, min +0x38, max +0x40 (probed against 294 remembered records)`, then `[live] re-applied Foraging=9 Logging=10 Mining=10 Ore=10 Money=10: 97 records rewritten, 197 unchanged, 0 not loaded, 0 skipped; 674 scalars written`, the same counts for `Foraging=1`, then `0 records rewritten, 294 unchanged`. The line says `probed` whichever way the layout was found (`probe_parsed_layout` tries the known layouts first, then searches; one log format for both); the offsets printed are `LAZY`'s, validated against all 294 records while they held 10x vanilla.
- the item-log filter's `itemType`/`itemTier` `+0x38`/`+0x3A`: plausible reads on both launches (`type=52 tier=2`, `type=32 tier=0`, `type=19 tier=0`), with `key=?` (fixed since: the key now comes off the manager entry, not yet seen); no tier was being filtered, so no hidden line has been seen.
- dispatch's `node::parsed` (`REC_OPS` `+0xC8`, `OP_STRIDE` `0x128`, `OP_MIN_OPERATORS` `+0xB8`, `OP_SKILL_REQ` `+0xCA`, the dropset row's list `+0x18` and weight sum `+0x30`, the entry's min/max `+0x38`/`+0x40`): **not read in game.** The census verdicts come from the hooks' walk of the raw bytes, not from these. Each live write is validated against the remembered vanilla before it happens, so a wrong offset is a counted skip, not a stray write.

**Settles it:** a dispatch lever move logging `[live] missions (...)` and `[live] dropset rows (...)` with no `[live] WARN` line; `LootLogMinTier` above 0 hiding a low-tier line and keeping a high-tier one.

## `manager::pin`

**OPEN: it has run, never against an eviction.** Since 26949954 the game's sweep frees a parsed record whose expiry (`entry+0x28`) has passed, so both live passes stamp each candidate's expiry to `PINNED`, wait `PIN_SETTLE_MS` (50 ms) and write only into objects whose entry still holds the same pointer (`desert_core::manager::pin`). The stamp is a write into the manager's permanent entry array; the game re-stamps `now + 30 s` on the next access. On 2026-11-29 the gatherer's passes pinned all 294 remembered `gimmickinfo` records and found all 294 still in place (`0 skipped`, no `evicted or reloaded mid-pass`), and the game ran on for four more minutes without trouble. That shows the stamp does no harm. It does not show the pin holding against the sweep, because nothing was seen evicted at all: the first pass, 94 s after the boot pass and before any pin, already read `0 not loaded`, and the loader was never called again. Whether the sweep frees anything of these tables in practice is itself unobserved (it is what one would see if nothing was evicted, or if nothing evicted was asked for again), and after a pass the pinned records cannot be evicted until the game touches them again, so later passes in the same session say nothing either way. The dispatch pass's pin has not run in game.

**Settles it:** a session where `[stat] records seen` moves after boot (a reload exists), then slider moves: the `[live]` summaries' `not loaded` and `evicted` counts, and no `[live] WARN` naming either.

## The per-load cost of the dropset hook

**OPEN, untimed.** Every `dropsetinfo` record the game loads, about 15,000 rows of which no lever owns, enters `desert_dispatch::hook::on_dropset_load` on the game thread that loads it. The offline reading was that a row is loaded at the moment the game rolls it; on both launches of 2026-11-29 all 15420 rows came through in one boot pass (at about 15 s on the first, within the 1.8 s between the first call and the first `[hook] stat` line; at 9.8 s on the second, inside 0.6 s), and `records seen` never moved again, so no row was seen loaded at roll time. Nothing hitched at boot that anyone noticed. The callback reads one atomic, the manager entry, and does a binary-search key lookup in `dropset_table` before it copies anything, and returns there for a row no lever owns (counted as `not a lever row`). Nobody has timed that in game, and a hitch at a roll would be its symptom.

**Settles it:** one session with `[Dispatch] Debug=1` (so `[hook] stat` prints whenever its counters move), noting how fast `dropsetinfo: records seen` grows; if a measurement is wanted, time the callback around a burst of loot rolls.

## Records loaded before the hooks go in

**Measured twice, 2026-11-29: the hooks were first.** On the first launch all three `-> stub` lines printed at 0.66 s and the first calls came at 14.97 s (`dropsetinfo`), 15.64 s (`gimmickinfo`) and 15.78 s (`FactionNode`); on the second, 0.16 s against 9.77 s, 10.51 s and 11.13 s. Each first call was idx 0 of a boot pass over the whole table, and `records seen` equalled the table's record count (15420, 14218, 1120). So on those launches nothing was parsed ahead of a hook. Two launches are not a guarantee of the order. The gatherer installs its loader hook first on the harvest thread, with nothing but the ini read before it. Dispatch installs its two hooks on its own thread right after its accessor scan, which walks the whole image first. A record the game loads before its hook is in place is parsed vanilla and stays so until it is evicted and reloaded through the hook (30 s after its last access) or until a live pass rewrites it; the live passes run only when a lever moves (twice, one watch interval apart), not at startup, so a record loaded early and kept in use could stay vanilla. Whether the game loads any `FactionNode`, `dropsetinfo` or `gimmickinfo` record that early, and whether those records are then kept in use, is not known.

**Settles it:** in the first launch's log, the time of each `[hook] ... record loader ... -> stub` line against the first `[hook] <table> first call:` line (gatherer: `[gimmick] first call:`). A first call that comes after the hook is the expected order; if the game had loaded records earlier, the `[hook] stat` / `[stat]` counts will be below what the table's records-in-use imply. A cheap remedy, if needed, is one live pass at startup once the hooks are in.

## The Python catalogue on 26949954

**OPEN.** `analysis/catalog_db.py build --build 26949954` was not run: 13 of the 14 catalogue scripts fail on the 26949954 record layouts (the moved record prefix, the inline condition trees and the moved parsed offsets). The re-target used a raw-record diff instead (`docs/findings/2026-11-29-catalog-diff.md`: the old records re-assembled into the new shape and compared byte for byte, plus the gather blocks, dropsets and dispatch missions compared field by field). The generators (`gen-collect-names`, `gen-species`, `gen-containers`, `gen-dropsets`, `gen-quest-items`, `dmm-pack`) are Rust and were all re-run; the dropset generator's note on the unwalked sources ("checked against the catalogue database ... repeat that query after an update") has not been repeated for this build.

**Settles it:** port each failing script to the 26949954 layouts (`analysis/gimmick_tail.py` `layout()` detects the layout per record and is the pattern), build the database, run `catalog_db.py diff` against `catalog-26636972.db`, and re-run the `item_source` query for the 103 `dropset_table` rows.

## The item-instance lever

**OPEN, untested.** Objects that hand the player a pre-built item instance never read their gimmickinfo `DropInfoData` block, so a table edit multiplies nothing in them. The proof is from the 2026-09-12 session: `gimmick_item_trade_pepper_01`/`_03` patched `1->3` still granted `[recv] item 1000608 x1`, and the water pot paid a flat 4 to 6 across a 100x range. `FUN_1429db730` calls the yield producer only when the actor's `comp+0xC0` instance pointer is null. The granted count sits at `instance+0x10`, a heap field that lives only while the prop does, and the looter's `actors::classify` already finds those actors (`Kind::Item`) and their record (`comp+0x48`).

The lever would be a plugin-thread `safe::write`: no hook, no patch (the shape dispatch had through 26636972; since 26949954 dispatch patches at load through two loader hooks, because static-info records are evicted and re-parsed, but an item instance is a heap object, not a static-info record, so that change does not reach this lever). It is deferred on two blockers in the design note: the live read of `instance+0x08` (`1 @8`) does not reconcile with it being an `iteminfo` row index, so the link from `comp+0xC0` to the built object is PLAUSIBLE only; and nothing yet tells a game-spawned drop from a stack the player dropped. The write must also be idempotent per instance, skip the player's own equipment (`actors::refers_to_player`), and may be clamped by `ItemInfo._maxStackCount`.

**Settles it:** read a dropped prop's `instance+0x10`, write `vanilla * n`, pick it up with `[Harvest] LogReceived=1` and read `[recv] item <key> x<count>`. That one result decides trade goods and most of the unclassified records below. Design: `docs/findings/2026-09-12-design-instance-lever.md` (local).

## Survey truncation at 64 lines

**Closed 2026-09-13, in 0.4.1.** The looter's survey printed the 64 nearest actors and cut the rest silently, which made the 2026-09-12 pot session unreadable (the third pass printed 5 of 50 `Item` actors). It is now `[Looter] SurveyLines` (default 200, range 16 to 2000) with kind-first ordering and a `listing capped at N lines ...` line when anything is cut; `ScanRange` and `SurveyLines` descend from it. Kept here because code comments in `crates/desert-harvest/src/looter/` cite it.

## Trade goods

**OPEN.** Two groups the mod cannot reach. The 29 block-carrying `gimmick_item_trade_*` records (one `1..1` block each) have the same shape as the 15 edibles proven inert in game, so they need the instance lever, not table rows; if they enter `crates/tools/extra-families.json` before it exists, they go in as `records_not_enabled`. The 397 `gimmick_collection_prop_*` / `Collection_Prop_*` records (the Ceramic the player picked up) carry no output block of any shape, and how they grant an item is UNCONFIRMED.

When built, it is its own key (`TradeGoods`, record-keyed, default `1`, ini text saying these are stall goods under the steal check and an economy lever), not a gathering family and not folded into `Money`.

**Settles it:** one launch, no code change. Pick up a Ceramic prop with `LogReceived=1`, watch for a `[catch] class=XX not a known bug/fish class` line at the same moment, and note the survey's `Kind` for it. `Kind::Item` folds the group into the instance lever; a catch line means a class byte in `crates/desert-core/src/creature.rs` covers it. Also check whether it yields `1000619`, the stall pot's item.

## Hunting scales the copper from cleaning fish

**OPEN, unmeasured.** The fish carcass dropsets (`DropSet_*_Animal_Fish_*`) carry Copper x20..150, so `Hunting` (which scales whatever the game rolled for a corpse, and for a body searched since 0.13.0) multiplies that copper too, on top of whatever `Money` does to coins. Whether the two stack (a fish cleaned at `Hunting=10` paying the money lever's rate again), or the grant is a different path from the placed coin props `Money` edits, has not been checked. Found in the item catalogue (`analysis/ITEMS.md`).

**Settles it:** clean a fish with `LogReceived=1` at `Hunting=1`, then at `Hunting=10`, and compare the bag's copper; repeat with `Money` raised to see whether it moves.

## The 297 unclassified records

**OPEN.** The table holds 573 output lists and 896 blocks on 25477059; the gather families cover 276 records and 588 of those blocks, leaving 297 records carrying 308 blocks classified by nothing: containers, breakables, market props, dried food, donation boxes. The money records are the proof that a residual bucket is wrong, since a blanket `gimmick_item_*` family would have multiplied income. Each candidate group needs a record-keyed list in `crates/tools/extra-families.json` with evidence and a generator check, and first an answer to whether a table edit reaches the record at all (16 of the withdrawn `Ingredients` family's 17 rows were inert).

Before anything large lands, raise `MAX_RECORDS` (512, `crates/desert-harvest/src/gatherer/remember.rs`; 294 used today): overrunning it leaves the excess vanilla with no log line.

**Settles it:** per group, one logged pickup at a multiplier. Census: `docs/findings/2026-09-12-water-wells.md` §7 (local).

## Chests

**OPEN, parked.** The 52 `Chest_Open*` records (`analysis/CONTAINERS.md` §6) have no event the looter can forge. An F7 recording on 26361232 (2026-11-03) of a chest opened by hand queued only `TrocTrHandleGameEventOnceTimer` (the receipt and notification stream, whose 112-byte body carries live heap pointers) and `TrocTrSaveGameDataAutoTimer`. The chest's loot (`Faded_Necklace`, `Small_Silver_Pack`) arrived as receipts right after. No `PickUpItem`, `InteractionReward`, `InteractionDoStep*` or other descriptor appeared, so the open runs inside the interaction step machine without passing `enqueue`. `LootChests` would need that path reverse-engineered: `TrocTrInteractionDoStepReq` lands in a protected thunk, and `TrocTrInteractionDoStepDoInteractionOnceTimer` only completes an interaction the sender is already in.

**Settles it:** a call into the interaction system that opens a chest the player is not standing at, found statically and proven with one recording. Until then, chests stay hand-opened.

## Digging

**OPEN.** Two dig records carry output lists the block detector cannot see: `Action_dig_01` (`120040092`, items `1000629`, `200049`) and `gimmick_Dig_land_0001` (`1005245`, five items, each `1..1`). `block_ok` requires the zero pads at `+5` and `+64` to match, and these blocks carry a nonzero `u32` at `+64` (offsets of the fixed 68-byte block of that day; since 26949954 the second pad is the tail's `+22`, the list entry's own key, behind a variable-length middle, and `block_ok` compares `PAD_AT` with `TAIL_PAD_AT` the same way). Dropping that clause grows the population from 573/896 to 589/1038; the clause stays because it held the population constant across the 2026-09-12 off-by-4 fix. The `+64` value is a list-entry key shared between records as reusable loot groups, which may make this the same problem as the second yield route; `treasurebox_01`'s nine ids around `391518521` show at least one of the 16 lists is mis-parsed.

**Settles it:** dig once with `LogReceived=1`. Ids that do not match mean the detector is right to skip them; ids that match mean teaching `block_ok` a second shape without moving the 573/896 population. Also check whether the `+64` keys are `dropsetinfo` keys. Source: `docs/findings/2026-09-12-water-wells.md` §7 (local).

## Item names and the category triple from `.paz`

**OPEN, deliberately deferred.** The `categoryinfo` main/middle/sub triple and the localized display strings live in table bodies inside the `.paz` archives (about 31 GB under `0000/`). The triple would let a family be populated from the game's own data instead of curated by hand. Internal item names no longer need it: the looter's `[survey] bag:` line prints them live (`Water key=22008`, `Money_Copper key=1`). Deferred because no shipped family waits on it; record-name inference covers current needs. Know before starting: `pathc_clean.bin` is a DDS thumbnail cache, not a table body.

**Settles it:** an extraction tool that reads one known table body out of the archives and round-trips it. Source: `docs/findings/2026-09-12-water-wells.md` §4 (local).

## Drop-rate levers

**Collect node CLOSED, buff system OPEN.** `GimmickEventHandlerData_SetAdditionalCollectDropRate` is a gimmick-chart node writing per-instance state, unreachable by any write path here; do not spend more static time on `gimmick+0x1A0`. What it uncovered is the 122-value buff-effect kind enum. `[Dispatch] DumpBuffs=1` (log tag `[buffs]`) is built and ran twice on 2026-09-13: kind 2's key is `DropInfoData._dropTagNameHash` (seven `BuffLevel_CollectDrop_*` records, +10% collect-drop chance per level), and the money axis is `BuffLevel_Socket_AddMoneyDropRate` (`buffinfo` key 1000117, ten `VaryStaticStat` levels on `statusinfo` row 46). Both are dispatch-shaped parsed fields, effective only while the player carries the buff. Since 26949954 a `DumpBuffs` pass sees only the `buffinfo` and `statusinfo` records the game has loaded at that moment (every table is loaded lazily and evicted), and says so.

**Settles it:** one launch with the money socket equipped and one coin prop picked up with `LogReceived=1`, to see whether the buff scales placed money or only dropped money. Sources: `docs/findings/2026-09-13-drop-rate-levers.md` and `docs/findings/2026-09-13-buff-stat-census.md` (local).

## Money pouches

**BUILT and seen in game (0.15.0, 2026-11-03).** The link is `iteminfo._itemUseInfoList` (`+0x100`) -> an `itemuseinfo` RandomBox record (kind 2) -> its `DropSetKey` -> a `dropsetinfo` row (`analysis/FINDINGS.md` 2.1 and 2.6, local). The silver pouches (Modest, Full, Overflowing, Wayfarer's) pay from `DropSet_Money_Copper_100_500`, `_10000`, `_20000` and `_100000`, the copper pouches (Paltry, Light, Modest, Full) from `_1_10`, `_10_30`, `_50_70` and `_70_90`, and the Box of Fortune from `DropSet_Pinball_Bag`. `Pouches` (a `[Dispatch]` key in 0.15.0, `[Harvest]` since 0.16.0; dispatch still does the writing) multiplies both ends of every item amount on those rows and on every other RandomBox row an item names that no other source shares (88 rows; `just gen-dropsets`), through the `Rewards` write path (since 26949954 that is the `dropsetinfo` record-loader hook in `desert-dispatch`, patching each row's raw bytes as it loads, not a pass over parsed rows; not yet seen in game on that build). It is separate from `[Harvest] Money`, which edits the placed coin piles' own output blocks; the two do not stack.

At `Pouches=10`, Light Copper paid 200 (vanilla 10..30), Paltry Copper 21 (vanilla 1..10) and Modest Silver 1394 (vanilla 100..500). Back at 1, Modest Silver paid 207. That 1394 is not a flat 1000 shows that the live pouch path is the roller (min..max), not the grant-all routine at `min`.

## Two `Logging` records

**Half done (2026-11-02).** `gimmick_wood_firewood_0001` is a `Logging` row now: the archive-derived rule in `gen-collect-names` (`classify.rs`) picks it, because it is a `Gimmick_PickUp` record paying only wood-material items. `log_bamboo_1001` is still not a row: the rule does not pick it. The tag census found exactly two records with a `collect*` tag and an output block that no family covers: `log_bamboo_1001` (`1000669`, item `1002124`, `1..1`) and `gimmick_wood_firewood_0001` (`1010558`, item `710001`, `1..1`). The re-target unblocked it on 2026-09-24. The change: a `Logging` block in `crates/tools/extra-families.json`, one `HAND_TEST` assert in `gen-collect-names`' `render.rs`, regenerate (`COLLECT_RECORDS.len()` 279 to 281, `Logging` 141 to 143), then the help text, README row, ledger and loot-taxonomy note. Never hand-edit `collect.rs`. Each row stays CONFIRMED-STATIC until a pickup is logged, because a record holding an item instance ignores its block.

**Settles it:** pick up a firewood pile (survey `name=gimmick_wood_firewood_0001`) at `Logging=3` and expect `[recv] item 710001 x3`; `x1` moves it to `records_not_enabled`. Bamboo waits until the player can cut a stalk. Source: `docs/findings/2026-09-12-loot-taxonomy.md` §2.2, §4A (local).

## Item display-name table

**DECIDED, nothing built.** `docs/reference-items.md` names items by inference from the yielding records, the survey prints the internal `iteminfo` name, and neither is what the HUD shows (the inferred `firewood` and `firewood_fine` are **Timber** and **Fine Timber** in game, CONFIRMED-GAME 2026-09-24). Design: `crates/tools/item-display-names.json` keyed by item id, `{"display", "internal", "seen"}`, merged by the `items` tool into a Display name column and an `analysis/items.json` field. It fails on an id the walk does not know and refuses a row with no `seen`. Item `1` gets a note instead of a name, since copper, silver and gold are display units over one count.

**Settles it:** nothing to measure; it is a build task, and rows are added one pickup toast at a time.

## Settled

- **Currency multiplier:** resolved 2026-09-13, shipped in 0.5.0 as the `Money` family; `Money=3` on one `coin_0001` logged `[recv] item 1 x30`. Evidence: `docs/findings/2026-09-12-water-wells.md` §13.7 (local).
- **The water well is a `Foraging` record:** landed in 0.4.1; the 16 inert `Ingredients` rows became `records_not_enabled`. Evidence: `docs/findings/2026-09-12-water-wells.md` §3, §11 and §12 (local).
- **Multi-step gimmick test:** resolved 2026-09-13, no: a forged pickup at a well emptied it permanently, so the looter refuses the well by record key (`never_forge_pickup`). Evidence: `docs/findings/2026-09-12-water-wells.md` §13.1 (local).
- **The second yield route:** settled 2026-11-03 from the archive tables (26361232). `dropSetInfoList` (`gimmickinfo +0x120`) is on 327 records and none of them is one of the 316 `collect.rs` rows, so the gatherer's multiplier misses nothing it was meant to cover. The 327 are breakables, containers, chests and the 66 trees on `DropSet_TreeWeapon`; the breakables' rows are `[Dispatch] Breakables` since 0.15.0 (`just gen-dropsets`), unverified in game. Evidence: `analysis/FINDINGS.md` 7.6 (local), `desert_tools::gimmick_walk::full`.
