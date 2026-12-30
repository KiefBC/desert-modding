// NOTE: see this for ManuallyDrop instances https://github.com/microsoft/windows-rs/issues/2386

use std::ffi::c_void;
use std::mem::{offset_of, ManuallyDrop};
use std::{mem, ptr, slice};

use desert_render::{Frame, Vertex};
use windows::core::{s, w, Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::output;
use crate::renderer::RenderEngine;
use crate::util::{self, Fence};
use crate::RenderContext;

struct FrameContext {
    command_allocator: ID3D12CommandAllocator,
    fence_value: u64,
    vertex_buffer: Buffer<Vertex>,
    index_buffer: Buffer<u16>,
}

const NUM_FRAMES: usize = 3;
const COMMAND_ALLOCATOR_NAMES: [&str; NUM_FRAMES] =
    ["hudhook Frame Allocator 0", "hudhook Frame Allocator 1", "hudhook Frame Allocator 2"];

impl FrameContext {
    fn new(device: &ID3D12Device, name: &str, node_mask: u32) -> Result<Self> {
        let command_allocator: ID3D12CommandAllocator =
            unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }?;
        unsafe {
            command_allocator.SetName(&windows::core::HSTRING::from(name))?;
        }
        Ok(FrameContext {
            command_allocator,
            fence_value: 0,
            vertex_buffer: Buffer::new(device, 5000, node_mask)?,
            index_buffer: Buffer::new(device, 10000, node_mask)?,
        })
    }
}

pub struct D3D12RenderEngine {
    device: ID3D12Device,

    command_queue: ID3D12CommandQueue,
    command_list: ID3D12GraphicsCommandList,

    #[allow(unused)]
    rtv_heap: ID3D12DescriptorHeap,
    rtv_heap_start: D3D12_CPU_DESCRIPTOR_HANDLE,
    rtv_format: DXGI_FORMAT,
    atlas: AtlasTexture,

    root_signature: ID3D12RootSignature,
    pipeline_state: ID3D12PipelineState,

    projection_buffer: [[f32; 4]; 4],
    node_mask: u32,

    fence: Fence,
    frame_contexts: Vec<FrameContext>,
    frame_index: usize,
}

impl D3D12RenderEngine {
    pub fn rtv_format_for_swap_chain(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
        match format {
            DXGI_FORMAT_UNKNOWN
            | DXGI_FORMAT_R32G32B32A32_TYPELESS
            | DXGI_FORMAT_R32G32B32_TYPELESS
            | DXGI_FORMAT_R16G16B16A16_TYPELESS
            | DXGI_FORMAT_R32G32_TYPELESS
            | DXGI_FORMAT_R32G8X24_TYPELESS
            | DXGI_FORMAT_R10G10B10A2_TYPELESS
            | DXGI_FORMAT_R8G8B8A8_TYPELESS
            | DXGI_FORMAT_R16G16_TYPELESS
            | DXGI_FORMAT_R32_TYPELESS
            | DXGI_FORMAT_R24G8_TYPELESS
            | DXGI_FORMAT_R8G8_TYPELESS
            | DXGI_FORMAT_R16_TYPELESS
            | DXGI_FORMAT_R8_TYPELESS
            | DXGI_FORMAT_BC1_TYPELESS
            | DXGI_FORMAT_BC2_TYPELESS
            | DXGI_FORMAT_BC3_TYPELESS
            | DXGI_FORMAT_BC4_TYPELESS
            | DXGI_FORMAT_BC5_TYPELESS
            | DXGI_FORMAT_B8G8R8A8_TYPELESS
            | DXGI_FORMAT_B8G8R8X8_TYPELESS
            | DXGI_FORMAT_BC6H_TYPELESS
            | DXGI_FORMAT_BC7_TYPELESS => None,
            DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Some(DXGI_FORMAT_B8G8R8A8_UNORM),
            _ => Some(format),
        }
    }

