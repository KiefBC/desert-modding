# Vendored dependencies

The root `[patch.crates-io]` entry selects our copy of
[hudhook 0.9.2](https://github.com/veeenu/hudhook) for `desert-overlay`.
The fork handles DX12 swap-chain replacement, display scaling, HDR and
the experimental menu. MinHook sources and licenses live under `hudhook/`.

Before updating the dependency, review the
[fork changes](hudhook/DESERT-CHANGES.md). Keep the fork's separate Cargo
workspace and test both menu builds. Check startup, resizing, HDR and
input in game. A startup failure during swap-chain replacement can appear
as `E_ACCESSDENIED` in `ReShade.log`.
