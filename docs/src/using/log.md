# Reading the log

Source: `crates/desert-core/src/log.rs` (`line`, `emit`), the `LOG_TAG` constants of each crate, the log calls in `crates/desert-harvest/src/entry.rs`, `crates/desert-harvest/src/looter/{game,entry,hunting}.rs`, `crates/desert-harvest/src/gatherer/{entry,hook,catch}.rs`, `crates/desert-overlay/src/lib.rs`, `crates/desert-dispatch/src/{hook,scan,apply,node}.rs`; file names from `crates/desert-tooling/src/lib.rs`, `crates/desert-overlay/src/rewrite.rs`, `crates/desert-harvest/src/looter/entry.rs`, `crates/desert-harvest/src/gatherer/dump.rs`.

`DesertTooling.log` sits in `bin64` beside the game exe. Every subsystem writes into it, and it is append-only: it grows every session and is safe to delete at any time. Developers can follow it with `just log`.

## Line format

```text
[+seconds] [tid] [tag] message
```

The seconds are since the plugin started, to three decimals, and the thread id is the Windows thread that asked to log. A line that waited 2 ms or more for the log's lock gets ` [log-lock wait N ms]` appended. An example from the shape test in `log.rs`:

```text
[    1.500] [tid    42] [harvest] hello
```

## Tags

| tag | written by |
|---|---|
| `[tooling]` | the plugin's own startup: the version line, ini seeding, the `[Looter]`/`[Gatherer]` migration, the stale-`.asi` guard |
| `[core]` | `desert-core`, the shared plumbing |
| `[harvest]` | Harvest: auto-loot and the yield multipliers |
| `[overlay]` | the Overlay (menu) |
| `[dispatch]` | Dispatch |
| `[buffs]` | Dispatch's read-only buff/stat census (`DumpBuffs=1`) |

Inside a subsystem's lines a second bracket names the part that wrote it, for example `[harvest] [sig]`, `[harvest] [gimmick]` or `[dispatch] [banking]`. To see one subsystem, grep for its tag: `just log | grep '\[harvest\]'`.

## A healthy start

The first line names the plugin's version and each subsystem's (`Desert Tooling <ver> loaded, pid <n> (harvest <ver>, overlay <ver>, dispatch <ver>)`). After it:

- **Harvest**, the yield hooks first: `[gimmick] record loader at +0x...` (`+0x3E7730` on 26949954), then `[gimmick] stream layout: buffer +0x20 size +0x28 cursor +0x2c (one record per load through this accessor, cursor 0; parsed from the accessor's fill sequence)`, then `[hook] record loader +0x... -> stub ...`, then `[catch] hook at +0x... -> stub ...; actor in <register>`. Then the auto-loot: ten `[sig] <name> = +0x...` lines, one per byte signature, then the summary `[sig] 10 found, 0 missing, <n> actor-manager vtable(s), <n> ms`; two `[hook]` lines, `area_sweep +0x... -> stub ...` and `enqueue +0x... -> stub ...`; one `[hunting] loot_grant +0x... -> stub ...` line and one `[itemlog] handler +0x... -> stub ...` line; then `[event]` lines. When the game reads the gathering table, ten to fifteen seconds after launch, `[gimmick] first call: ...` prints the stream it was handed and the record's manager entry, `[gimmick] first record stream read: whole table, cursor at the record's offset (idx N, cursor 0x.., stream size 0x.., record size 0x..)` says how the game handed it over (`whole table ... (idx 0, cursor 0x0, stream size 0x103AE31, record size 0x21B)` on 26949954; `one record per load` if a single record came first), and `[gimmick] record header: key and index first, no name (26949954 shape)` says how records start (`name first, key after it (26361232 shape)` on 26361232 through 26636972, `key first (25477059 shape)` before). One `[gimmick]` line per gather record follows the first time each one is patched, for example `[gimmick] begonia_01 key=17020001 Foraging x10 blocks=4 applied 8/8: 4->40/7->70, 2->20/3->30, 1->10/1->10, 1->10/1->10`. On 26949954 the game can also load a single record when it is needed and free it 30 s after its last use, so these lines may arrive later in a session too; that has not been seen yet. All of these lines were seen on 26949954 on 2026-11-29, on the second launch of that day (on the first, the plugin as first built refused every record with `... expected a one-record stream ...`).
- **Overlay**: `[hudhook] DX12 hooks applied in <n> ms; press the menu key in game`.
- **Dispatch**: first its two loader hooks, each as `[hook] <table> record loader at +0x...` (`FactionNode` `+0x530050`, `dropsetinfo` `+0x5ADDC0` on 26949954), a `[hook] <table> stream layout: ...` line and `[hook] <table> record loader +0x... -> stub ...`, then one line saying what the hooks patch (and, when the game reads each table ten to fifteen seconds in, `[hook] <table> first call: ...` and `[hook] <table> first record stream read: whole table, cursor at the record's offset (...)`); under `Enabled=0` a line says the hooks are installed and return at once. Then the manager slot lines and a `[banking]` line reporting the two gates the game's mission-banking code sits behind, each found by signature (an address, or `not found by signature on this build`), and what that means for this launch. As the game loads missions and reward rows: one line per mission the first time it loads (`LogRecords=1`, with what the levers make of it), reward rows under `DumpRewards=1`, then cumulative summaries once a burst of loads has settled, `[census] missions so far: ...`, `[census] condition leaves: ...`, `[census] skills: ...`, `[census] rewards: ...` and `[census] verdict: ...`, and `[rewards] rows so far: ...` and `[rewards] verdict: ...`, then `dropset levers: pouches N rows, breakables N rows loaded so far (of 88 and 15)`. At most once a minute, when they moved, `[hook] stat FactionNode: records seen N, stream unread N, key mismatch N, walked ok N, walk failed N, records edited N (missions N), would edit (dry) N, scalars written N`, the same for `dropsetinfo` (with `not a lever row` and `refused`), and `[hook] stat rows edited per lever: ...`. `walk failed` should stay 0: a record whose walk does not end on its last byte is left vanilla, and the first one is named once (`[hook] <table> key K idx N: the walk stopped at byte ...`). On 26949954 (2026-11-29, every lever at 1) these read `records seen 1120, stream unread 0, key mismatch 0, walked ok 1120, walk failed 0, records edited 0` for `FactionNode`, `records seen 15420, ... walked ok 324, walk failed 0, rows edited 0 ..., not a lever row 15096, refused 0` for `dropsetinfo`, `remembered 939 missions (0 refused), 324 rows (0 refused)`, and both verdicts said `LOOKS RIGHT`; a line with an edit in it has not been seen on this build. Through 26636972 dispatch read parsed records in one pass and wrote nothing until its `[sum]` verdicts passed (`writes disabled ...`); that gate and those lines are gone.