    pub fn new(
        command_queue: &ID3D12CommandQueue,
        rtv_format: DXGI_FORMAT,
    ) -> Result<Self> {
        let device: ID3D12Device = util::try_out_ptr(|v| unsafe { command_queue.GetDevice(v) })?;
        let node_mask = unsafe { command_queue.GetDesc() }.NodeMask;
        let command_queue = command_queue.clone();

        let mut frame_contexts = Vec::with_capacity(NUM_FRAMES);
        for name in &COMMAND_ALLOCATOR_NAMES {
            frame_contexts.push(FrameContext::new(&device, name, node_mask)?);
        }

        let command_list: ID3D12GraphicsCommandList = unsafe {
            device.CreateCommandList(
                node_mask,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &frame_contexts[0].command_allocator,
                None,
            )
        }?;
        unsafe {
            command_list.Close()?;
            command_list.SetName(w!("hudhook Render Engine Command List"))?;
        }

        let (rtv_heap, atlas) = unsafe { create_heaps(&device, node_mask) }?;
        let rtv_heap_start = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };

        let (root_signature, pipeline_state) =
            unsafe { create_shader_program(&device, rtv_format, node_mask) }?;

        let fence = Fence::new(&device)?;

        Ok(Self {
            device,
            command_queue,
            command_list,
            rtv_heap,
            rtv_heap_start,
            rtv_format,
            atlas,
            root_signature,
            pipeline_state,
            projection_buffer: Default::default(),
            node_mask,
            fence,
            frame_contexts,
            frame_index: 0,
        })
    }
}

impl RenderContext for D3D12RenderEngine {
    fn load_atlas(&mut self, data: &[u8], width: u32, height: u32) -> Result<()> {
        // Only one atlas can be bound in a single Desert UI draw. Validate
        // the exact RGBA byte count before either upload path reads the slice.
        let valid = 1..=D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION;
        if !valid.contains(&width)
            || !valid.contains(&height)
            || data.len() != width as usize * height as usize * 4
        {
            return Err(E_INVALIDARG.into());
        }
        if self.atlas.resource.is_some() {
            return Err(E_UNEXPECTED.into());
        }
        // SAFETY: the dimensions above bound the row pitch and total upload
        // size to 1 GiB. No draw can reference the new descriptor yet.
        unsafe { self.atlas.upload(data, width, height) }
    }
}

impl RenderEngine for D3D12RenderEngine {
    type RenderTarget = ID3D12Resource;

    fn render(&mut self, frame: &Frame, render_target: Self::RenderTarget) -> Result<()> {
        if self.atlas.resource.is_none() {
            return Err(E_FAIL.into());
        }
        unsafe {
            let fc = &self.frame_contexts[self.frame_index];

            if fc.fence_value != 0 {
                self.fence.wait_for_value(fc.fence_value)?;
            }

            fc.command_allocator.Reset()?;
            self.command_list.Reset(&fc.command_allocator, None)?;

            self.device.CreateRenderTargetView(
                &render_target,
                Some(&D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: self.rtv_format,
                    ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                }),
                self.rtv_heap_start,
            );

            let present_to_rtv_barriers = [util::create_barrier(
                &render_target,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            )];

            let rtv_to_present_barriers = [util::create_barrier(
                &render_target,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COMMON,
            )];

            self.command_list.ResourceBarrier(&present_to_rtv_barriers);
            self.command_list.OMSetRenderTargets(1, Some(&self.rtv_heap_start), false, None);
            self.command_list.SetDescriptorHeaps(&[Some(self.atlas.srv_heap.clone())]);

            self.render_frame(frame)?;

            self.command_list.ResourceBarrier(&rtv_to_present_barriers);
            self.command_list.Close()?;
            self.command_queue.ExecuteCommandLists(&[Some(self.command_list.cast()?)]);

            let new_fence_value = self.fence.incr() + 1;
            self.command_queue.Signal(self.fence.fence(), new_fence_value)?;
            self.frame_contexts[self.frame_index].fence_value = new_fence_value;

            self.frame_index = (self.frame_index + 1) % self.frame_contexts.len();

            present_to_rtv_barriers.into_iter().for_each(util::drop_barrier);
            rtv_to_present_barriers.into_iter().for_each(util::drop_barrier);
        }

        Ok(())
    }

    fn wait_idle(&mut self) -> Result<()> {
        for fc in &mut self.frame_contexts {
            if fc.fence_value != 0 {
                self.fence.wait_for_value(fc.fence_value)?;
                fc.fence_value = 0;
            }
        }

        Ok(())
    }
}

impl Drop for D3D12RenderEngine {
    fn drop(&mut self) {
        for fc in &self.frame_contexts {
            if fc.fence_value != 0 {
                let _ = self.fence.wait_for_value(fc.fence_value);
            }
        }
    }
}

