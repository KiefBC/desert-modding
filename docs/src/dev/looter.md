# Looter internals

The paths below are relative to `crates/desert-harvest/src/looter/`.
Read `docs/reference-internals.md` before changing game memory access or event
handling. The address and offset history lives in `docs/reference-ledger.md`.

## Where to change pickup behavior

Both F9 and automatic gathering call `Gatherer::pickup` in `autogather.rs`.
The worker controls timing and connects three layers.

| Layer | Files | Responsibility |
| --- | --- | --- |
| Game reads | `actors.rs`, `game.rs`, `game/pickup.rs`, `tables.rs` | Read a scene, resolve actor components and supply details for candidates in range. |
| Decisions | `classification.rs`, `selection.rs`, `tracking.rs` | Classify observations, choose the nearest eligible action and track each pickup through acknowledgement, cooldown and retry. |
| Execution | `autogather/inventory.rs`, `autogather.rs`, `events.rs`, `payload.rs` | Check the bag, park one request, recheck it on the game thread and build the event. |

For example, to change how plants without a prompt compete with nearby nodes,
edit `selection.rs`. The selector receives positions, entity IDs and indices
into the current scene. It asks the reader for details in distance order and
stops at the first eligible action. An armed twin within 10 cm takes precedence
even while that twin is cooling down. A plant with no twin uses its normal
gathering category.

The three decision modules forbid unsafe code and run in `just test-native`.
Use `just replay` to exercise the Windows reader, worker and sweep together.
See [Build and test](build-and-test.md) for the limits of each check.

## Start-up

The looter is one half of `desert-harvest`. `desert_harvest::start()` runs on the `desert-harvest` thread and never returns; the looter's steps come after the gatherer's two hooks.

1. Read `[Harvest]` from `DesertTooling.ini` through `ini::lines_in_section`, once for both halves; a missing file or key means the default.
2. `game::resolve()` scans the startup image for the signatures in `game::SIGNATURES` and `native::SIGNATURES`. The current build uses a validated client slot to locate the actor manager.
3. Five hooks install during startup. They handle the game-thread sweep, event recording, Hunting, ground item yield and the HUD item log. A failed signature or layout check leaves the corresponding feature unavailable.
4. The event API (`prepare`, `desc_by_id`, `alloc_event`, `enqueue`, the steal check) is resolved from the signature hits.
5. The main loop polls hotkeys every 30 ms, stats the ini once a second, waits a 20-second boot grace before the first heap walk, retries finding the world every 3 s, and resolves the `TrocTrProcessPickUpItemOnceTimer` descriptor once the world exists.

## The write path

The game's event allocator and enqueue read thread-local state (`gs:[0x58]`), so the build-and-send sequence must run on the game thread. The plugin thread never sends: it parks a `PickupRequest`, and the `area_sweep` hook, which runs on the game thread every frame, drains it. **Anything new that writes to the game must follow this park-and-drain shape.**

The selected action determines the event. Plants and ground items use
13-byte pickup payloads with different mode bytes. Catches use 8 bytes and
skinning or searching a body uses 7. The sweep rechecks the world, actor
identity, player route, ownership where applicable, and inventory before
enqueueing. A failed check cancels the request.

After three timed-out attempts the worker pauses that target for 30 seconds.
Both F9 and auto-gather respect the pause. Changing worlds clears the list.

A confirmed ownership refusal blocks that actor while it remains in the
scene. If it disappears or another actor takes its ID, the worker drops
the refusal. When the sweep cannot verify ownership it skips the pickup
and waits 30 seconds before checking again. Neither refusal uses an attempt.
The reply travels on the pickup's own channel, so a late reply from an old
world cannot block a new actor.

Only a successful enqueue starts the cooldown and counts as an attempt. A cancelled request keeps earlier attempts. An actor disappearing ends the wait without proving that an item arrived. For catches, the grant hook can settle the request even while the actor is visible. The grant must follow the send and match the entity ID and character row. The worker compares actor addresses only within the client scene, so a replacement actor can reuse an ID without inheriting a previous catch. A catch grant records the game choosing a quantity. It does not prove the inventory accepted it.

The worker checks the bag for both F9 and automatic pickups. The sweep hook checks the tab and any required stacks again before sending. An over-capacity or unreadable bag blocks pickups. At capacity, the current record must declare all possible outputs, and each must fit an existing stack under both the archive ceiling and `StackLimit`. Cached observations can only raise the estimated yield. The cache is scoped to the executable header and archive index.

## Containers

