# Dispatch internals

Sources: `crates/desert-dispatch/src/lib.rs`, `hook.rs`, `patch.rs`, `scan.rs`, `apply.rs`, `remember.rs`, `node.rs`, `buff.rs`, `config.rs`, `crates/desert-core/src/dispatch_walk.rs`, `walk.rs`, `manager.rs`, `drop_levers.rs`, `gimmick.rs`, `CLAUDE.md` (How Desert Dispatch works). Evidence: `docs/findings/2026-09-10-dispatch.md`; `docs/findings/2026-11-29-build-26949954-retarget.md`; `docs/reference-internals.md` §20 (§20.3.1 duration, §20.5 and §20.18 banking, §20.14 accessor census, §20.17 and §20.22 `dropsetinfo`).

## What it is

The dispatch subsystem began as a read-only census of the game's dispatch missions (**FactionOperation** internally) and now also edits them. Since build 26949954 it does so **as the game loads them**: two inline hooks on the `FactionNode` and `dropsetinfo` record loaders rewrite a record's raw bytes just before the game parses it, the way the gatherer's `gimmickinfo` hook always has. It also keeps a cumulative census of every mission and reward row the hooks have seen, read off the disk's bytes, which is why it exists in the first place.

**Why hooks.** Through 26636972 every static-info table was parsed once during loading and its objects lived for the session, and this crate edited those parsed objects from its own thread, with no hook and no code patch. Since 26949954, by the game's code, a record can be loaded on demand and its parsed object freed 30 s after its last access, then re-parsed from disk (`desert_core::manager`): a freshly re-parsed record would be vanilla until the next poll, and a dropset row is typically parsed at the moment the game rolls it, so the roll would pay vanilla. The edit had to move into the loader, where every load passes. What the two launches so far (both 2026-11-29) showed is the other path: both tables parsed whole at boot through the same loaders, and no on-demand load of either in those sessions (`records seen` stayed at 1120 and 15420). On the second, with the guard fixed, the hooks read and walked every record they own (below); every lever was at 1, so **no edit has been seen in game on this build**.

Each dispatch mission is a `FactionScheduleInfo` inside a `FactionNodeInfo` record.
Build 27471360 replaced the inline localized `operationName` with a four-byte key.
Both the plugin and the dropset generator read that key before the two-byte group.
In memory the game stores the resolved name index at `+0x6C` and the group at
`+0x6E`. Mission entries shrank from `0x128` to `0x100` bytes. The node still
holds the list at `+0xC8` and its count at `+0xD0`. The Windows live-edit test
targets the second mission to catch errors in the entry size.

### Checking the mission layout after an update

Run the Dispatch suites with a fresh extraction while evaluating a new build.
The full verification recipe also requires the reviewed hashes for that build.

```bash
export CD_TABLES="$(mktemp -d)"
just extract-tables --out "$CD_TABLES"
CD_REQUIRE_TABLES=1 nix develop --command cargo test --locked --release \
    --target x86_64-unknown-linux-gnu -p desert-core -p desert-dispatch \
    --test dispatch_walk_real --test banking_real --test patch_real -- --ignored --nocapture
```

On build 27471360 all 1,120 nodes must parse, including 705 nodes with 939 missions.
The executable tests check the game's field reads, mission stride, loader prologues
and banking gates. The table tests check edits against copies of the archived records.

## Reaching the tables

`gimmick::AccessorSites::scan(img, image_base)` walks the image once for two patterns at the same time: the getter's prologue and bounds check (`GETTER_PATTERN`, 139 hits on 26949954) and every caller's `mov rcx,[rip+slot]; call rel32` (`CALL_PATTERN`, 25,489 pairs). Each getter is followed to its accessor function (one per static-info type), and its manager slot is the unanimous vote of the caller pairs whose call lands on it, at least `MIN_SLOT_VOTES` (2) of them. The accessor's head comes in two encodings (`gimmick::ACCESSORS`): the table name loaded directly (`lea r8,[rip+string]`, 122) or through a pointer cell holding its VA (`mov r8,[rip+cell]`, 17). Five tables have no settled slot (`KeyMap`, `gamebalanceinfo`, `sheetmusicinfo`, `ValidScheduleAction`, `materialrelationinfo`) and are reachable by loader only. `sites.manager_slot(img, table)`, `sites.record_loader(img, base, table)` and `sites.stream_fill(img, table)` look up against the one scan. The image base belongs to the scan: without one the indirect (`mov`) encoding is not searched. This subsystem scans with a base (it needs `FactionNode`, which is named through a pointer cell, plus `dropsetinfo`, `Skill`, `buffinfo` and `statusinfo`); the looter and gatherer scan without.