impl D3D12RenderEngine {
    // All Desert UI geometry has already been clipped on the CPU. One atlas
    // is uploaded per device, so the entire menu takes one draw.
    unsafe fn render_frame(&mut self, frame: &Frame) -> Result<()> {
        let [w, h] = frame.size;
        let fc = &mut self.frame_contexts[self.frame_index];
        fc.vertex_buffer.clear();
        fc.index_buffer.clear();
        fc.vertex_buffer.extend(frame.vertices().iter().copied());
        fc.index_buffer.extend(frame.indices().iter().copied());
        fc.vertex_buffer.upload(&self.device, self.node_mask)?;
        fc.index_buffer.upload(&self.device, self.node_mask)?;
        self.projection_buffer = [
            [2.0 / w, 0., 0., 0.], [0., -2.0 / h, 0., 0.],
            [0., 0., 0.5, 0.], [-1., 1., 0.5, 1.],
        ];
        self.setup_render_state(frame);
        self.command_list.SetGraphicsRootDescriptorTable(
            1,
            self.atlas.srv_heap.GetGPUDescriptorHandleForHeapStart(),
        );
        self.command_list.RSSetScissorRects(&[RECT {
            left: 0, top: 0, right: w as i32, bottom: h as i32,
        }]);
        self.command_list.DrawIndexedInstanced(frame.indices().len() as u32, 1, 0, 0, 0);
        Ok(())
    }

    unsafe fn setup_render_state(&self, frame: &Frame) {
        let [width, height] = frame.size;
        let fc = &self.frame_contexts[self.frame_index];

        self.command_list.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: 0f32,
            TopLeftY: 0f32,
            Width: width,
            Height: height,
            MinDepth: 0f32,
            MaxDepth: 1f32,
        }]);

        self.command_list.IASetVertexBuffers(
            0,
            Some(&[D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: fc.vertex_buffer.resource.GetGPUVirtualAddress(),
                SizeInBytes: (fc.vertex_buffer.data.len() * mem::size_of::<Vertex>()) as _,
                StrideInBytes: mem::size_of::<Vertex>() as _,
            }]),
        );

        self.command_list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
            BufferLocation: fc.index_buffer.resource.GetGPUVirtualAddress(),
            SizeInBytes: (fc.index_buffer.data.len() * mem::size_of::<u16>()) as _,
            Format: DXGI_FORMAT_R16_UINT,
        }));
        self.command_list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        self.command_list.SetPipelineState(&self.pipeline_state);
        self.command_list.SetGraphicsRootSignature(&self.root_signature);
        self.command_list.SetGraphicsRoot32BitConstants(
            0,
            16,
            self.projection_buffer.as_ptr() as *const c_void,
            0,
        );
        // Read fresh every frame: the game can change the swap chain's colour
        // space, and the host its paper white, between any two of them.
        let output_buffer: [u32; 2] =
            [output::shader_mode(), output::paper_white_nits().to_bits()];
        self.command_list.SetGraphicsRoot32BitConstants(
            2,
            2,
            output_buffer.as_ptr() as *const c_void,
            0,
        );
        self.command_list.OMSetBlendFactor(Some(&[0f32; 4]));
    }
}

unsafe fn create_heaps(
    device: &ID3D12Device,
    node_mask: u32,
) -> Result<(ID3D12DescriptorHeap, AtlasTexture)> {
    let rtv_heap: ID3D12DescriptorHeap =
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
            NodeMask: node_mask,
        })?;

    let srv_heap: ID3D12DescriptorHeap =
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: node_mask,
        })?;

    let atlas = AtlasTexture::new(device, srv_heap, node_mask)?;

    Ok((rtv_heap, atlas))
}

