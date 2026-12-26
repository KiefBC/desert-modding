# Build, test and just recipes

Sources: `justfile`, `flake.nix`, `.cargo/config.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `crates/desert-tooling/src/lib.rs` tests, `CLAUDE.md` (Commands).

## The toolchain

`nix develop` gives the Rust toolchain, the mingw linker, `just` and `mdbook`. Every `just` recipe also works from a plain shell: outside the dev shell it re-runs its commands through `nix develop --command` and exports the flakes `NIX_CONFIG` itself.

`.cargo/config.toml` makes `x86_64-pc-windows-gnu` the default target and holds the `[env]` block that keeps libstdc++ out of the plugin (`CXXSTDLIB=""`, `-fno-threadsafe-statics`). The linker and the `+crt-static` rustflags live in `flake.nix`, not in `.cargo/config.toml`: the `CARGO_TARGET_..._RUSTFLAGS` variable replaces any `target.<triple>.rustflags`, so every flag for that target must be in the flake.

## Test without launching Crimson Desert

Use `just replay` for a quick pickup and Trust regression check. Use `just verify`
before handing off a gameplay change. Both run the code in the working tree
and leave the running game, its settings and the installed ASI alone.

The Windows replay runs in a separate process so the game's one-time API
slots can point at test functions. It uses the real settings parser, scene
reader, target selection, inventory checks, sweep callback, event builder
and catch-count callback. A simulated queue records the payloads. The
expected bytes come from 23 pickups in a build 27311695 play session in
`crates/desert-harvest/tests/fixtures/pickups-27311695.tsv`. The recorded
distances are rounded. Each row gets a simulated scene containing that target.
The fixture contains no addresses or save data. The replay checks all 23
payloads twice. With Harvest debugging off it expects zero diagnostic payload
reads. With debugging on it expects one per request and identical queued bytes.

Additional scenarios cover two distinct hedgehogs, a lingering catch, an
inventory that fills after selection, ownership changes, unreadable actor
types, reused IDs, cancelled requests, coordinates and world resets. The
retry test advances the clock directly to either side of 30 seconds.
Synthetic carcass and body scenes check the seven-byte requests, ownership
at selection and send time, friendly and protected characters, and how
Hunting scales eligible drops exactly once across repeated callbacks.
The item notification replay combines the Marigold index, source and key
from the log with synthetic quantities. It rejects an unrelated catch, a
different plant, invalid amounts, stale notices and duplicate learning.
A missing or renamed replay test fails the recipe.

A synthetic guard exercises the Trust reader, dry run, signed event
payload, actor replacement, movement, concurrent score changes and readback.
Two Brown Dogs share a character key and switch
order during an edit. The replay checks that the event targets the selected
dog's entity ID, that a bear and a goose appear and that a fish stays out.
The replay supplies the resulting score itself.

The Windows Dispatch test uses local buffers to apply and restore speed,
skill and worker settings. It changes pointers, keys, counts, pin expiry
and the planned value to check that stale writes are refused.

The replay checks what the plugin sends and how it responds to simulated
observations. It cannot show that the game accepted an event, credited a
stack, or drew the overlay. Reserve a loaded-save check for changed game
interfaces, rendering, release validation or a specific behavior that the
fixtures cannot reproduce. Capture several such checks in one session.

## Recipes

`just` with no argument lists them.

| Group | Recipe | What it does |
| --- | --- | --- |
| Build | `build [crate]` | Release build of the plugin, or one crate |
| | `tools` | Build the host tools in `crates/tools/` (own workspace) |
| | `desert-ui` | Build the [experimental menu](overlay.md#desert-ui-experimental) separately |
| | `dist` | ASI release zip and `SHA256SUMS` into `dist/` |
| | `install` | Copy `desert_tooling.dll` into `bin64` as `DesertTooling.asi`; refuses while the game runs, warns about pre-merge `.asi` files; `CD_BIN64` overrides the path |
| | `clean` | Remove build output and `dist/` |
| Test | `replay` | Isolated Windows pickup and Trust scenarios |
| | `test-desert-ui` | Preview, Windows overlay and DX12 readback tests |
| | `verify` | Run `test` and `test-game` without installing or launching the game |
| | `test` | `test-native` then `test-win` (Windows binaries through WSL interop) |
| | `verify-fixtures` | Check the executable, extraction build and SHA-256 of every extracted static-info header and body |
| | `test-game` | The `#[ignore]`d tests against the real exe and tables (`game_exe`; every ignored `desert-core` test, which is `gimmick_real` and `dispatch_walk_real`; `banking_real`; `patch_real`) |
| | `tools-check` | Tools clippy and unit tests |
| | `tools-check-game` | The tools' `#[ignore]`d tests (exe, table or a built plugin) |
| Lint | `clippy` | Both targets, `-D warnings` |
| | `audit` | RustSec check of `Cargo.lock` |
| | `check-imports` | Fail if the built plugin imports a DLL outside the allowlist |
| | `check-versions` | Fail if `README.md` / `VERSIONING.md` drifted from `Cargo.toml` |
| | `sync-versions` | Rewrite those version strings from `Cargo.toml` |
| | `ci` | `clippy test tools-check audit check-versions check-imports` |
| Game | `retarget <subcommand>` | Re-target after a game update: `report`, `triage`, `census`, `calls`, `callers`, `prologue`, `pe` |
| | `sigscan` | Re-check every byte signature and static-info type name against the exe |
| | `evidence [flags]` | Optional: export Ghidra evidence into `evidence/` (needs Ghidra) |
| | `log` | Follow `DesertTooling.log` |
| | `yields` | Show the looter's learned yields cache |
| | `extract-tables [--out DIR]` | Every static-info table out of the game's archives into `analysis/tables/` |
| Misc | `logo` | Rasterise `assets/logo.svg` into the overlay's logo blob |
| | `docs` | Build this book into `target/book` |
| | `docs-serve` | Serve it on `127.0.0.1:3000` with live reload |