If the stream layout could not be read off the game's code, the `[gimmick] stream layout` line in the harvest start is instead `[gimmick] stream layout not parsed (<reason>); probing the known layouts on the first call`, and the first call then settles it: `[gimmick] stream layout: buffer +0x.. size +0x.. cursor +0x.. (probed on the first call: ...)` means the yields work as usual, and `[gimmick] stream layout unknown on this build: not patching anything ...` means gathering yields stay vanilla for the session. Dispatch's hooks do the same under `[hook] <table> stream layout ...`.

From its once-a-second loop the yield half prints, at most once a minute and when it moved, `[stat] records seen N, stream unread N, headers unparsed N, key mismatches N, gather records recognised N, patched N, scalars written N`. On a healthy build `stream unread`, `headers unparsed` and `key mismatches` are 0 and `recognised` is not; `patched` and `scalars written` are 0 when every multiplier is 1x or under `DryRun=1`. The counts are of loads: the game's read of the whole table at launch gives `records seen 14218` on 26949954, and they grow past that only when a freed record is loaded again, which neither launch so far showed. On 26949954 the healthy line, seen 2026-11-29 with every multiplier above 1, is `records seen 14218, stream unread 0, headers unparsed 0, key mismatches 0, gather records recognised 294, patched 294, scalars written 1212`, and it did not move again that session. The first launch that day read `records seen 14218, stream unread 14218, ... recognised 0, patched 0`: the plugin as first built refused the whole-table read, which is the bug fixed since. Two warnings are written at most once each, checked at every `[stat]` line and when `records seen` reaches 1000: `[gimmick] WARN no record header parsed in N records: the record format changed; yields stay vanilla` and `[gimmick] WARN no record stream read in N records: the stream layout changed; yields stay vanilla` (logged on the first 26949954 launch, where the layout was right and the refused whole-table read was the cause). Either one means gathering yields are vanilla for this session; see [After a game update](game-update.md).

For auto-loot, `[event] enqueued` means the plugin sent the request. The game
can still reject it. Failed checks appear as `[event] NOT sent`. Turn on
`Debug=1` in `[Harvest]` to include the route, event header and payload bytes.
Leaving debug off avoids the extra reads and file writes during each pickup.
F7 recording and `LogReceived` have their own controls.