unsafe fn create_shader_program(
    device: &ID3D12Device,
    rtv_format: DXGI_FORMAT,
    node_mask: u32,
) -> Result<(ID3D12RootSignature, ID3D12PipelineState)> {
    let parameters = [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                    Num32BitValues: 16,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX,
        },
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: &D3D12_DESCRIPTOR_RANGE {
                        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                        NumDescriptors: 1,
                        BaseShaderRegister: 0,
                        RegisterSpace: 0,
                        OffsetInDescriptorsFromTableStart: 0,
                    },
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
        },
        // Output colour space. Two 32-bit constants at b1, pixel-visible: the
        // conversion `mode` and the `paper_white` level it scales to. Root
        // constants rather than a constant buffer so the values can change per
        // frame with no allocation and no upload.
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 1,
                    RegisterSpace: 0,
                    Num32BitValues: 2,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
        },
    ];

    let root_signature_desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 3,
        pParameters: parameters.as_ptr(),
        NumStaticSamplers: 1,
        pStaticSamplers: &D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            MipLODBias: 0f32,
            MaxAnisotropy: 0,
            ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS,
            BorderColor: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
            MinLOD: 0f32,
            MaxLOD: 0f32,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
        },
        Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT
            | D3D12_ROOT_SIGNATURE_FLAG_DENY_HULL_SHADER_ROOT_ACCESS
            | D3D12_ROOT_SIGNATURE_FLAG_DENY_DOMAIN_SHADER_ROOT_ACCESS
            | D3D12_ROOT_SIGNATURE_FLAG_DENY_GEOMETRY_SHADER_ROOT_ACCESS,
    };

    let blob: ID3DBlob = util::try_out_err_blob(|v, err_blob| {
        D3D12SerializeRootSignature(
            &root_signature_desc,
            D3D_ROOT_SIGNATURE_VERSION_1_0,
            v,
            Some(err_blob),
        )
    })
    .map_err(util::print_error_blob("Serializing root signature"))?;

    let root_signature: ID3D12RootSignature = device.CreateRootSignature(
        node_mask,
        slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()),
    )?;

    const VS: &str = r#"
    cbuffer vertexBuffer : register(b0) {
      float4x4 ProjectionMatrix;
    };

    struct VS_INPUT {
      float2 pos: POSITION;
      float4 col: COLOR0;
      float2 uv: TEXCOORD0;
    };

    struct PS_INPUT {
      float4 pos: SV_POSITION;
      float4 col: COLOR0;
      float2 uv: TEXCOORD0;
    };

    PS_INPUT main(VS_INPUT input) {
      PS_INPUT output;
      output.pos = mul( ProjectionMatrix, float4(input.pos.xy, 0.f, 1.f));
      output.col = input.col;
      output.uv = input.uv;
      return output;
    }"#;

    // Desert UI supplies sRGB-encoded, non-linear colours, which is what an SDR
    // swap chain wants and what an HDR one does not: written unchanged into an
    // HDR10 (PQ) or scRGB back buffer they come out blown out and
    // oversaturated. `mode` 0 is the passthrough hudhook has always done, so
    // nothing changes for an SDR swap chain. Alpha is never touched, and the
    // blend stays in output space, which is what ReShade's own overlay does.
    const PS: &str = r#"
    struct PS_INPUT {
      float4 pos: SV_POSITION;
      float4 col: COLOR0;
      float2 uv: TEXCOORD0;
    };

    cbuffer outputBuffer : register(b1) {
      uint mode;
      float paper_white;
    };

    SamplerState sampler0: register(s0);
    Texture2D texture0: register(t0);

    static const uint MODE_SDR = 0;
    static const uint MODE_HDR10 = 1;
    static const uint MODE_SCRGB = 2;

    // SMPTE ST 2084 inverse EOTF.
    static const float PQ_M1 = 0.1593017578125;
    static const float PQ_M2 = 78.84375;
    static const float PQ_C1 = 0.8359375;
    static const float PQ_C2 = 18.8515625;
    static const float PQ_C3 = 18.6875;

    float srgb_to_linear_channel(float c) {
      return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
    }

    float3 srgb_to_linear(float3 c) {
      return float3(
        srgb_to_linear_channel(c.r),
        srgb_to_linear_channel(c.g),
        srgb_to_linear_channel(c.b));
    }

    float pq_channel(float y) {
      float ym = pow(saturate(y), PQ_M1);
      return pow((PQ_C1 + PQ_C2 * ym) / (1.0 + PQ_C3 * ym), PQ_M2);
    }

    float4 main(PS_INPUT input): SV_Target {
      float4 out_col = input.col * texture0.Sample(sampler0, input.uv);

      if (mode == MODE_SCRGB) {
        // Linear BT.709, 1.0 = 80 nits.
        out_col.rgb = srgb_to_linear(out_col.rgb) * (paper_white / 80.0);
        return out_col;
      }

      if (mode == MODE_HDR10) {
        float3 lin = srgb_to_linear(out_col.rgb);
        float3 bt2020 = float3(
          dot(lin, float3(0.6274, 0.3293, 0.0433)),
          dot(lin, float3(0.0691, 0.9195, 0.0114)),
          dot(lin, float3(0.0164, 0.0880, 0.8956)));
        float3 y = bt2020 * (paper_white / 10000.0);
        out_col.rgb = float3(pq_channel(y.r), pq_channel(y.g), pq_channel(y.b));
        return out_col;
      }

      return out_col;
    }"#;

    let vtx_shader: ID3DBlob = util::try_out_err_blob(|v, err_blob| unsafe {
        D3DCompile(
            VS.as_ptr() as _,
            VS.len(),
            None,
            None,
            None::<&ID3DInclude>,
            s!("main\0"),
            s!("vs_5_0\0"),
            0,
            0,
            v,
            Some(err_blob),
        )
    })
    .map_err(util::print_error_blob("Compiling vertex shader"))?;

    let pix_shader = util::try_out_err_blob(|v, err_blob| unsafe {
        D3DCompile(
            PS.as_ptr() as _,
            PS.len(),
            None,
            None,
            None::<&ID3DInclude>,
            s!("main\0"),
            s!("ps_5_0\0"),
            0,
            0,
            v,
            Some(err_blob),
        )
    })
    .map_err(util::print_error_blob("Compiling pixel shader"))?;

    let input_elements = [
        D3D12_INPUT_ELEMENT_DESC {
            SemanticName: s!("POSITION"),
            SemanticIndex: 0,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            InputSlot: 0,
            AlignedByteOffset: offset_of!(Vertex, pos) as u32,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        },
        D3D12_INPUT_ELEMENT_DESC {
            SemanticName: s!("TEXCOORD"),
            SemanticIndex: 0,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            InputSlot: 0,
            AlignedByteOffset: offset_of!(Vertex, uv) as u32,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        },
        D3D12_INPUT_ELEMENT_DESC {
            SemanticName: s!("COLOR"),
            SemanticIndex: 0,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            InputSlot: 0,
            AlignedByteOffset: offset_of!(Vertex, col) as u32,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        },
    ];

    let pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root_signature.clone())),
        NodeMask: node_mask,
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        SampleMask: u32::MAX,
        NumRenderTargets: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_PIPELINE_STATE_FLAG_NONE,
        RTVFormats: [
            rtv_format,
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
        ],
        DSVFormat: DXGI_FORMAT_D32_FLOAT,
        VS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: unsafe { vtx_shader.GetBufferPointer() },
            BytecodeLength: unsafe { vtx_shader.GetBufferSize() },
        },
        PS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: unsafe { pix_shader.GetBufferPointer() },
            BytecodeLength: unsafe { pix_shader.GetBufferSize() },
        },
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: input_elements.as_ptr(),
            NumElements: 3,
        },
        BlendState: D3D12_BLEND_DESC {
            AlphaToCoverageEnable: false.into(),
            IndependentBlendEnable: false.into(),
            RenderTarget: [
                D3D12_RENDER_TARGET_BLEND_DESC {
                    BlendEnable: true.into(),
                    LogicOpEnable: false.into(),
                    SrcBlend: D3D12_BLEND_SRC_ALPHA,
                    DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                    BlendOp: D3D12_BLEND_OP_ADD,
                    SrcBlendAlpha: D3D12_BLEND_ONE,
                    DestBlendAlpha: D3D12_BLEND_ZERO,
                    BlendOpAlpha: D3D12_BLEND_OP_ADD,
                    LogicOp: Default::default(),
                    RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as _,
                },
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
            ],
        },
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            FrontCounterClockwise: false.into(),
            DepthBias: D3D12_DEFAULT_DEPTH_BIAS,
            DepthBiasClamp: D3D12_DEFAULT_DEPTH_BIAS_CLAMP,
            SlopeScaledDepthBias: D3D12_DEFAULT_SLOPE_SCALED_DEPTH_BIAS,
            DepthClipEnable: true.into(),
            MultisampleEnable: false.into(),
            AntialiasedLineEnable: false.into(),
            ForcedSampleCount: 0,
            ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF,
        },
        ..Default::default()
    };

    let pipeline_state = unsafe { device.CreateGraphicsPipelineState(&pso_desc)? };
    let _ = ManuallyDrop::into_inner(pso_desc.pRootSignature);

    Ok((root_signature, pipeline_state))
}