For one test, call cargo directly:

```bash
nix develop --command cargo test --target x86_64-unknown-linux-gnu -p desert-core ini::tests::key_names
```

## What the tests cover

- **Unit tests** on both targets. The cfg split (see [Workspace and rules](workspace.md)) is what lets most of them run natively.
- **Property tests**, `crates/desert-core/tests/props.rs`: proptest over the byte parsers (`gimmick`, `pe`, `rtti`, `pattern`, `ini`, the manager-slot resolver and, since 26949954, the `dispatch_walk` record walks). Arbitrary input never panics and the output is self-consistent. They stand in for fuzzing on stable. Add one for any new parser of game bytes.
- **Shipped-ini tests**, `crates/desert-tooling/src/lib.rs`: every subsystem parses `DesertTooling.ini` back to its own defaults with no warning, every key of every section is present, and the sections are in menu order. They compare keys and defaults only, not comment or help text.
- **Game tests**, `#[ignore]`d:
  - `crates/desert-harvest/tests/game_exe.rs` checks signature uniqueness, the actor manager, native event builders and agreement between the two scan methods.
  - `crates/desert-core/tests/gimmick_real.rs` checks the full-bag stack ceilings, record loader, manager slots, catch site (and the actor register read off it), the shared accessor scan, `gimmick::multiply` doubling both quantities in every output block of each `collect.rs` record against the archive table, output-block item ids, the `KeyOnly` record prefix (`the_table_body_is_key_only_with_one_header_per_record`), indirect-template tables, the accessor census with its slot vote, every named table's slot and loader.
  - `crates/desert-core/tests/dispatch_walk_real.rs` (4): every `factionnode` and every `dropsetinfo` record of the extracted tables walks to exactly its last byte through `desert_core::dispatch_walk` (939 missions; 149 skill requirements over 13 keys; 693 with a minimum of one; 221 reward rows), the generated `dropset_table` matches the walks, and the raw "no skill" value is no `Skill` key. It is the oracle that keeps `desert_core::walk` in step with its offline twin, `crates/tools/src/gimmick_walk.rs`.
  - `crates/desert-dispatch/tests/banking_real.rs` (2): both `[banking]` gate signatures resolve exactly once to zero-initialised data, and both dispatch record loaders resolve with the 16-byte prologue the hooks check.
  - `crates/desert-dispatch/tests/patch_real.rs` (2): the load-time patch over every mission and every lever row of the archive tables changes exactly the bytes it says, to exactly the wanted values (939 + 149 + 246 mission edits; 103 lever rows and 221 reward rows).

  The table tests read `analysis/tables/` (from `just extract-tables`) or `CD_TABLES`. Both `just verify` and `just test-game` run `just verify-fixtures` first. It checks `build-id.txt` against `CALIBRATED_BUILD` and uses the reviewed `crates/tools/fixtures/<build>.sha256` manifest to check the executable (`EXE` or `CD_BIN64`) and every extracted static-info file. Extra tables fail too. Other files such as localization data are outside the extraction.

  When retargeting, extract into a fresh directory with `just extract-tables --out DIR`. Confirm the Steam build and executable digest against the retarget report. Create the next manifest with SHA-256 sums for `CrimsonDesert.exe` and the extracted header and body files, using each basename and two spaces after the digest. Review the new manifest alongside the calibration change. The verifier never rewrites its reference from the files under test.
