# Changes against hudhook 0.9.2

The root Cargo manifest selects this fork for the DX12 menu. Preserve the
following behavior when updating [hudhook](https://github.com/veeenu/hudhook).

## Swap-chain lifetime

Crimson Desert can resize and replace its swap chain during startup. A
reference to the old chain can make DXGI reject the replacement for the
same window with `E_ACCESSDENIED`. Check `src/hooks/dx12.rs` first if the
game exits during startup with ReShade.

1. `insert_swap_chain` replaces stale state and discards the old queue.
2. `holds_swap_chain` identifies initialization states that retain the chain.
3. `same_swap_chain` compares COM identities. Failed queries count as different.
4. `release_swap_chain_references` checks the pipeline, active context and
   initialization state before attempting a reset.
5. Resize and source-size callbacks try to wait for the pipeline to idle,
   then release references before forwarding the call.
6. Both factory creation hooks attempt the same release before DXGI
   validates the window.

## Thread safety

- `PIPELINE_ACCESS.try_lock()` protects the pipeline and render loop.
  A busy callback skips overlay work. Avoid waiting for a lock held by
  another callback during a DXGI call.
- Record `PRESENT_TID` every frame. Present can move to another thread.
  Once a present thread is known, a different thread skips the early
  reset. DXGI still receives the original call. The next frame validates
  the active context, device, command queue, format and buffer count.
- A skipped reset logs at debug level and a normal reset at info level.
  Failed DXGI calls log the HRESULT at error level and return it unchanged.
  Test a resolution change during play as well as startup.

## Display scaling and HDR

`src/renderer/pipeline.rs` keeps ImGui's framebuffer scale at 1.0.
The overlay scales fonts and spacing itself. Applying Windows scaling
again clips the menu.

The DX12 hook records successful `SetColorSpace1` calls by numeric
swap-chain identity and format. Holding a COM reference here would prevent
replacement. If the identity or format changes, discard the record.
The default is scRGB for a 16-bit float back buffer and SDR otherwise.

`src/output.rs` combines detection with the user's override. The shader
in `src/renderer/backend/dx12.rs` handles SDR, HDR10 and scRGB. The
default HDR paper white is 203 nits. Check menu brightness and clipping
with HDR and Windows display scaling enabled.

## Error handling and input

DX12 now returns setup failures through the builder and application result.
A failed hook batch removes its own inactive targets. Activation failures
attempt to disable the batch while keeping any in-flight trampolines alive.
The other backends implement the updated constructor signature.

Window input passes UTF-16 units to ImGui and clears the pending surrogate
on focus loss. Failed window registration, subclassing, missing COM outputs
and missing diagnostic blobs propagate as errors. The shader error logger
borrows COM-owned memory. The DXGI logger checks the copied message range.

## Desert UI backend

The optional `imgui` feature selects the original UI path. The workspace
enables it through `legacy-imgui` by default. A DX12-only build without
that feature uses `DesertRenderLoop` and the workspace's `desert-render`
geometry. The builder retains its original hook names. Other graphics
backends require the ImGui feature.

The window subclass and queue are shared. In Desert UI builds the present
thread forwards scalar window messages to the host, passes the back-buffer
size to the frame callback and updates message capture after the callback.
The first texture on each new device is the only atlas. A failed upload
aborts pipeline setup before installing the subclass. CPU-clipped vertex
and index buffers go through the existing allocator ring and HDR shader
with one scissor and one draw. Empty frames skip command submission.

The backend test in `src/renderer/backend/warp_test.rs` uses a software
D3D12 device and pixel readback. Run it with `just test-desert-ui` from the
workspace root on WSL with Windows interop. The test creates no game hooks.
