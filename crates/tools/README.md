# Developer tools

These Rust programs run on Linux in a separate Cargo workspace. From the
repository root, use the Nix shell and build them once.

```sh
nix develop
just tools
tools=crates/tools/target/x86_64-unknown-linux-gnu/release
"$tools/retarget" --help
```

`just tools-check` runs Clippy and ordinary tests. `just tools-check-game`
runs ignored tests that need local inputs such as the game, extracted
tables or a built plugin. For a direct Cargo command from the root, set
`CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu`. Cargo otherwise picks up
the root Windows target even with `--manifest-path crates/tools/Cargo.toml`.

## Input paths

| Variable | Default |
| --- | --- |
| `CD_BIN64` | `/mnt/f/SteamLibrary/steamapps/common/Crimson Desert/bin64` |
| `CD_GAME_DIR` | Parent of `CD_BIN64`, containing the archives |
| `EXE` | `CrimsonDesert.exe` in `CD_BIN64` |
| `CD_APPMANIFEST` | `appmanifest_3321460.acf` in Steam's `steamapps` folder relative to `CD_BIN64` |
| `CD_TABLES` | `analysis/tables` for fixture checks and plugin tests |

Set `CD_BIN64` first if your install differs. Use `--out DIR` for extraction
and `--tables DIR` for generators to select another directory.

## Tables and generated code

`just extract-tables` runs `paz extract-tables`. It writes the static-info
headers, bodies and build marker. Start with an empty directory when the
game changes. `just verify-fixtures` checks the installed executable, build
marker and complete set of extracted tables against the reviewed hashes,
then compares generated quest items, ground item limits and the Trust roster.

```sh
export CD_TABLES="$(mktemp -d)"
just extract-tables --out "$CD_TABLES"
just verify-fixtures
"$tools/items" --tables "$CD_TABLES" --record peony_01
```

Generators read the installed archives by default. Review the diff after
running one. Change its inputs or rules to correct the output.

| Command | Output and purpose |
| --- | --- |
| `"$tools/gen-collect-names"` | `collect.rs` for gathering families. Needs `crates/tools/extra-families.json` and `analysis/strings/gimmick.eng.tsv` or `--strings FILE`. |
| `just gen-species` | `species_table.rs` for catches and lootable bodies |
| `just gen-item-limits` | `limit_items/data.rs` for gathering rewards and catches. Regeneration uses `analysis/strings/item.eng.tsv`. Use `--check` to verify keys without the local names. |
| `just gen-containers` | `container_table.rs` for survey labels |
| `just gen-dropsets` | `dropset_table.rs` for dispatch rewards and exclusive pouch and breakable rows |
| `just gen-quest-items` | `quest_items.rs` and Harvest's `looter/ground_items.rs`. Use `--check` to compare without writing. |
| `"$tools/gen-trust" --check` | Compare the Nearby NPCs roster with the tables in `CD_TABLES` (default `analysis/tables`). |
| `just logo` | Overlay `logo.rgba` from `assets/logo.svg`. The rasterizer supports the logo's pixel-art paths. |

The Rust tables live in `crates/desert-core/src/` except for `ground_items.rs`
and `trust/names.rs` under `crates/desert-harvest/src/looter/`.

`gen-trust --check` derives eligible character keys and the flag for shared
or individual Trust records from `characterinfo`, `tribeinfo` and
`mercenaryinfo`. A clean checkout needs only the extracted tables for
this check. If you keep local exports, provide both `analysis/npcs/npcs.tsv`
and `analysis/strings/character.eng.tsv`. The tool also compares English
names in that case. Running it without `--check` requires both exports and
rewrites the roster.

## Looking up data

- `paz list --group 0008` lists archive entries. `paz cat <path> -o FILE`
  writes one decoded file. The reader refuses encrypted entries.
- `items` rebuilds `analysis/items.json` and `docs/reference-items.md`.
  Query by item ID, inferred name, `--record`, `--family` or `--unclassified`.
  `--loose` uses a wider detector and separate files. Extra matches can
  include records the plugin cannot multiply.
- `fieldnames` indexes field names from the executable's error messages in
  `analysis/fieldnames.json`. Use `--rescan` after an update, then query
  a class or use `--field` or `--grep`.

## Checking the executable

Start with `just retarget report`. Run `just retarget <command> --help`
for options. Use `--exe` to inspect a different executable.

| Command | Use |
| --- | --- |
| `triage` | Check signature matches and identify changed patterns |
| `census` | Inspect table accessors, manager slots and loader layouts |
| `pe` | Show image headers, sections and data directories |
| `calls`, `callers` | Inspect calls in a range or references grouped by function |
| `prologue` | Inspect instruction boundaries at a proposed hook site |

`just sigscan` prints **file offsets** and match counts. Check the counts
even when the command succeeds. `dis <start> <end>` and `xrefs <address>`
take hexadecimal **relative virtual addresses** (RVAs). Convert through
the PE section table or use the `f:` prefix for file offsets in `retarget`.
Section names change between builds. Function boundaries come from the
exception directory. A string can be reached through a pointer even if
it has no direct code references.

`just evidence` optionally exports a call graph from a running GhidraMCP
server. It reuses existing files in `evidence/`. Use a separate `--out`
directory per build or `--force` to refresh. Keep local exports out of Git.
The walk follows direct calls and external tail jumps. It skips indirect
calls, avoids expanding busy or truncated caller lists, caps the total
function count and substitutes stubs for oversized functions.

## Release tools

- `just check-imports` checks the plugin's DLL imports against the list in
  `justfile`.
- `just sync-versions` updates version text from Cargo manifests.
  `just check-versions` checks it without writing. Both require a changelog
  entry and matching Steam build references.
- `just dist` builds the plugin, verifies the zip and writes `SHA256SUMS`.
  `just verify-dist` runs `dist --verify` to check an existing zip and its
  checksum without replacing either file. It checks the five root entries,
  their order, headers, modes and timestamps, then compares each decompressed
  file with the built DLL or its source. If you set `DIST_EPOCH` when
  packaging, use the same value when verifying.
- The release workflow uses `release-notes` for the tagged changelog entry
  and `nexus-target` for the upload settings in `crates/tools/nexus-targets.json`.