History: on 26636972 the slot load sat inside the getter (`mov rcx,[rip+slot]; cmp r8d,[rcx+0x28]`, 159 getters, 151 accessors, 131 `lea` + 20 `mov`); through 26480954 there were no getters, one inline run in four encodings, 154 copies on 26345091 to 26480954 and 149 before.

Across the plugin, startup makes 9 full passes over the image:

| Site | Passes |
| --- | --- |
| `crates/desert-harvest/src/looter/game.rs` `pattern::find_unique_multi`, the ten signatures | 1 (was one per signature) |
| `crates/desert-harvest/src/looter/game.rs` `rtti::vtables_for_class` | 3 |
| `crates/desert-harvest/src/looter/tables.rs` accessor scan (getter and caller patterns), no base | 1 |
| `crates/desert-harvest/src/gatherer/entry.rs` accessor scan, no base | 1 |
| `crates/desert-harvest/src/gatherer/catch.rs` `CATCH_SITE` | 1 |
| `crates/desert-dispatch/src/scan.rs` accessor scan, with base | 1 |
| `crates/desert-dispatch/src/scan.rs` `[banking]` gates, `pattern::find_unique_multi` over `DEFERRED_GATE_SIG` and `SURPLUS_GATE_SIG` | 1 |

The three RTTI walks are a dependency chain (descriptor, then locator, then vtable), so they cannot be batched like the signatures.

## The two loader hooks

`scan::start` publishes the ini into `config::LIVE`, runs the accessor scan and installs both hooks (`hook::install_loader`) before anything else this thread does. The loaders are `+0x530050` (`FactionNode`) and `+0x5ADDC0` (`dropsetinfo`) on 26949954, `(mgr = rcx, status* = rdx, idx = r8w, stream = r9)`, resolved by content and never by address. Both open `mov [rsp+0x10],rbx; mov [rsp+0x20],r9; mov [rsp+0x18],r8w`, 16 bytes of three whole position-independent instructions (`patch::LOADER_PROLOGUE`), which are read back and compared before anything is patched. The stream layout (buffer `+0x20`, size `+0x28`, cursor `+0x2c`) is parsed off each accessor's fill sequence at install, or probed on the first call. On the first launch all three lines of each hook (`record loader at`, `stream layout`, `-> stub`) printed at 0.66 s, and the first calls came at 14.97 s (`dropsetinfo`) and 15.78 s (`FactionNode`); on the second, 0.16 s, then 9.77 s and 11.13 s.

