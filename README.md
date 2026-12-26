<img src="assets/logo.png" alt="Desert Tooling goblin" width="96" align="left">

# Crimson Desert mods

Cargo workspace for my [Crimson Desert
Enhanced](https://store.steampowered.com/) mods. Verified in game on
Steam build **27471360** on 2026-12-18. The mods
load as one `.asi` plugin through [Ultimate ASI
Loader](https://github.com/ThirteenAG/Ultimate-ASI-Loader) (`winmm.dll` in the
game's `bin64`).

<br clear="left">

[![Desert Tooling status](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FKiefBC%2Fdesert-modding%2Fbadges%2Fdesert-tooling.json)](baise.toml)

<p align="center">
  <img src="https://raw.githubusercontent.com/KiefBC/desert-modding/badges/desert-tooling.gif" alt="Live status of Desert Tooling against the current Steam build" width="640">
</p>

<p align="center"><em>Live status, checked against Steam every 15 minutes by <a href="https://github.com/KiefBC/baise">baise</a>: it turns to "game updated - untested" when a patch lands.</em></p>

<p align="center">
  <img src="assets/readme_image.webp" alt="The Desert Tooling in-game menu: a row of tabs, the first one open on its presets, gather families and ranges" width="560">
</p>

<p align="center"><em>The in-game menu (<code>Insert</code>): every setting, saved to <code>DesertTooling.ini</code> as you change it.</em></p>

| Mod | Version | What it does |
| --- | --- | --- |
| [desert-tooling](crates/desert-tooling) | 0.19.3 | Auto-loot, gathering yields, dispatch levers and the in-game menu, in one plugin |

One `DesertTooling.asi`, one `DesertTooling.ini`, one `DesertTooling.log`. It
carries three subsystems, each with its own section in that ini and its own tag
on every log line:

- **Harvest** (`[Harvest]`, `[harvest]`): auto-loot for gathering nodes and the
  gathering yield multipliers.
- **Overlay** (`[Overlay]`, `[overlay]`): press **Insert** for settings and the experimental
  [Nearby NPCs Trust editor](crates/desert-tooling/README.md#nearby-npcs-experimental).
  Trust changes can persist in your save.
- **Dispatch** (`[Dispatch]`, `[dispatch]`): lower material costs, faster missions,
  bigger rewards, a dump of both into the log, and a read-only buff/stat
  census (`[buffs]`).

They live in [`crates/desert-harvest/`](crates/desert-harvest),
[`crates/desert-overlay/`](crates/desert-overlay) and
[`crates/desert-dispatch/`](crates/desert-dispatch), which are internal libraries now: they build no `.asi`, are never tagged and
are never released on their own. Also here: [`crates/desert-core/`](crates/desert-core), the
shared plumbing they all link (logging, safe memory reads, hooks, PE/pattern
scanning).

## Install

Grab the zip from the latest release, or build it yourself, then copy
`DesertTooling.asi` and `DesertTooling.ini` into the game's `bin64`.

- **Desert Tooling**: [desert-tooling-v0.19.3](https://github.com/KiefBC/desert-modding/releases/tag/desert-tooling-v0.19.3)

Older versions are on the [releases page](https://github.com/KiefBC/desert-modding/releases).

**Moving from the retired Desert Gatherer pack?** Unmount the pack and
disable Definitive Mod Manager's built-in gathering multiplier before using
Desert Tooling. You can still install the plugin through DMM's ASI tab.
Set your gathering rates in the plugin's Harvest menu.

**Upgrading from 0.9 or earlier:** nothing to do. `[Looter]` and `[Gatherer]`
became one `[Harvest]` section in 0.10.0, and your `DesertTooling.ini` is
migrated on the first launch, values and comments kept: `Enabled` comes out on
only if it was on in both old sections, `Debug` if it was on in either. The log
says so on one `[ini]` line.

**Upgrading from the separate plugins:** delete `DesertLooter.asi`,
`DesertGatherer.asi` and `DesertOverlay.asi` from `bin64`, along with their
`.ini`, `.log` and `.overlay.ini` files. Nothing is migrated from them: their ini
files are not read, and `DesertTooling.ini` is written with every key at its default
the first time the plugin runs. Leaving an old `.asi` in place is worse than
untidy: two copies of the same hook over one function crashes the game, so the
plugin refuses to install anything if it finds one still loaded, and says which
file to delete.

Editing the gathering multipliers from the in-game menu takes effect on the
**next gather**, not the next game start: the plugin rewrites the gather
records the game has in memory right after the ini change is picked up, and
every record the game loads or reloads afterwards passes through the plugin's
hook (on build 26949954 the game reads the whole table at launch and can
reload a record it has freed; no reload has been seen in play yet). How, and
what the log shows:
<https://github.com/KiefBC/desert-modding/blob/main/crates/desert-tooling/README.md#how-a-changed-multiplier-becomes-live>.

The `[Dispatch]` settings edit the mission and reward records as the game
loads them from its own files, so they are not saved into your game: turn them back and the missions go
back, and removing the plugin leaves nothing to undo. The reward multiplier banks
nothing either: a reward still waiting on you is worked out from the table at
the moment it lands, so set `Rewards` back to 1 and it pays vanilla. **Nor, on
any build measured so far, does anything else.** The game has code to bank a single
percentage figure for a finished mission in the save, part of it a bonus for
sending more workers than the mission needed, the one thing `AnyOperatorCount`
could have inflated, since it tells the game every mission needs only one
worker. Both switches that code sits behind were **off** on every build read in
game (25116796, 25246367, 26361232, 26636972 and 26949954): no mission
defers a payout, and the figure
ignores the worker count entirely. The plugin reads both at startup and says so
on the `[banking]` line of `DesertTooling.log`; check it after a game update,
because an update can flip them. If a future build did, it would be bounded to
the 143 of 939 missions that can repeat, it would clear itself as those rewards
landed, and it would not be a corrupted save; `Speed` and `NoSkillRequirement`
leave nothing behind at all either way. `DesertTooling.ini` says all of this
above the key.

The zip holds `DesertTooling.asi`, `DesertTooling.ini`, the README, the
CHANGELOG and the licence, flat at the archive root, so it can be extracted
straight into `bin64` or handed to Definitive Mod Manager as-is.

## Build

Developed on NixOS; the flake provides the Rust toolchain and the Windows
cross-compiler.

```bash
nix develop
cargo build --release
```

The workspace builds two DLLs under `target/x86_64-pc-windows-gnu/release/`.
Only `desert_tooling.dll` ships. `just install` copies it to `bin64` as
`DesertTooling.asi`, and `just dist` packages that plugin. The separate
`desert_pazdump.dll` is a developer diagnostic with its own entry point.
Leave it out of game installations.

### Test without restarting the game

Run `just replay` after pickup changes. It runs the Windows pickup code in a
test process, checks the 23 recorded pickup payloads and simulates inventory,
catch, retry and world changes. It needs no installed game.

Run `just verify` for the replay, the Linux and Windows plugin tests and
read-only checks against the installed executable and extracted tables. Both
commands work while the game is running. Neither installs a plugin or loads
a save. The [testing guide](docs/src/dev/build-and-test.md) explains when
a live check adds evidence.

The default build uses ImGui. Run `just desert-ui` for the optional Rust
menu or `just preview target/nearby-npcs.png 2` for an offline sample.
See the [overlay guide](docs/src/dev/overlay.md) for details.

## Rules the plugin follows

1. **Never panic**: `panic = "abort"` is set, so a panic is a crash to
   desktop. Clippy denies `unwrap`, `expect`, unchecked indexing, `panic!` and
   friends in shipped code.
2. **Never dereference game memory**: all foreign reads go through
   `desert_core::safe`, and no pointer is cached across frames.
3. **Only run inside `CrimsonDesert.exe`**: the loader also pulls plugins into
   `crashpad_handler.exe`; bail out of `DllMain` there.
4. **No file I/O in `DllMain`**: the loader lock is held; work happens on
   threads the plugin starts.

## More

[`VERSIONING.md`](VERSIONING.md) covers the versioning scheme and release
procedure. Changelog: [desert-tooling](crates/desert-tooling/CHANGELOG.md).

## License

MIT ([`LICENSE`](LICENSE)). Fork it, take pieces of it, ship your own version.
Keep the copyright notice with the source and you have met the only condition.
