# Introduction

Source: root `README.md`, the header comment of the root `Cargo.toml`.

Desert Tooling is one ASI plugin for Crimson Desert Enhanced, written in Rust and cross-compiled to Windows x64. Ultimate ASI Loader, installed as `winmm.dll` in the game's `bin64`, loads it. It is re-targeted to Steam build 26949954 and was seen working there on 2026-11-29 (its second launch that day; the first patched nothing and was fixed): the yield multipliers, the live re-apply, auto-gather and the catch multipliers, and the dispatch half reading its records. The dispatch settings, `Pouches`, `Breakables`, `Hunting` and `DumpTable` have not been tried on this build, and no gathered amount has been counted on it.

The plugin is one `DesertTooling.asi`, one `DesertTooling.ini` and one `DesertTooling.log`. Three subsystems live inside it, each with its own section of the ini and its own tag on every log line it writes:

| subsystem | what it does | ini section | log tag |
|---|---|---|---|
| Harvest | auto-loot for gathering nodes, and the gathering yield multipliers | `[Harvest]` | `[harvest]` |
| Overlay | the in-game settings menu, `Insert` | `[Overlay]` | `[overlay]` |
| Dispatch | faster dispatch missions, bigger mission rewards, a dump of both into the log, and a read-only buff/stat census (`[buffs]`) | `[Dispatch]` | `[dispatch]` |

Every subsystem uses `desert-core` for logging, safe memory reads, hooks and pattern scanning.

## How this book is organised

- **Using the mod** covers installation, the menu, keys, settings, logs and game updates. It includes the full player manual and changelog.
- **Developing**: how the workspace is built, tested and laid out, and how each subsystem works, plus the tracked developer documents (tools, versioning, design notes, the hudhook fork) included verbatim.
- **Reverse-engineering record (local only)**: the private RE record in `docs/`, mounted as it is. Those files are gitignored and exist only in the maintainer's checkout. On a fresh clone the book still builds, and those pages show an unresolved include instead of content.

Pages marked "Included verbatim" are the repository files themselves; edit the original, not the page.

## Where versions live

See [Versioning and releases](repo/VERSIONING.md) for the crate versions. The first line of `DesertTooling.log` identifies the installed plugin and subsystem versions.