- **Tool game tests**, `just tools-check-game`: the tools' `#[ignore]`d tests, among them `crates/tools/src/bin/retarget/expect.rs`, which pins `retarget census` and `triage` to the supported build. `crates/tools/tests/retarget_cli.rs` runs every `retarget` subcommand against a synthetic PE under plain `just tools-check`.

## CI and release

`ci.yml` runs on pull requests, pushes to `main` and Mondays at 06:00 UTC. A Windows job runs the isolated pickup replay. The Linux job checks the tools, versions, Clippy, native tests, Windows compilation and DLL imports. Dependency auditing runs separately. The installed game and extracted tables are only needed locally.

`release.yml` runs on a `desert-tooling-v*` tag. It checks that the tagged commit is on `main` and the tag matches the source version, reruns `check-versions`, `clippy` and `test-native`, builds the ASI zip, verifies `SHA256SUMS`, publishes the GitHub release, then a second job uploads the same zip to Nexus Mods per `crates/tools/nexus-targets.json`. Launching the game with the build is a manual step before the tag; see [Versioning and releases](../repo/VERSIONING.md).

## After a game update

The full procedure, with what each tool prints, is [Re-targeting and analysis tools](retarget.md). In short:

1. `just retarget report`. `Verdict: clean` means no signature and no template constant moved; otherwise the page says which, and is the skeleton of the findings note.
2. For what moved: `just retarget triage` (what is left of each dead signature), then `calls`, `callers` and `prologue` on it, and `census` for the accessor template. Accept a new signature only at an exe-wide count of 1, and a stolen count only from `prologue --stolen K`.
3. `just test-game` and `just tools-check-game`. A failure on a pinned address means re-pinning the test, not a broken plugin, when the plugin resolves at runtime.
4. Launch once with normal settings and read the first log lines: from `[harvest]`, in this order, `[gimmick] record loader at`, `[gimmick] stream layout: ...`, `[hook] record loader ... -> stub`, `[catch] hook at`, `[sig] N found, 0 missing`, the four looter hook lines (`area_sweep`, `enqueue`, `[hunting] loot_grant`, `[itemlog] handler`); from `[dispatch]`, the two `[hook] <table> record loader ... -> stub` lines, the slot lines and `[banking]`, then `[hook] stat` and the census verdicts as records load. Any `idx N: stream cursor ...` line means that loader's records are being left vanilla. The full list is in [Re-targeting and analysis tools](retarget.md).
5. Re-pin the walk calibration from the extracted table (`just extract-tables`; `crates/tools/src/bin/gen-collect-names/table.rs` `CALIBRATION`, `crates/tools/src/bin/items/checks.rs` `EXPECT_*`, `crates/tools/src/paths.rs` `CALIBRATED_BUILD`). Never override it. Then run `gen-collect-names` and diff `collect.rs`.
6. Write `docs/findings/<date>-build-<id>-retarget.md` and the ledger rows.

The worked examples are `docs/findings/2026-11-01-build-26345091-retarget.md` (the first with `retarget`, and a same-day hotfix that cost one report), `docs/findings/2026-11-29-build-26949954-retarget.md` (the largest change so far: lazy loading, new hooks) and `docs/findings/2026-09-24-build-25477059-retarget.md`.
