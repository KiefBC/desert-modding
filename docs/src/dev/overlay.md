# Overlay internals

Sources: `crates/desert-overlay/src/lib.rs`, `ui.rs`, `rewrite.rs`, `store.rs`, `crates/desert-core/src/schema.rs`, `crates/desert-tooling/src/lib.rs`, root `Cargo.toml`, `.cargo/config.toml`, `CLAUDE.md` (How Desert Overlay works). Evidence: `docs/reference-overlay.md`.

Read `docs/reference-overlay.md` before touching `crates/desert-overlay/src/ui.rs` or `vendor/hudhook`: it records the swapchain, DPI, HDR, font and input traps that each cost a launch to find, and how to verify a change in game.

## Start-up

hudhook, vendored under `vendor/hudhook` as a `[patch.crates-io]` (the changes are in [hudhook fork changes](../repo/vendor/hudhook/DESERT-CHANGES.md)), hooks DX12 `Present`, `ResizeBuffers` and `ExecuteCommandLists` through a throwaway device of its own and drives a Dear ImGui render loop inside the game's present. `desert-tooling` calls `desert_overlay::start(hmodule, sections)` on its own thread with the module handle and every subsystem's `schema::Section`. `start` reads `[Overlay]`, returns early with no graphics hook under `Enabled=0`, installs the tracing bridge, applies the hooks, then installs the cursor hooks, and **returns**: from then on the menu runs on the game's render thread. A failed apply is logged and never ejects the DLL.

## The menu is the schemas

Each subsystem declares its settings once, as `schema()` in its own `config.rs`, naming the `[Section]` it owns in `DesertTooling.ini`. **That is the one place a menu setting is added**; nothing in `desert-overlay` changes. Sections are sorted by `(order, title)`.

The menu is a tab bar: one tab per section that has a field of its own (Harvest, Dispatch; every `[Overlay]` key sits on a shared tab), then Nearby NPCs and the shared Settings and Debug tabs. A tab's label is drawn dimmed while that subsystem's `Enabled` is off. The widget comes from the field's `Kind`: `Bool` checkbox, `Int` input or slider, `Float` slider, `Choice` combo, `Key` combo over `desert_core::ini::key_names()`. One `Store<DynModel>` sits behind each section.

## Nearby NPCs

Both frontends use `desert-overlay/src/trust.rs` for one pending draft.
The menu requests snapshots through `desert-core/src/trust.rs`. Only an
open tab or outstanding request keeps the Harvest scan active. The worker
matches nearby live actors to the generated character list, reads the
player’s Trust map and passes plain rows back to the render thread.
The game-thread sweep rechecks the selected actor and old score before
queueing one signed change. A matching score read back from the game
confirms the request. Check `[trust]` in the log for requests and results.
With Harvest debug logging enabled, the worker logs the first list when
scanning starts, then new arrivals and score changes. Look for the name,
character key, entity ID, distance and score when checking a pet or mount.

## Writing the ini

For settings the overlay edits `DesertTooling.ini` and each subsystem picks the change up on its own once-a-second poll. Writes go through `rewrite::write_atomically` (`DesertTooling.ini.tmp` beside the target, then rename) and touch only the lines whose key the overlay owns inside the right `[Section]`, so comments, order and unshown keys survive. The hazard is same-named keys under different headers (`Enabled`, `Debug`, `DryRun`); `rewrite`'s tests cover it, and `ini::lines_in_section` is the reading side of the same problem. `store.rs` re-reads only when the file's mtime moved.

Nothing on the overlay side checks that a schema agrees with its subsystem's parser; each subsystem's own `config::parse`-against-`schema()` test does. The same sections seed the file: `desert-tooling` calls `schema::create_ini_if_missing_all` before any subsystem reads it, opening with `create_new`, so an existing ini is never rewritten.

## Keeping libstdc++ out

imgui is C++, and the mingw `cc` crate would link `libstdc++-6.dll`, which `bin64` does not have. The `[env]` block in `.cargo/config.toml` (`CXXSTDLIB=""`, `CXXFLAGS_x86_64_pc_windows_gnu=-fno-threadsafe-statics`) keeps the C++ runtime out; `just check-imports`, part of `just ci` and of CI, proves it stayed out.

## Desert UI (experimental)

Run these from the workspace root.

| Command | Result |
| --- | --- |
| `just preview` | Linux X11 window with the three subsystem schemas and in-memory stores |
| `just preview target/menu.png 1` | Headless PNG of Dispatch. Page numbers start at zero and follow the sidebar. |
| `just preview target/nearby-npcs.png 2` | Nearby NPCs with interactive sample data in memory |
| `just desert-ui` | Separate Windows build in `target/desert-ui/DesertTooling.asi`, with license files alongside it |
| `just test-desert-ui` | Linux interaction and geometry tests, Windows overlay tests, and a DX12 readback test. Requires Windows interop. |

Drag the title bar or its six-dot grip to move the menu. The panel stays
on-screen and remembers its position while the game runs. It starts centred
on the next launch. Use the sidebar or Tab to change pages. Scroll with the wheel or drag the
scrollbar. Hover over a setting for help. Click a number to type a value
and press Enter to apply it. Click a binding to choose from the supported
key names. Escape dismisses an editor or closes the menu. Insert still
opens the menu in game unless you have rebound it.

The default `legacy-imgui` feature keeps the released frontend selected.
The experimental recipe builds only `desert-tooling` with
`--no-default-features` in a separate target directory. Both plugins use the
same INI and must never be loaded together. With the game closed, keep a
backup of the installed plugin outside the game directory before replacing
it for a test. Restoring the original plugin leaves saved Trust changes in place. The recipe itself leaves the
game directory alone.

### Rendering and testing

`desert-ui` rasterises the embedded Karla and Cormorant Garamond faces,
icons and scenery into one RGBA atlas on the startup thread. The font
sources are [Karla](https://github.com/google/fonts/tree/main/ofl/karla)
and [Cormorant Garamond](https://github.com/google/fonts/tree/main/ofl/cormorantgaramond).
Both OFL notices live with the fonts in `crates/desert-ui/fonts`.
The custom menu uses these faces for every theme. Theme selects an accent
colour. The Windows font path applies only to the legacy frontend. Scale
and FontSize scale the entire panel up to the available screen size.

`desert-overlay/src/menu.rs` lays out the schema, handles interactions and
marks edited stores dirty. `desert-render` clips textured quads and emits a
single indexed batch. The Linux preview draws that batch in software. The
Windows frontend uploads the atlas on each pipeline creation and draws the
batch through the vendored DX12 renderer. The existing frame fences,
swapchain reset path and colour conversion remain in use. A hidden menu
submits no draw.

The WARP test creates a Windows software device and reads pixels back from
an offscreen target after cycling the frame allocators. For further in-game checks,
verify startup and swapchain replacement with
ReShade, HDR brightness, alignment at 125% display scaling, cursor capture
during play and in menus, alt-tab, resolution changes, and INI reload after
closing a slider drag. Check that gameplay input resumes when the menu closes.