The guards, in order, each failure a vanilla record and a counter, the first of each kind said once: `[Dispatch] Enabled` (one atomic; `0` returns at once); the index below the manager's count; the entry holds no object yet (the loader's own early-out); for `dropsetinfo`, the entry's key is a row a lever owns (`dropset_table::lookup` or `is_dispatch_reward`, before a byte is copied; the 15,000-odd other rows are counted as `not a lever row` and left alone); the stream is the whole table with its cursor at the entry's file offset (the boot pass, seen in game: `FactionNode` 1120 loader calls over a `0xBE0E4`-byte stream, `dropsetinfo` 15420 over `0x234162`) or the one record the entry describes (cursor 0, size equal to the entry's size; what the lazy accessor fills, not yet seen in game), the record being the entry's size at buffer + cursor either way (`record_bytes`); the record's prefix repeats the entry's key and index; and the record **walks to exactly its last byte** (`dispatch_walk::faction_node` / `dispatch_walk::dropset`). That last check replaced the census-based write gate (`node::WriteGate`, `gate.rs`, both gone): one misread width anywhere and the walk ends somewhere else. Then a lever row's walked identity is checked against the generated table (`patch::check_lever_row`), a reward row's weights against its `totalDropRate` (`patch::check_weights`), and every value an edit starts from must lie in the band a vanilla one lives in. Every guard up to here passed in game on 2026-11-29 for every record: `[hook] stat FactionNode: records seen 1120, stream unread 0, key mismatch 0, walked ok 1120, walk failed 0, records edited 0`, `[hook] stat dropsetinfo: records seen 15420, stream unread 0, key mismatch 0, walked ok 324, walk failed 0, rows edited 0 ..., not a lever row 15096, refused 0`, `remembered 939 missions (0 refused), 324 rows (0 refused)`, `dropset levers: pouches 88 rows, breakables 15 rows loaded so far (of 88 and 15)`. What follows them, the write into the stream buffer, did not run: the levers were all at 1.

As first written the stream guard accepted only the one-record shape. On the first launch it refused every boot stream (`[hook] dropsetinfo idx 112: stream cursor 0x8382 size 0x234162, expected a one-record stream (cursor 0, size 0xCF)`; the extracted header gives that row offset `0x8382`, size `0xCF`), so `[hook] stat FactionNode` read `records seen 1120, stream unread 1120`, `dropsetinfo` `records seen 15420, stream unread 324, ... not a lever row 15096` (324 = the 88 + 15 lever rows and the 221 reward rows), nothing was remembered and no lever did anything. The whole-table arm was added the same day; `[hook] <table> first record stream read: <one record per load | whole table, cursor at the record's offset> (...)` names the first stream read, and the refusal now reads `... is neither a one-record stream (cursor 0, size 0x..) nor a whole-table one (cursor at the entry's offset 0x..); not patching it`. Seen in game on the second launch: `[hook] dropsetinfo first record stream read: whole table, cursor at the record's offset (idx 112, cursor 0x8382, stream size 0x234162, record size 0xCF)`, the same for `FactionNode` (idx 0, cursor `0x0`, stream `0xBE0E4`, record `0xC4`), and no refusal.

Before any lever is consulted, every mission of a walked record and every lever row goes into `remember`, whatever the levers say: the stream is the only place the vanilla numbers exist. Every reload rewrites the same slot with the same numbers.

The hooks hold no shared state but atomics and call no game function; only the say-once lines log from a game thread. `[hook] stat <table>: records seen N, stream unread N, key mismatch N, walked ok N, walk failed N, ...` is printed at most every 60 s when a counter moved (every poll under `Debug=1`).

## The levers

The loader and the live pass use different representations of the same settings.

| Lever | Raw field (load) | Parsed field (live) |
| --- | --- | --- |
| `Speed` | the **middle** step's `operationProgress`, `u32` tenths of an hour, `vanilla / Speed` floored at one tenth | `steps[1]+0x08` (`STEP_DURATION`) |
| `MaterialReduction` | `resourceDataList` quantity at row +12, 30-byte stride | list at +0x70, count at +0x78, quantity at row +8, 32-byte stride |
| `NoSkillRequirement` | `needSkillInfo`, a `u32` `Skill` **key**: write `0` | `OP_SKILL_REQ` `+0xA2`, a `u16` index: write `0xFFFF` |
| `AnyOperatorCount` | `needOperatorMinCount`, `u32`: write `1` | `OP_MIN_OPERATORS` `+0x90` |
| `Rewards` | the `i64` min/max pair of every entry but kind 13, in `DISPATCH_REWARD_KEYS` rows (221) | entry `+0x38`/`+0x40` |
| `Pouches` / `Breakables` (`[Harvest]`) | the same pair, kind 0 only, in `dropset_table::ROWS` (88 + 15) | the same |

On 26949954's tables `patch_real` pins what a full set of levers does: all 939 missions' durations move, 149 lose a skill requirement and 246 a minimum above one (693 already ask for one). The skill requirement is the trap `OP_SKILL_REQ` warns about: a key on disk, where `0` means none, and an index once parsed, where `0xFFFF` means none and `0` makes the mission permanently unstartable (§20.16). `OP_MIN_OPERATORS` has the same shape: `0` is stricter, not laxer.

### Material cost reduction

On build 27471360 the 939 operations have 2,648 cost rows. The slider covers
1,744 rows across 858 missions. Camp Funds (key 11) are never discounted.
All 81 funds-only operations, including banking, stay unchanged.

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

`DryRun=1` counts proposed loader changes and skips live edits, including
restoration. `just verify` checks all mission records and the material reader
in the installed executable. The player confirmed the slider in game on
build 27311695. At 47%, the log showed 858 missions updated on the first
pass and zero further changes on the second.

**`[Dispatch] Enabled=0`** leaves both hooks installed (an inline hook can only be installed safely before the loaders are in use) and makes them return after reading one atomic: nothing is read, remembered or written, and every record loaded while it is `0` is vanilla. Set back to `1` mid-session, it takes effect for every record loaded afterwards. Turned off mid-session, the live path also puts the loaded records back. Through 26636972, `Enabled=0` at launch meant nothing was read for the whole session.

`[Harvest]`'s `Pouches` and `Breakables` are written here too, because the `dropsetinfo` hook lives here (through 26636972 the table was reachable only through this subsystem's with-base scan). Harvest publishes `Pouches`, `Breakables` and its own `DryRun` (1/1 under its `Enabled=0`) into `desert_core::drop_levers`, a one-`AtomicU64` mailbox with a generation; the `dropsetinfo` hook reads it on the game thread (one atomic load) and the watch loop on its poll (`[ini] from [Harvest]: Pouches=.. Breakables=.. DryRun=..`). `[Harvest] DryRun` decides their dryness, `[Dispatch] DryRun` does not. A `Pouches`/`Breakables` still under `[Dispatch]` is ignored with a warning; `desert_harvest::migrate::move_drop_keys` moves them at launch.

