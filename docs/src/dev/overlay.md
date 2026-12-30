# Overlay

Desert UI is the only in-game menu. The plugin and Linux preview share
the menu layout, controls and draw commands. The Windows host uses the
[hudhook fork](../repo/vendor/hudhook/DESERT-CHANGES.md) for DX12.

## Startup and settings

`desert_overlay::start` reads `[Overlay]` once at startup. With `Enabled=0`
it returns before installing graphics hooks. Otherwise it sets up tracing,
applies the DX12 hooks and installs cursor hooks. The menu then runs on
the game's render thread. A failed graphics setup is logged and leaves
the other subsystems running.

- `native.rs` handles Windows input and device setup. `menu.rs` uses the
  settings schemas to choose each field's page, control and help text.
  The accent colour updates live.
- `store.rs` tracks one model per INI section. It polls for outside edits
  once a second and defers reloads while a local change is pending.
  Slider writes are limited to one per 250 ms during a drag.
- `rewrite.rs` updates keys within the correct section and preserves
  comments and unknown settings. The shared writer uses a temporary
  file and rename. Harvest and Dispatch read the updated file independently.

## Nearby NPCs

`desert-overlay/src/trust.rs` holds one pending draft.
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

## Item Limits

`desert-overlay/src/item_limits.rs` implements the picker and editor.
Opening the page requests bag counts from the Harvest worker, including
when automatic gathering is off. Applying or removing a rule saves
`DesertTooling.limits` through `desert-core/src/limits.rs`. The preview
keeps its own rules in memory.

## Preview and build

Run these from the workspace root.

| Command | Result |
| --- | --- |
| `just preview` | Linux X11 window with the three subsystem schemas and in-memory stores |
| `just preview target/menu.png 1` | Headless PNG of Dispatch. Page numbers start at zero and follow the sidebar. |
| `just preview target/nearby-npcs.png 2` | Nearby NPCs with interactive sample data in memory |
| `just preview target/item-limits.png 3` | Item Limits with sample bag counts and saved rules |
| `just desert-ui` | Copy the normal release DLL to `target/desert-ui/DesertTooling.asi` with its notices |
| `just test-desert-ui` | Linux interaction and geometry tests, Windows overlay tests, and a DX12 readback test. Requires Windows interop. |

Drag the title bar or its six-dot grip to move the menu. The panel stays
on-screen and remembers its position while the game runs. It starts centred
on the next launch. Use the sidebar or Tab to change pages. Scroll with the wheel or drag the
scrollbar. Hover over a setting for help. Click a number to type a value
and press Enter to apply it. Click a binding to choose from the supported
key names. Escape dismisses an editor or closes the menu. Insert still
opens the menu in game unless you have rebound it.

`just build`, `just install`, `just desert-ui` and `just dist` all use
the same release DLL. Only `just install` changes the game directory.
Run `just check-imports` after changing the renderer and `just dist` to
verify the package, including the notices for both fonts and the libraries.

### Rendering and testing

`desert-ui` rasterises the embedded Karla and Cormorant Garamond faces,
icons and scenery into one RGBA atlas on the startup thread. The font
sources are [Karla](https://github.com/google/fonts/tree/main/ofl/karla)
and [Cormorant Garamond](https://github.com/google/fonts/tree/main/ofl/cormorantgaramond).
Both OFL notices live with the fonts in `crates/desert-ui/fonts`.
Every theme uses these faces. Old `Font=` paths remain in the INI and
are ignored. `Scale` and `FontSize` scale the entire panel up to the
available screen size.

`desert-overlay/src/menu.rs` lays out the schema, handles interactions and
marks edited stores dirty. `desert-render` clips textured quads and emits a
single indexed batch. The Linux preview draws that batch in software. The
Windows frontend uploads the atlas on each pipeline creation and draws the
batch through the vendored DX12 renderer. The existing frame fences,
swapchain reset path and colour conversion remain in use. A hidden menu
submits no draw.

The WARP test creates a Windows software device and reads pixels back from
an offscreen target after cycling the frame allocators. Windows CI runs it on
PRs, `main` and release tags with the same DX12 backend as the plugin.
`just test-desert-ui` runs it locally. For further
in-game checks, verify startup and swapchain replacement with
ReShade, HDR brightness, alignment at 125% display scaling, cursor capture
during play and in menus, alt-tab, resolution changes, and INI reload after
closing a slider drag. Check that gameplay input resumes when the menu closes.