After a yield slider moves, the plugin rewrites the records the game has loaded at that moment (the rest get the new multiplier at their next load). Its first re-apply says which in-memory layout it found: `[live] parsed layout: key +0x10, list +0x128 -> +0x0, count +0x128 -> +0x8, entry 16, block item +0x68, min +0x20, max +0x28 (probed against N remembered records)` on 26361232 through 26636972; on 26949954 it is `key +0x8, list +0x128 -> +0x0, count +0x128 -> +0x8, entry 16, block item +0x80, min +0x38, max +0x40 (probed against 294 remembered records)`, seen 2026-11-29. Each move then logs `[live] re-applied Foraging=N Logging=N Mining=N Ore=N Money=N: N records rewritten, N unchanged, N not loaded, N skipped; N scalars written` (that day: `97 records rewritten, 197 unchanged, 0 not loaded, 0 skipped; 674 scalars written`); `not loaded` is not a problem, those records get the multiplier when they load. A record whose current values are not a whole multiple of vanilla is skipped with the reason `yield not a multiple of vanilla`, and one the game freed during the pass with `evicted or reloaded mid-pass`. If no layout fits, `[live] WARN parsed layout not found (<step: candidates>); sliders have no effect until the next load, the hook still multiplies at load` is followed by the summary `[live] WARN the parsed record layout is unknown on this build (see the parsed layout line); nothing was re-applied`. With `Debug=1` that search also prints the paths and hex windows a developer needs to read the new layout.

Dispatch logs `[live] missions` for changes to speed, skills and worker counts.
Rewards, pouches and breakables use `[live] dropset rows`. Only the affected
groups are updated. A second pass catches records loaded during the change.
Once the counts settle and all requested lines have printed, the census
waits for new records or newly enabled detail logging.

The catch hook (`Bugs`, `Fish`, `Critters`) logs `[catch] bug class=80 -> x3` or `[catch] fish class=23 -> x3` for a multiplied catch, and a creature it does not know as `[catch] type=06 class=.. not a known bug/fish class on this type; vanilla (logged once per class)`. With the 60-second summary, when anything moved, it prints `[catch] stat: grants seen N, type unreadable N, not a catchable type N, class unreadable N, not hand-catchable species N, unknown class N, multiplied N, left at 1x N`. With `Debug=1` every grant gets `[catch] debug: actor=0x.. type=06 class=.. chr=.. species=..` first. At startup `[species] table: N bug, N fish, N critter, N not catchable, N body, N friendly body, N protected, N unknown (N of M characterinfo names read off the manager entries)` says how the characterinfo rows were classed; since 26949954 the names come off the manager entries, so one walk names every row, loaded or not.

Bodies (`GatherBodies`): the F11 survey lists a dead person as kind `Body` (hostile), `FriendlyBody` or `BodyEmpty` (already searched), with `dd=` and `owner=-1` (unowned), `owner=<hex>` or `owner=?` (unreadable). A search logs `[skin] body ... gave: ...` where an animal logs `[skin] carcass ...`. A body with an owner or quest trigger is refused with `[gather] body eid=.. has an owner/trigger (id=..); skipped`, once per body. Dropped weapons and armour are ordinary items and appear as `Item`, governed by `GatherItems` and `GatherGear`. A dead actor of the protected class (the player's own characters) is never a candidate and logs `[corpse] dead protected actor 0x.. (type N, species row N): a playable character or companion, never searched (logged once per session)` once. The survey also tags one of the 71 containers in the generated container table with `container=item-container` or `container=furniture-drop`; that is a label only, and nothing picks them up (in game they are broken open, not taken). Once the catch side's 500-line cap is reached, a single line says so.

Anything that fails to resolve says so on its own line (`NOT FOUND`, `NOT hooking`, `FAILED`) and that part stays idle. See [After a game update](game-update.md).

The `[gimmick]`, `[live]` and `[dry]` lines record what was **written** to the records, not what you received. To measure real yields, set `[Harvest] LogReceived=1` and read the `[recv] item <key> x<count>` lines. Coin props write no `[recv]` line; measure `Money` from the bag count an F11 survey prints, before and after the pickup.

## Files beside the plugin

| file | what it is |
|---|---|
| `DesertTooling.asi` | the plugin; deleting it uninstalls it |
| `DesertTooling.ini` | the settings; recreated at every default on the next launch if missing |
| `DesertTooling.ini.tmp` | transient: the menu writes the new ini here, then renames it over the real one |
| `DesertTooling.log` | this log |
| `DesertTooling.yields` | a small learned cache of "this node gave this item"; it relearns itself if deleted |
| `DesertTooling.gimmickinfo.bin` | the vanilla `gimmickinfo` table body (about 17 MB on 26949954), written only with `[Harvest] DumpTable=1` and `DryRun=1`, when the game reads the table at launch. Not tried on 26949954: the game still reads the whole table at launch there, so the copy should be written as before; if the first load holds a single record instead, the log says `[dump] table NOT dumped: ...` once and nothing is written. Safe to delete |