struct Buffer<T: Sized> {
    resource: ID3D12Resource,
    resource_capacity: usize,
    data: Vec<T>,
}

impl<T> Buffer<T> {
    fn new(device: &ID3D12Device, resource_capacity: usize, node_mask: u32) -> Result<Self> {
        let resource = Self::create_resource(device, resource_capacity, node_mask)?;
        let data = Vec::with_capacity(resource_capacity);

        Ok(Self { resource, resource_capacity, data })
    }

    fn create_resource(
        device: &ID3D12Device,
        resource_capacity: usize,
        node_mask: u32,
    ) -> Result<ID3D12Resource> {
        util::try_out_ptr(|v| unsafe {
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_UPLOAD,
                    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
                    MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
                    CreationNodeMask: node_mask,
                    VisibleNodeMask: node_mask,
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Alignment: 0,
                    Width: (resource_capacity * mem::size_of::<T>()) as u64,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_UNKNOWN,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: D3D12_RESOURCE_FLAG_NONE,
                },
                D3D12_RESOURCE_STATE_GENERIC_READ,
                None,
                v,
            )
        })
    }

    fn clear(&mut self) {
        self.data.clear();
    }

    fn extend<I: IntoIterator<Item = T>>(&mut self, it: I) {
        self.data.extend(it)
    }

    fn upload(&mut self, device: &ID3D12Device, node_mask: u32) -> Result<()> {
        let capacity = self.data.capacity();
        if capacity > self.resource_capacity {
            drop(mem::replace(
                &mut self.resource,
                Self::create_resource(device, capacity, node_mask)?,
            ));
            self.resource_capacity = capacity;
        }

        unsafe {
            let mut resource_ptr = ptr::null_mut();
            self.resource.Map(0, None, Some(&mut resource_ptr))?;
            ptr::copy_nonoverlapping(self.data.as_ptr(), resource_ptr as *mut T, self.data.len());
            self.resource.Unmap(0, None);
        }

        Ok(())
    }
}