The container table is a survey-only diagnostic. `just gen-containers` (`crates/tools/src/bin/gen-containers.rs`) writes `desert_core::container_table` from the archives: each `gimmickinfo` record is walked from its key through its tags, and each `interactioninfo` record's `checkLootableField` is read off its head. A record with a take interaction (`checkLootableField` 1, named `Gimmick_PickUp*`, `ItemHot_Collect*` and the like) that is not a puzzle box or part, chest, furniture storage or personal storage is a `FurnitureDrop` with the tag `furniture_drop` (12) or an `ItemContainer` with `catch_itemcontainer` (59). The key sets match the catalogue database for 26361232.

These 71 records carry a take interaction in the archive, but in game they are broken apart to loot, never taken: there is no take prompt. Nothing targets them. `actors::classify` does not look them up, so they classify by their objects like any other gimmick (armed in focus: `Interactable`; out of focus: `Inert`), and the `GatherItems` path cannot reach them because none is named `item_basic*` (`actors` test `no_container_is_a_ground_item_target`). The only consumer is the F11 survey, which looks the key up with `container_class(key)` (binary search over the sorted table) and adds `container=item-container` or `container=furniture-drop` to the line. A lever that sent them the ground-item `PickUpItem` event was built for 0.14.0 and withdrawn before release for that reason.

## Table reads since 26949954

