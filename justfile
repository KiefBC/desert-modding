# Crimson Desert mods - task runner. `just` (or `just --list`) shows the recipes.
#
# Every recipe works from inside `nix develop` and from a plain shell: outside
# the dev shell each cargo command is re-run through `nix develop --command`,
# so `just build` is enough either way.

set shell := ["bash", "-euo", "pipefail", "-c"]

export NIX_CONFIG := "experimental-features = nix-command flakes"

# Empty inside the dev shell, the nix wrapper outside it.
nix := if env("IN_NIX_SHELL", "") == "" { "nix develop --command" } else { "" }

# Where the game lives; override with CD_BIN64=/path/to/bin64.
bin64 := env("CD_BIN64", "/mnt/f/SteamLibrary/steamapps/common/Crimson Desert/bin64")

built := "target/x86_64-pc-windows-gnu/release"
native := "x86_64-unknown-linux-gnu"

tools_bin := "crates/tools/target/" + native + "/release"

# Every DLL DesertTooling.asi is allowed to import. All of these ship WITH
# Windows, so an .asi that imports only these loads in bin64 with nothing
# installed beside it. The list exists because desert-overlay links imgui,
# which is C++: by default the mingw `cc` crate links libstdc++-6.dll, which
# bin64 does not have, and the plugin would fail to load with an unhelpful
# error. Everything is linked into the one plugin now, so every entry below is
# an import of DesertTooling.asi. See the [env] block in .cargo/config.toml for
# how libstdc++ is avoided; `just check-imports` is what proves it stayed
# avoided.
#
#   kernel32 msvcrt ntdll bcryptprimitives userenv ws2_32
#                                  Rust's own std
#   api-ms-win-core-synch-l1-2-0   std's futex/condvar shims
#   user32                         GetAsyncKeyState, the window procedure
#   advapi32                       std's fallback entropy source on old builds
#   d3d12 dxgi d3dcompiler_47      hudhook's DX12 renderer, from the overlay
#   oleaut32 combase rpcrt4 api-ms-win-core-winrt-error-l1-1-0
#                                  COM, reached through the `windows` crate
#                                  that hudhook uses
allowed_imports := "advapi32 api-ms-win-core-synch-l1-2-0 api-ms-win-core-winrt-error-l1-1-0 bcryptprimitives combase d3d12 d3dcompiler_47 dxgi kernel32 msvcrt ntdll oleaut32 rpcrt4 user32 userenv ws2_32"

# List the recipes.
default:
    @just --list --unsorted

# Release build of the plugin (Windows x64). `just build desert-harvest` for one crate.
build crate="":
    {{nix}} cargo build --release {{ if crate == "" { "" } else { "-p " + crate } }}

# Cargo reads config from the working directory. Override the root Windows
# target for host tools even when using --manifest-path.

# Build the support tools in crates/tools/ (host binaries, their own workspace).
tools:
    CARGO_BUILD_TARGET={{native}} {{nix}} cargo build --release --manifest-path crates/tools/Cargo.toml

# Clippy and unit tests for the tools (host target only; nothing here ships).
tools-check:
    CARGO_BUILD_TARGET={{native}} {{nix}} cargo clippy --manifest-path crates/tools/Cargo.toml --all-targets -- -D warnings
    CARGO_BUILD_TARGET={{native}} {{nix}} cargo test --manifest-path crates/tools/Cargo.toml

# Run host tool tests that need local game files or a built plugin.
tools-check-game: tools
    CARGO_BUILD_TARGET={{native}} {{nix}} cargo test --manifest-path crates/tools/Cargo.toml -- --ignored

# Replay recorded pickups in a Windows test process. No game, install or save required.
replay:
    # Fail if a renamed or missing test would make Cargo report zero tests.
    {{nix}} cargo test --locked --target x86_64-pc-windows-gnu -p desert-harvest --lib -- --ignored --exact looter::autogather::replay::gameplay --nocapture | grep -F 'test result: ok. 1 passed;'

# All plugin tests plus read-only checks against the installed exe and extracted tables.
verify: test test-game

# Unit tests on both targets: native Linux, then the Windows binaries via WSL interop.
test: test-native test-win

# Unit tests, native Linux target (the pure-logic modules).
test-native:
    {{nix}} cargo test --target {{native}}

# Unit tests built for Windows and run through WSL interop.
test-win: replay
    {{nix}} cargo test

# Check the game files and compare the generated item lists and Trust roster.
verify-fixtures:
    {{nix}} cargo run --quiet --locked --release --manifest-path crates/tools/Cargo.toml --target {{native}} --bin verify-fixtures
    {{nix}} cargo run --quiet --locked --release --manifest-path crates/tools/Cargo.toml --target {{native}} --bin gen-quest-items -- --check --tables "${CD_TABLES:-analysis/tables}"
    {{nix}} cargo run --quiet --locked --release --manifest-path crates/tools/Cargo.toml --target {{native}} --bin gen-species -- --item-limits --check --tables "${CD_TABLES:-analysis/tables}"
    {{nix}} cargo run --quiet --locked --release --manifest-path crates/tools/Cargo.toml --target {{native}} --bin gen-trust -- --check

# Check the installed executable and extracted tables against the plugin.
test-game: verify-fixtures
    CD_REQUIRE_TABLES=1 {{nix}} cargo test --release --target {{native}} --no-fail-fast -p desert-core -p desert-harvest -p desert-dispatch -- --ignored --nocapture

# Clippy on both targets; any warning fails.
clippy:
    {{nix}} cargo clippy --release --all-targets -- -D warnings
    {{nix}} cargo clippy --release -p desert-tooling --no-default-features --all-targets -- -D warnings
    {{nix}} cargo clippy --release --all-targets --target {{native}} -- -D warnings