// Each pipeline owns exactly one shader-visible descriptor. Keep its texture
// alive through all submitted frames and drop it with the device resources.
struct AtlasTexture {
    device: ID3D12Device,
    srv_heap: ID3D12DescriptorHeap,
    resource: Option<ID3D12Resource>,
    command_queue: ID3D12CommandQueue,
    command_allocator: ID3D12CommandAllocator,
    command_list: ID3D12GraphicsCommandList,
    fence: Fence,
    node_mask: u32,
}

impl AtlasTexture {
    fn new(device: &ID3D12Device, srv_heap: ID3D12DescriptorHeap, node_mask: u32) -> Result<Self> {
        let command_queue = unsafe {
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                Priority: 0,
                Flags: D3D12_COMMAND_QUEUE_FLAG_NONE,
                NodeMask: node_mask,
            })
        }?;

        let command_allocator: ID3D12CommandAllocator =
            unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }?;

        let command_list: ID3D12GraphicsCommandList = unsafe {
            device.CreateCommandList(
                node_mask,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &command_allocator,
                None,
            )
        }?;

        unsafe {
            command_list.Close()?;
            command_allocator.SetName(w!("hudhook Render Engine Command Allocator"))?;
            command_list.SetName(w!("hudhook Render Engine Command List"))?;
        }

        let fence = Fence::new(device)?;

        Ok(Self {
            device: device.clone(),
            srv_heap,
            resource: None,
            command_queue,
            command_allocator,
            command_list,
            fence,
            node_mask,
        })
    }

    unsafe fn upload(&mut self, data: &[u8], width: u32, height: u32) -> Result<()> {
        let texture: ID3D12Resource = util::try_out_ptr(|v| unsafe {
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
                    MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
                    CreationNodeMask: self.node_mask,
                    VisibleNodeMask: self.node_mask,
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Alignment: 0,
                    Width: width as _,
                    Height: height as _,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                    Flags: D3D12_RESOURCE_FLAG_NONE,
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                v,
            )
        })?;

        self.device.CreateShaderResourceView(
            &texture,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MostDetailedMip: 0,
                        MipLevels: 1,
                        PlaneSlice: Default::default(),
                        ResourceMinLODClamp: Default::default(),
                    },
                },
            }),
            self.srv_heap.GetCPUDescriptorHandleForHeapStart(),
        );

        let upload_row_size = width * 4;
        let align = D3D12_TEXTURE_DATA_PITCH_ALIGNMENT;
        let upload_pitch = upload_row_size.div_ceil(align) * align; // 256 bytes aligned
        let upload_size = height * upload_pitch;

        let upload_buffer: ID3D12Resource = util::try_out_ptr(|v| unsafe {
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_UPLOAD,
                    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
                    MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
                    CreationNodeMask: self.node_mask,
                    VisibleNodeMask: self.node_mask,
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Alignment: 0,
                    Width: upload_size as _,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_UNKNOWN,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: D3D12_RESOURCE_FLAG_NONE,
                },
                D3D12_RESOURCE_STATE_GENERIC_READ,
                None,
                v,
            )
        })?;

        let mut upload_buffer_ptr = ptr::null_mut();
        upload_buffer.Map(0, None, Some(&mut upload_buffer_ptr))?;
        if upload_row_size == upload_pitch {
            ptr::copy_nonoverlapping(data.as_ptr(), upload_buffer_ptr as *mut u8, data.len());
        } else {
            for y in 0..height {
                let src = data.as_ptr().add((y * upload_row_size) as usize);
                let dst = (upload_buffer_ptr as *mut u8).add((y * upload_pitch) as usize);
                ptr::copy_nonoverlapping(src, dst, upload_row_size as usize);
            }
        }
        upload_buffer.Unmap(0, None);

        self.command_allocator.Reset()?;
        self.command_list.Reset(&self.command_allocator, None)?;

        let dst_location = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(texture.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };

        let src_location = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(upload_buffer)),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        Width: width,
                        Height: height,
                        Depth: 1,
                        RowPitch: upload_pitch,
                    },
                },
            },
        };

        self.command_list.CopyTextureRegion(&dst_location, 0, 0, 0, &src_location, None);
        let barriers = [util::create_barrier(
            &texture,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        )];

        self.command_list.ResourceBarrier(&barriers);
        self.command_list.Close()?;
        self.command_queue.ExecuteCommandLists(&[Some(self.command_list.cast()?)]);
        let fence_value = self.fence.incr() + 1;
        self.command_queue.Signal(self.fence.fence(), fence_value)?;
        self.fence.wait_for_value(fence_value)?;

        barriers.into_iter().for_each(util::drop_barrier);

        // The fence has completed. Release the copy locations' references,
        // keeping only the shader resource for the lifetime of this pipeline.
        drop(ManuallyDrop::into_inner(src_location.pResource));
        drop(ManuallyDrop::into_inner(dst_location.pResource));
        self.resource = Some(texture);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtv_format_for_swap_chain_accepts_typed_render_target_formats() {
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_R8G8B8A8_UNORM),
            Some(DXGI_FORMAT_R8G8B8A8_UNORM)
        );
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_B8G8R8A8_UNORM),
            Some(DXGI_FORMAT_B8G8R8A8_UNORM)
        );
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_R10G10B10A2_UNORM),
            Some(DXGI_FORMAT_R10G10B10A2_UNORM)
        );
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_R16G16B16A16_FLOAT),
            Some(DXGI_FORMAT_R16G16B16A16_FLOAT)
        );
    }

    #[test]
    fn rtv_format_for_swap_chain_normalizes_srgb_formats() {
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB),
            Some(DXGI_FORMAT_R8G8B8A8_UNORM)
        );
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_B8G8R8A8_UNORM_SRGB),
            Some(DXGI_FORMAT_B8G8R8A8_UNORM)
        );
    }

    #[test]
    fn rtv_format_for_swap_chain_rejects_unknown_and_typeless_formats() {
        assert_eq!(D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_UNKNOWN), None);
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_R8G8B8A8_TYPELESS),
            None
        );
        assert_eq!(
            D3D12RenderEngine::rtv_format_for_swap_chain(DXGI_FORMAT_R10G10B10A2_TYPELESS),
            None
        );
    }
}

#[cfg(test)]
#[path = "warp_test.rs"]
mod warp_test;
