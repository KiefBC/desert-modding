# Vendored dependencies

`desert-overlay` depends directly on our DX12 fork of
[hudhook 0.9.2](https://github.com/veeenu/hudhook). It handles
swap-chain replacement, display scaling, HDR and Desert UI rendering.
MinHook sources and licenses live under `hudhook/`.

Before updating the dependency, review the
[fork changes](hudhook/DESERT-CHANGES.md). Keep the fork's separate Cargo
workspace and run `just test-desert-ui`. Check startup, resizing, HDR and
input in game. A startup failure during swap-chain replacement can appear
as `E_ACCESSDENIED` in `ReShade.log`.