A static-info record can be loaded on demand and evicted 30 s after its last access (the game also parses whole tables at boot), so the looter's table reads (`tables.rs`, `species.rs`) take a record's key and name off its manager entry (48 bytes: key `+0`, name object `+8`), which is there whether or not the record is loaded, and need the parsed object only for field reads (a node's output list, an item's tab), which decline while it is not loaded. `species.rs` names every `characterinfo` row this way in one walk; through 26636972 it probed the name inside parsed records and named only loaded rows. Only managers the startup scan saw with 48-byte entries are read (`AIEventTableInfo`'s 56-byte entries are refused). The slots come from the same accessor scan, now one walk for the getter and caller patterns with each slot settled by vote. On the first 26949954 launch (2026-11-29) the three slots resolved (`[slot] 133 of 134 settled slots index 48-byte entries`) and `[species] table: ... (7315 of 7315 characterinfo names read off the manager entries)` printed; the field reads off parsed objects were not exercised (auto-gather logged nothing on that launch, cause not established; it now logs `[gather] auto: no scene: <reason>`, at most every 30 s, and under `Debug=1` `[gather] auto: nothing eligible in N m (N on cooldown): <why>; N actors in the scene`). On the second launch that day auto-gather worked on creatures: `[gather] auto: no scene: eid map rejected` once at 20.8 s, while the world was still loading, then ten critters and three fish sent as forged `PushCharacterToInventory (Catch)` events, each `gone after 0.1 s` (the fish 1.2 s), `gathered 13 of 13 sent`, until `bag full (145/145 in tab 1)` stopped it. No gather node (plant, ore, log) was auto-gathered that session (`no armed Gather node within 6.0 m`), so the forged `PickUpItem` on a node, the steal check and a node's output-list read are not seen on 26949954. `[recv]` parsed nothing either: every handle event was rejected by tag (`handle events seen 2224 ..., parsed 0, rejected ... tag 2202 / kind 22`), as before this build, so `LogReceived` and yield learning print nothing.

## Ground item yield

On build 27311695 the loose-item handler copies the original into a grant
row at +0x2F03D27. At +0x2F03D2F it checks the **original** UID. All ones
selects source 0x20, matching the recorded dried fish, carrots, rosemary,
lavender and timber. An assigned ID selects source 9. The copy itself always
has an all-ones UID, so testing only the copy would allow re-pickups through.

At +0x2F03F70 the game has built the row and has yet to add it to inventory.
The callback uses the frame only during that call. It checks the inline
vector, original UID and matching copy index and quantity. It scales only
the separate copy's 64-bit count at +0x10. A failed pickup leaves the world
instance intact. Each attempt starts from the original amount. The callback
ignores the non-grant branch, assigned IDs, mismatched copies and unknown keys.

`just gen-quest-items` generates the list from the inventory groups for food,
ingredients, herbs and materials with stack limits of 50 or 100. `just verify`
checks it against the extracted tables and follows the copy helper and
constructor in the executable. The Windows tests simulate a failed grant,
a retry and a re-pickup. For live verification compare a `[ground]` line
with the corresponding `[recv]` quantity and bag change. Also check a
discarded item stays unchanged. The UID split is verified in code, but a
controlled discard has yet to establish which route each item takes.

## The `Hunting` hook

Bodies are a third class beside animals and catches. `gen-species` classifies every non-`Animal_` `characterinfo` record with the `Dead_Loot` interaction by the game's ally groups in `charactergroupinfo` (0.14.0; 0.13.0 used `isEnableFriendly`, which means "can be befriended" and was wrong): a member of `CharacterGroup_Ally_Player`, or `nonePlayerSubType == 3` (playable), is `Protected` (41 rows; never searched, caught or skinned; includes seven hostile machines, deliberately); `Ally_NPC`, `Ally_Guard` or `Ally_Mercenary` is `FriendlyBody` (4402; the game always lists Guard and Mercenary with NPC); `Ally_Enemy` or `Ally_Aniaml_Wild` is `Body` (1414); a record in no ally group falls back to `isEnableFriendly` (0 `Body`, 1 `FriendlyBody`). A dead `Protected` actor is `None` in `corpse_kind` and logs `[corpse] dead protected actor ...` once per session. `species.rs` serves the classes, and `species.rs` serves them like the other classes; `GatherBodies` and `GatherFriendlyBodies` pick which are aimed at, using the same forged dead-drop event as `GatherCarcass`. Before sending, the body's owner id is read as the game's loot gate does, `*(*(actor+0x68)+0x118)`: null or a u64 at `+0x20` equal to -1 is unowned, anything else (or a failed read) is refused, once on the plugin thread and again on the game thread. Animal carcasses do not use this gate. Class byte 0x5A is shared by dead bandits and animals, so the species table, not the byte, decides. The loot-grant hook gates on the method only, so `Hunting` scales body searches too. Ground drops from enemies are `item_basic_*` props under `GatherItems`/`GatherGear`.

A carcass's loot comes from two arrays on the animal's `characterinfo` record, rolled lazily inside the grant, and one of them is the shared `dropsetinfo` table that dispatch also writes. So the multiplier is applied downstream of both, in the hook on `loot_grant`, and only when the loot-method mask includes method 0 (search or skin). It edits nothing static, so uninstalling is the revert. The reasoning and the measured log are in the `hunting.rs` module comment. On 26949954 `loot_grant` is `+0x2FD5670`, re-derived by position and identity (its `rdx` spill is back, third), and the hook steals 15 bytes (`GRANT_STOLEN`; 13 on 26636972).

## Item notifications and yield learning

On 27311695, `native::item_notice_layout` checks the handler and its
`ItemLogData` constructor against the startup image. The handler reads a
16-bit item index at grant offset 8. The constructor copies a 64-bit
quantity from offset 16. The existing HUD gate copies both before filtering.
`payload::notice_fields` rejects the empty index and quantities outside
1–10,000. `notices.rs` queues up to 64 observations without waiting for
space. The worker resolves item keys, counts dropped notices and logs
`[recv]` lines when requested. The named event decoder is a fallback.
Only one source is active per session.

Learning requires a successful gather send, a notification from source
`0x1C` within two seconds, and a matching declared output in the loader's
baseline. A matching notice consumes that send. Unrelated notices leave
it available. The largest observed count can increase the space required
for a declared output. Neither a notice nor a disappearing node proves
the bag balance changed.

## The item-log filter

`LootLogMinTier`, `LootLogMoney` and `LootLogQuest` thin out the HUD's side item log, the "Item xN" lines a pickup slides in. The hook is on the line builder itself, `+0x121E290` on 26949954 (`+0x11A43C0` on 26636972, `+0x116BFB0` on 26480954, `+0x116B800` on 26423880, `+0x116A5B0` on 26361232, where it was found), `(this, const Grant* g, u16 source, ...)`, reached only through a `jmp` thunk in the UI notification manager's handler table. It returns at once when a stack `bool` is set or `source` is 7 or 0x18; otherwise it looks the record up by the `u16` at `g+8` (an `iteminfo` record **index**), builds one `ItemLogData` and queues it for the side list (`UIGamePlayControlRootItemLog`). It is `void`. The manager has seven `ItemLogData` builders; a probe build hooked all of them and only this one fired on pickups, once per `[recv]` line (a Dragonfly at index 1201, a Peony at 1293, both matching `iteminfo`).

It is the third code patch in the workspace and the first that can **skip** a game function. `trampoline::gate_hook_stub` saves the four argument registers, calls the callback, restores them and `rsp`, and then either `ret`s to the thunk's caller (callback returned 0) or replays the 15 stolen bytes and jumps back in (on 26949954 the spills `mov [rsp+0x10],rbx; mov [rsp+0x18],rbp; mov [rsp+0x20],rsi`, no frame pointer). Skipping is the path the builder takes itself when its skip flag is set, so nothing is allocated or leaked; the item has already been granted upstream, so the bag, `[recv]` and quest conditions are untouched.

`itemlog::on_item_log` reads the index through `safe`, the record through the `iteminfo` manager slot the looter's accessor scan already resolves (`tables::item_slot_addr`, no new image pass), and `itemType` `+0x38` / `itemTier` `+0x3A` from it on 26949954 (`+0x37`/`+0x39` through 26636972; every `*Info` record lost its 8-byte string key and gained `staticInfoIndex`; on 2026-11-29 the debug line read plausible values there, `type=52 tier=2`, `type=32 tier=0`, but no tier was being filtered, so a hidden line has not been seen on this build). Since 26949954 the record is loaded on demand: a parsed object that is not loaded reads as a failed read, which shows the line. `logfilter::decide(min_tier, money, quest_switch, quest, facts)` is the policy, pure and natively tested, in this order: tier 0 skips classification after the optional notification copy; any failed read, or a tier above 5, shows the line; money (`itemType` 32) shows under `LootLogMoney=1`; a quest item shows under `LootLogQuest=1`; otherwise the tier must reach the minimum. Counters go to `[itemlog] stat: seen N, shown N, hidden N, unreadable N, quest N` on the 60 s summary (`unreadable` and `quest` are parts of `shown`, so `seen = shown + hidden`), and `Debug=1` logs `[itemlog] debug: idx=.. source=0x.. r9=.. type=.. tier=.. quest=0|1|? key=.. -> shown|hidden (Decision)` (500 a session). On both 26949954 launches that line printed `key=?`; the key is now read off the manager entry (`itemlog.rs` `entry_key`), not yet seen in game. Tier and money were seen working in game on 2026-11-03 (CHANGELOG 0.16.0); `LootLogQuest` has not been.

Which items are quest items is `desert_core::quest_items`, a sorted list of item keys generated by `just gen-quest-items` (`crates/tools/src/bin/gen-quest-items.rs`, a port of `analysis/items_catalog.py` `itemgroups()`) from `itemgroupinfo` and `iteminfo`. An item's inventory group path is the longest parent chain among the groups that list it (a group listed by two parents takes the later one in record order, as the Python's dict does); it counts when that path, by the groups' editor names (the display names are in the encrypted `.paloc`), is `ItemGroup_Equip / ItemGroup_ETC_Quest / ...` (Equipment > Key Item, 1106 on 26361232), `ItemGroup_Main / ItemGroup_ETC_Quest_Memory / ItemGroup_ETC_Quest_Normal` (Item > Keepsake > Quest Item, 37) or `/ ItemGroup_Collection_Quest_Reward` (Quest Reward, 3), `ItemGroup_Main / ItemGroup_ETC_Document / ItemGroup_Collection_Quest_Reward_Document` (Item > Document > Quest Reward, 1), or `ItemGroup_Main / ItemGroup_ETC_Key / <any child>` (Item > Key > Key, 47): 1194 keys, the same set `analysis/db/catalog.db` `items_items.inventory_group_path` gives. The hook has a record index, not a key, so `itemlog::tick` turns the list into `logfilter::QUEST_MAP`, a bit per `iteminfo` record index (16384 bits; a longer table is refused with one line), on the harvest thread after the boot grace: since 26949954 it walks every `iteminfo` manager entry and reads the key off the entry itself (`desert_core::manager::key`, entry `+0`), loaded or not, so the first walk covers the whole table without waiting for an item layout to latch, and logs `[itemlog] quest items: N of M records marked (table K keys, R records read)`, with a WARN when fewer than half the table's keys were found. Later walks, every 30 s, read only entries not examined yet and log only when the count moved. Through 26636972 the walk waited for the parsed item layout to latch and read keys off loaded records. The hook loads one bit; until the first walk it gets `None` and the tier decides.

## Hooks and stolen bytes

`trampoline` (in `desert-core`, always compiled) builds the stub and patch bytes so they are unit tested natively; `hook` (Windows only) does the RWX `VirtualAlloc` and the prologue overwrite. The stolen byte count is the caller's job and must be whole, position-independent instructions read off a disassembly. `SWEEP_STOLEN` and `ENQUEUE_STOLEN` in `looter/entry.rs` carry the reasoning for their values.
