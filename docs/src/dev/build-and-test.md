# Build and test

Run commands from the repository root on Linux or WSL. With Nix and flakes
enabled, `nix develop` supplies Rust, MinGW, `just` and mdBook. If you already
have `just`, the recipes can enter the Nix environment for you.

```sh
just build
just test-native
just docs
```

The default Cargo target is Windows x64. The release DLL is
`target/x86_64-pc-windows-gnu/release/desert_tooling.dll`. Close the game
before running `just install`. It copies that file as `DesertTooling.asi`
and leaves the INI alone. The running-game check depends on `tasklist.exe`.

## Choose a check

| Command | Coverage | Needs |
| --- | --- | --- |
| `just test-native` | Pure logic, settings and generated data tests | Linux |
| `just replay` | Windows pickup and NPC Trust pipelines with recorded or simulated inputs | WSL with Windows interop |
| `just test` | Native tests, replay and Windows tests | Windows interop |
| `just test-game` | Fixture validation and ignored plugin tests against real files | Installed executable and matching tables |
| `just verify` | `test` and `test-game` | Both of the above |
| `just tools-check` | Host tools, Clippy and tests | Linux |
| `just ci` | Clippy, both test targets, host tools, audit, versions and DLL imports | Windows interop and audit database access |
| `just test-desert-ui` | Preview, rendering, Windows overlay and DX12 readback | Windows interop |
| `just verify-dist` | Verify the existing zip and `SHA256SUMS` | Linux, built DLL and matching sources |

GitHub CI runs the native tests and host tools, compiles the Windows tests,
checks DLL imports and verifies the release zip on Linux. A Windows runner
executes the library tests for `desert-core`, `desert-dispatch`,
`desert-harvest` and `desert-overlay`, the isolated pickup and Trust replay, and the Desert UI
DX12 WARP readback test. These Windows checks also run before publishing
a release. Checks that need game files or a loaded save run locally.

## Test without launching Crimson Desert

The replay runs in an isolated Windows process. It checks the bytes of 23
recorded pickup requests against `crates/desert-harvest/tests/fixtures/pickups-27311695.tsv`.
Simulated scenes cover inventory changes, catches, retries, ownership,
item notifications and world changes. Item Limits tests include split stacks,
a full bag, late inventory updates, mixed stone grades, oversized Peony
discards, fresh ground bonuses and manual pickups.
A synthetic guard exercises the Trust
reader, dry run, signed event payload, actor replacement, movement, concurrent
score changes and readback. Two Brown Dogs share a character key and switch
order during an edit. The replay checks that the event targets the selected
dog's entity ID, that a bear and a goose appear and that a fish stays out.
The replay supplies the resulting score itself.
It cannot confirm that a live game accepts changes or renders the menu.

For `just test-game`, set `CD_BIN64` to the folder containing
`CrimsonDesert.exe` if your install differs from the default in `justfile`.
Extract into an empty directory to avoid mixing builds.

```sh
export CD_TABLES="$(mktemp -d)"
just extract-tables --out "$CD_TABLES"
just test-game
```

`just verify` includes `just verify-fixtures` through `just test-game`.
It checks the build marker, file set and SHA-256 hashes against
`crates/tools/fixtures/`, then compares the quest items, ground item
limits and [Trust roster](../repo/tools/index.md#tables-and-generated-code).
These checks leave the generated files untouched. A new game build needs
[a compatibility review](retarget.md).

## Documentation and packaging

- `just docs` builds `target/book/index.html`. `just docs-serve` serves it
  with live reload at <http://127.0.0.1:3000>.
- Edit the book in `docs/src/`. Chapters in `repo/` include the original
  files. The research sources in `docs/reference-*.md`, `docs/findings/`
  and `docs/archive/` are private. The book uses `jq` from the Nix
  shell to skip those chapters when the local ledger is absent.
- `just dist` builds and verifies the [release archive](../repo/VERSIONING.md)
  in `dist/`. Use `just verify-dist` to repeat the check without rebuilding
  the plugin or replacing the archive. See [Overlay](overlay.md) for the
  offline preview and DX12 checks.