## The live path

A changed lever reaches every record loaded afterwards through the hooks, but not the records parsed right now, which keep the levers they were loaded with until the game frees them (which for a faction node the player keeps open may be never). `apply::missions` and `apply::rows`, on this subsystem's thread, rewrite those to `vanilla x lever` from `remember`, twice, one watch interval apart, so a record loaded with the old levers between the change and the first pass is caught by the second. Nothing runs at startup: nothing is loaded through the hooks yet (the boot pass comes 10 to 15 s in and is patched at load). A pass collects the loaded candidates (entry key matches, object non-null), **pins** them (`manager::pin`: stamp the entry's expiry to `PINNED`, wait 50 ms, re-read the object pointer) and writes only into objects still in place; a record not loaded is not a skip, the next load applies the levers. Before a field is written, the record's key, its operation or entry count, the operation's key and step count, the entry's kind and weight must be the remembered ones, and the value there now must be the remembered vanilla or something this plugin could have written from it. The parsed `Skill` index is learned from an untouched parsed object or the `Skill` manager's entries, since the disk holds a key. The parsed offsets were derived offline for 26949954 and are **not yet confirmed in game**: no dispatch lever has been moved on this build, so this path, its pin and `node::parsed` have never run there (the census that read `LOOKS RIGHT` on 2026-11-29 comes from the hooks' walk of the raw bytes and says nothing about them). Log: `[live] missions (levers changed; ...): N remembered, N loaded and pinned (N not loaded), N rewritten, N unchanged; N scalars written`, the same for `[live] dropset rows`, and a `[live] WARN` naming any skip reason.

Immediately before each live mission write, the worker verifies the pin,
node and mission keys, operation and step counts, both array pointers and
the field's value against the plan. A mismatch stops further edits to that
mission in this pass and increments the write refusal count. Each field
has its own check, so an earlier edit can already have succeeded.

## The census

`scan.rs`'s `watch()` never returns. Every 2 s it reads what the hooks remembered: one line per mission the first time it is seen (`LogRecords=1`; the disk's values, with what the levers make of them), one per reward row and entry under `DumpRewards=1`, and, once the count has held still for two polls, cumulative summaries: `[census] missions so far: ...`, `[census] condition leaves: ...` (a histogram of condition **types**, since a mission's conditions are inline trees on 26949954, not `conditioninfo` keys), `[census] skills: ...`, `[census] rewards: ...`, `[census] verdict: ...`, and `[rewards] rows so far: ...` / `[rewards] verdict: ...`. Then `dropset levers: pouches N rows, breakables N rows loaded so far (of 88 and 15)`. The census is the disk's vanilla whatever the levers say, and it reads no parsed object. `verdict()`'s constant detection (`all_equal`) is what caught the wrong duration offset (§20.3.1); it gates nothing any more, but do not remove it. `MaxLines` budgets every census line per tick. `DumpRaw` is accepted and does nothing since 26949954.

## Banking and the buff census

At startup `scan.rs` resolves the two gates that would let a finished mission bank a figure (deferred reward, surplus-worker bonus) by signature (`node::globals`, one walk) and prints them on the `[banking]` line, read-only. They read `0` on every build read in game (25116796, 25246367, 26361232, 26636972); on 26949954 they resolve to `0x738A288` / `0x73615C8` and both read `0` on the first launch (2026-11-29). Check that line after an update. `DumpBuffs=1` runs a separate read-only census of `buffinfo` and `statusinfo` (`buff.rs`, `census.rs`), logged under its own `[buffs]` tag; since 26949954 a pass sees only the records the game has loaded at that moment, and says so.
