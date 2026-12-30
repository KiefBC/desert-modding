# Workspace and rules

Only `DesertTooling.asi` ships. The root Cargo workspace builds the Windows
plugin, shared libraries, a diagnostic DLL and the experimental menu.

| Under `crates/` | Responsibility |
| --- | --- |
| `desert-tooling` | Entry point, host check, shared log, INI setup and subsystem threads |
| `desert-core` | Guarded memory access, hooks, scans, table readers, logging and settings schemas |
| `desert-harvest` | [Pickups](looter.md), [gathering yields and catches](gatherer.md) on one worker |
| `desert-dispatch` | [Missions, rewards and shared drop tables](dispatch.md) |
| `desert-overlay` | [Menu](overlay.md), input and settings persistence |
| `desert-ui`, `desert-render`, `desert-preview` | Experimental controls, drawing and Linux preview |
| `desert-pazdump` | Developer diagnostic with its own DLL entry point. Keep it out of releases. |
| `tools` | Separate Linux Cargo workspace for [offline tools](../repo/tools/index.md) |

## Startup and safety

1. Keep `DllMain` short. Check for `CrimsonDesert.exe` because the loader
   also runs in helper processes. Leave file I/O to the startup thread.
2. Initialize the log, check for old plugins, create or migrate the INI
   and start each subsystem on its own thread. Harvest and Dispatch install
   hooks early so their switches can work during play. A disabled Overlay
   skips graphics setup completely.
3. Keep panics out of shipped code. Release builds abort on panic, taking
   the game with them. Handle failures and document each unsafe block.
4. Use `desert_core::safe` for game memory. Revalidate identity and lifetime
   before writes. Keep pure decisions available to native tests and put
   Windows APIs behind `#[cfg(windows)]`.
5. Use `crate::log!` with the crate's `LOG_TAG`. The shared logger opens,
   appends and closes for each write. A failed log write can be dropped.

## Adding a setting

Update the owning crate's parser, defaults and schema together. The schema
drives both menus and the startup INI. Update the commented release template
in `crates/desert-tooling/DesertTooling.ini` and run `just test-native`.
The tests check that every schema key is present and each parser reads
its own defaults without warnings.
