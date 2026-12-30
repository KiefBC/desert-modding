# Overlay

The released plugin uses Dear ImGui. Both frontends read the same
settings schemas, save to the same INI and use the
[hudhook fork](../repo/vendor/hudhook/DESERT-CHANGES.md) for DX12.

## Startup and settings

`desert_overlay::start` reads `[Overlay]` once at startup. With `Enabled=0`
it returns before installing graphics hooks. Otherwise it sets up tracing,
applies the DX12 hooks and installs cursor hooks. The menu then runs on
the game's render thread. A failed graphics setup is logged and leaves
the other subsystems running.

- `ui.rs` draws the ImGui menu. Each field's schema selects its tab,
  control and help text. Theme changes apply live.
- `store.rs` tracks one model per INI section. It polls for outside edits
  once a second and defers reloads while a local change is pending.
  Slider writes are limited to one per 250 ms during a drag.
- `rewrite.rs` updates keys within the correct section and preserves
  comments and unknown settings. The shared writer uses a temporary
  file and rename. Harvest and Dispatch read the updated file independently.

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

Run `just check-imports` after changing the ImGui build. The C++ flags in
`.cargo/config.toml` keep the plugin independent of MinGW runtime DLLs.

## Item Limits

The two menus share the picker and editor in `desert-overlay/src/item_limits.rs`.
Opening the page requests bag counts from the Harvest worker, including
when automatic gathering is off. Applying or removing a rule saves
`DesertTooling.limits` through `desert-core/src/limits.rs`. The preview
keeps its own rules in memory.

## Desert UI (experimental)

Run these from the workspace root.

| Command | Result |
| --- | --- |
| `just preview` | Linux X11 window with the three subsystem schemas and in-memory stores |
| `just preview target/menu.png 1` | Headless PNG of Dispatch. Page numbers start at zero and follow the sidebar. |
| `just preview target/nearby-npcs.png 2` | Nearby NPCs with interactive sample data in memory |
| `just preview target/item-limits.png 3` | Item Limits with sample bag counts and saved rules |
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
it for a test. Restoring the original plugin leaves saved Trust changes
in place. The recipe itself leaves the game directory alone.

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
an offscreen target after cycling the frame allocators. Windows CI runs it on
PRs, `main` and release tags through the workspace's locked DX12-only
`hudhook` feature set, and `just test-desert-ui` runs it locally. For further
in-game checks, verify startup and swapchain replacement with
ReShade, HDR brightness, alignment at 125% display scaling, cursor capture
during play and in menus, alt-tab, resolution changes, and INI reload after
closing a slider drag. Check that gameplay input resumes when the menu closes.