# Check the plugin and host tools lockfiles against the RustSec advisory database.
audit:
    {{nix}} cargo audit
    {{nix}} cargo audit --file crates/tools/Cargo.lock

# Everything a commit should pass: clippy, tests, audit, doc versions, imports.
ci: clippy test tools-check audit check-versions check-imports

# Fail if a built plugin imports a DLL that is not part of Windows. Part of `just ci`.
check-imports: build tools
    {{tools_bin}}/check-imports {{allowed_imports}}

# Update README and version references from the Cargo manifests.
sync-versions: tools
    {{tools_bin}}/sync-versions

# Check document versions, the changelog and the Steam build.
check-versions: tools
    {{tools_bin}}/sync-versions --check

# Build the handbook in target/book. Include research when present.
docs:
    {{nix}} mdbook build docs

# Serve the book with live reload on http://127.0.0.1:3000.
docs-serve:
    {{nix}} mdbook serve docs -n 127.0.0.1 -p 3000

# Rasterise assets/logo.svg into crates/desert-overlay/src/logo.rgba (the menu's header logo).
logo: tools
    {{tools_bin}}/logo-to-rgba

# Re-check every byte signature against the game exe (each must hit once).
sigscan: tools
    {{tools_bin}}/sigscan

# Check a game update. Start with `just retarget report`.
retarget *args: tools
    {{tools_bin}}/retarget {{args}}

# Extract static-info tables to analysis/tables or --out DIR.
[positional-arguments]
extract-tables *args: tools
    {{tools_bin}}/paz extract-tables "$@"

# Export local evidence from GhidraMCP. Use --force to refresh existing files.
evidence *flags: tools
    {{tools_bin}}/evidence {{flags}}

# dist runs Cargo for Windows, so it still needs the dev shell's mingw linker.
# Build and validate the ASI release zip and SHA256SUMS. The plugin name is optional.
dist package="desert-tooling": tools
    {{nix}} {{tools_bin}}/dist {{quote(package)}}

# Check an existing zip and SHA256SUMS against the built DLL and sources.
verify-dist: tools
    {{tools_bin}}/dist --verify

# Copy the built plugin into the game's bin64 as DesertTooling.asi. Refuses while the game runs.
install: build
    @if command -v tasklist.exe >/dev/null && tasklist.exe /FI "IMAGENAME eq CrimsonDesert.exe" 2>/dev/null | grep -q CrimsonDesert.exe; then \
        echo "install: CrimsonDesert.exe is running; close the game first" >&2; exit 1; fi
    @test -d "{{bin64}}" || { echo "install: {{bin64}} not found (set CD_BIN64)" >&2; exit 1; }
    cp "{{built}}/desert_tooling.dll" "{{bin64}}/DesertTooling.asi"
    @echo "installed into {{bin64}}"
    @for stale in DesertLooter DesertGatherer DesertOverlay; do \
        test -e "{{bin64}}/$stale.asi" || continue; \
        echo "install: WARNING {{bin64}}/$stale.asi is still there; delete it (two copies of a hook is a crash)" >&2; \
     done

# Follow DesertTooling.log from the game folder.
log:
    tail -n 40 -F "{{bin64}}/DesertTooling.log"

# Show the learned yields cache (the auto-loot half's node -> item table, written beside the log).
yields:
    @shopt -s nullglob; \
     files=("{{bin64}}"/Desert*.yields); \
     test "${#files[@]}" -gt 0 || { echo "yields: no Desert*.yields in {{bin64}} yet" >&2; exit 1; }; \
     for f in "${files[@]}"; do echo "== $(basename "$f")"; cat "$f"; done

# Remove build output and dist/.
clean:
    {{nix}} cargo clean
    {{nix}} cargo clean --manifest-path crates/tools/Cargo.toml
    rm -rf dist

# Generate the creature and body classifications from game tables.
[positional-arguments]
gen-species *args: tools
    {{tools_bin}}/gen-species "$@"

# Generate the auto-loot item catalogue or compare it with --check.
[positional-arguments]
gen-item-limits *args: tools
    {{tools_bin}}/gen-species --item-limits "$@"

# Generate the container labels for F11 surveys.
[positional-arguments]
gen-containers *args: tools
    {{tools_bin}}/gen-containers "$@"

# Generate mission reward keys and exclusive pouch and breakable rows.
[positional-arguments]
gen-dropsets *args: tools
    {{tools_bin}}/gen-dropsets "$@"

# Generate quest item keys and ground item stack limits, or compare with --check.
[positional-arguments]
gen-quest-items *args: tools
    {{tools_bin}}/gen-quest-items "$@"

# Interactive Linux preview, or pass a PNG path and optional zero-based page.
[positional-arguments]
preview *args:
    {{nix}} cargo run --release -p desert-preview --target {{native}} -- "$@"

# Build the experimental ImGui-free plugin separately from the normal release.
desert-ui:
    {{nix}} cargo build --release -p desert-tooling --no-default-features --target-dir target/desert-ui
    cp target/desert-ui/x86_64-pc-windows-gnu/release/desert_tooling.dll target/desert-ui/DesertTooling.asi
    cp crates/desert-ui/fonts/*-OFL.txt LICENSE target/desert-ui/
    cp vendor/hudhook/LICENSE target/desert-ui/hudhook-LICENSE

# Test the preview, Windows overlay and DX12 software rendering.
test-desert-ui:
    {{nix}} cargo test --locked -p desert-preview -p desert-render --target {{native}}
    {{nix}} cargo test --locked -p desert-overlay -p hudhook --no-default-features --lib
