# Overlay

The menu uses Dear ImGui and the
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

Run `just check-imports` after changing the ImGui build. The C++ flags in
`.cargo/config.toml` keep the plugin independent of MinGW runtime DLLs.
