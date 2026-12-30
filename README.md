<img src="assets/logo.png" alt="Desert Tooling goblin" width="96" align="left">

# Desert Tooling for Crimson Desert

Auto-loot nearby items, change gathering yields and adjust dispatch missions
from one in-game menu. Press **Insert** to open it. Automatic gathering starts
off and all multipliers start at 1×.

[Item Limits](crates/desert-tooling/README.md#item-limits-experimental)
lets you set a bag target for each plant, resource or catch. Auto gather
stops at that number and resumes when you use some.

The experimental [Nearby NPCs](crates/desert-tooling/README.md#nearby-npcs-experimental)
tab lets you adjust Trust for nearby people, pets and special mounts.
Changes can persist in your game save after you remove the plugin.

<br clear="left">

> **Why did auto-loot leave a stack on the ground?** The game picks up a
> dropped stack in one piece. With a limit of 25 Peonies and none in your
> bag, auto-loot leaves a stack of 358 intact. You can still gather up to
> 25 from plants. To take the whole stack regardless of your limit, pick
> it up by hand.

[Download the latest release](https://github.com/KiefBC/desert-modding/releases/latest) ·
[Player guide](crates/desert-tooling/README.md) ·
[Compatibility](docs/src/dev/current-state.md) ·
[Changelog](crates/desert-tooling/CHANGELOG.md)

[![Compatibility with the latest Steam build](https://raw.githubusercontent.com/KiefBC/desert-modding/badges/desert-tooling.gif)](baise.toml)

## Install

1. Close the game. Install [Ultimate ASI Loader](https://github.com/ThirteenAG/Ultimate-ASI-Loader)
   as `winmm.dll` in the game's `bin64` folder.
2. Copy `DesertTooling.asi` and `DesertTooling.ini` from the release zip into
   that folder. **Upgrading?** Replace only the ASI to keep your settings.
3. Launch the game. Use **F9** to pick up one nearby target or **F10** to
   toggle automatic gathering.

You can also use Definitive Mod Manager's ASI tab. Unmount the retired
Desert Gatherer pack and turn off DMM's gathering multiplier first.
Otherwise the rates multiply together.

![Desert UI’s Harvest page with auto-loot presets, gathering toggles and the ground item yield slider](assets/desert-ui-harvest.png)

*Preview of the new Desert UI. The current release uses the [ImGui menu](assets/readme_image.webp).*

## Build and test

Use Linux or WSL with Nix and flakes enabled. Run these commands from the repository root.

```sh
nix develop
just build
just test-native
just docs
```

Open `target/book/index.html` for the handbook. `just install` copies only
the plugin into `bin64`. Set `CD_BIN64` to change the destination.

- [Build and test](docs/src/dev/build-and-test.md) covers Windows pickup and Trust replay,
  checks against the installed game and packaging.
- [Workspace](docs/src/dev/workspace.md) maps the crates and explains the runtime rules.
- [Overlay](docs/src/dev/overlay.md) covers the experimental Rust menu.
  Run `just preview` on X11 or `just preview target/harvest.png` without a display.
  `just desert-ui` builds it separately.
- [Versioning and releases](VERSIONING.md) lists the crate versions and release steps.

[MIT license](LICENSE)
