//! Exercise the actual shader, upload, frame fences and draw without a game or
//! desktop window. The Windows software adapter also works on GPU-less hosts.
use super::*;
use desert_render::Rect;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIAdapter, IDXGIFactory4, DXGI_CREATE_FACTORY_FLAGS,
};

#[test]
fn desert_ui_warp_round_trip() -> Result<()> {
    // Exercise both a padded row and the aligned size of the game's atlas.
    // Recreate the device in between to catch stale descriptor state.
    check_atlas(2, 2)?;
    check_atlas(2048, 1024)
}

fn check_atlas(width: u32, height: u32) -> Result<()> {
    // SAFETY: COM objects are owned through completion. The 64x64 RGBA image
    // has a 256-byte row pitch. We wait for the copy before mapping it.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter()?;
        let device: ID3D12Device =
            util::try_out_ptr(|v| D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, v))?;
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
        let format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let mut engine = D3D12RenderEngine::new(&queue, format)?;
        let target: ID3D12Resource = util::try_out_ptr(|out| {
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: 64,
                    Height: 64,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COMMON,
                None,
                out,
            )
        })?;
        // A rejected upload leaves the pipeline ready for a valid one.
        assert_eq!(engine.load_atlas(&[], 0, 0).unwrap_err().code(), E_INVALIDARG);
        assert_eq!(engine.load_atlas(&[], u32::MAX, 2).unwrap_err().code(), E_INVALIDARG);
        assert_eq!(engine.load_atlas(&[255; 15], 2, 2).unwrap_err().code(), E_INVALIDARG);
        assert_eq!(engine.load_atlas(&[255; 17], 2, 2).unwrap_err().code(), E_INVALIDARG);
        let pixels = vec![255; (width * height * 4) as usize];
        engine.load_atlas(&pixels, width, height)?;
        assert_eq!(engine.load_atlas(&[0; 16], 2, 2).unwrap_err().code(), E_UNEXPECTED);
        let mut frame = Frame::default();
        frame.begin([64., 64.]);
        let full = Rect(0., 0., 64., 64.);
        let uv = Rect(0.5, 0.5, 0., 0.);
        frame.quad(full, uv, [8, 16, 32, 255], full);
        frame.quad(full, uv, [210, 180, 100, 255], Rect(0., 0., 32., 32.));
        for _ in 0..=NUM_FRAMES {
            engine.render(&frame, target.clone())?;
        }
        engine.wait_idle()?;
        let readback: ID3D12Resource = util::try_out_ptr(|out| {
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 64 * 256,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                out,
            )
        })?;
        let mut dst = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(readback.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: format,
                        Width: 64,
                        Height: 64,
                        Depth: 1,
                        RowPitch: 256,
                    },
                },
            },
        };
        let mut src = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(target)),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let alloc: ID3D12CommandAllocator =
            device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)?;
        list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        list.Close()?;
        queue.ExecuteCommandLists(&[Some(list.cast()?)]);
        let value = engine.fence.incr() + 1;
        queue.Signal(engine.fence.fence(), value)?;
        engine.fence.wait_for_value(value)?;
        ManuallyDrop::drop(&mut dst.pResource);
        ManuallyDrop::drop(&mut src.pResource);
        let mut ptr = ptr::null_mut();
        readback.Map(0, None, Some(&mut ptr))?;
        let data = slice::from_raw_parts(ptr.cast::<u8>(), 64 * 256);
        let inside = data[0..4].to_vec();
        let outside = data[32 * 256..32 * 256 + 4].to_vec();
        readback.Unmap(0, None);
        assert_eq!(&inside[..3], &[210, 180, 100]);
        assert_eq!(&outside[..3], &[8, 16, 32]);
    }
    Ok(())
}
