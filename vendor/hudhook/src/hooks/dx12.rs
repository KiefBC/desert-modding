//! Hooks for DirectX 12.

use std::ffi::c_void;
use std::fmt::{self, Display};
use std::mem;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

#[cfg(feature = "imgui")]
use imgui::Context;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use tracing::{debug, error, info, trace, warn};
use windows::core::{Error, IUnknown, Interface, Result, BOOL, HRESULT};
use windows::Win32::Foundation::{HWND, LUID};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{
    D3D12CreateDevice, ID3D12CommandList, ID3D12CommandQueue, ID3D12Device, ID3D12Resource,
    D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC, D3D12_COMMAND_QUEUE_FLAG_NONE,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_TYPE, DXGI_FORMAT, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_DESC, DXGI_MODE_SCALING_UNSPECIFIED,
    DXGI_MODE_SCANLINE_ORDER_UNSPECIFIED, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIFactory, IDXGIFactory2, IDXGIOutput, IDXGISwapChain, IDXGISwapChain1,
    IDXGISwapChain2, IDXGISwapChain3, DXGI_CREATE_FACTORY_FLAGS, DXGI_ERROR_DEVICE_REMOVED,
    DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT_PARAMETERS, DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH, DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;

use super::DummyHwnd;
use crate::mh::MhHook;
use crate::output;
use crate::renderer::{D3D12RenderEngine, Pipeline};
use crate::{perform_eject, util, Hooks, ImguiRenderLoop, EJECT_REQUESTED, HOOK_EJECTION_BARRIER};

type DXGISwapChainPresentType =
    unsafe extern "system" fn(this: IDXGISwapChain, sync_interval: u32, flags: u32) -> HRESULT;

type DXGISwapChainPresent1Type = unsafe extern "system" fn(
    this: IDXGISwapChain1,
    sync_interval: u32,
    present_flags: u32,
    present_parameters: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT;

type DXGISwapChainResizeBuffersType = unsafe extern "system" fn(
    this: IDXGISwapChain,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    flags: u32,
) -> HRESULT;

type DXGISwapChainSetSourceSizeType =
    unsafe extern "system" fn(this: IDXGISwapChain2, width: u32, height: u32) -> HRESULT;

type DXGISwapChainSetColorSpace1Type = unsafe extern "system" fn(
    this: IDXGISwapChain3,
    color_space: DXGI_COLOR_SPACE_TYPE,
) -> HRESULT;

type DXGISwapChainResizeBuffers1Type = unsafe extern "system" fn(
    this: IDXGISwapChain3,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    flags: u32,
    creation_node_mask: *const u32,
    present_queue: *const Option<IUnknown>,
) -> HRESULT;

type DXGIFactoryCreateSwapChainType = unsafe extern "system" fn(
    this: IDXGIFactory,
    device: IUnknown,
    desc: *const DXGI_SWAP_CHAIN_DESC,
    swap_chain: *mut Option<IDXGISwapChain>,
) -> HRESULT;

type DXGIFactoryCreateSwapChainForHwndType = unsafe extern "system" fn(
    this: IDXGIFactory2,
    device: IUnknown,
    hwnd: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    fullscreen_desc: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    restrict_to_output: Option<IDXGIOutput>,
    swap_chain: *mut Option<IDXGISwapChain1>,
) -> HRESULT;

type D3D12CommandQueueExecuteCommandListsType = unsafe extern "system" fn(
    this: ID3D12CommandQueue,
    num_command_lists: u32,
    command_lists: *mut ID3D12CommandList,
);

struct Trampolines {
    dxgi_swap_chain_present: DXGISwapChainPresentType,
    dxgi_swap_chain_present1: DXGISwapChainPresent1Type,
    dxgi_swap_chain_resize_buffers: DXGISwapChainResizeBuffersType,
    dxgi_swap_chain_set_source_size: DXGISwapChainSetSourceSizeType,
    dxgi_swap_chain_set_color_space1: DXGISwapChainSetColorSpace1Type,
    dxgi_swap_chain_resize_buffers1: DXGISwapChainResizeBuffers1Type,
    dxgi_factory_create_swap_chain: DXGIFactoryCreateSwapChainType,
    dxgi_factory_create_swap_chain_for_hwnd: DXGIFactoryCreateSwapChainForHwndType,
    d3d12_command_queue_execute_command_lists: D3D12CommandQueueExecuteCommandListsType,
}

static mut TRAMPOLINES: OnceLock<Trampolines> = OnceLock::new();

enum InitializationContext {
    Empty,
    WithSwapChain(IDXGISwapChain3),
    Complete(IDXGISwapChain3, ID3D12CommandQueue),
    Done,
}

impl InitializationContext {
    // Transition to a state where the swap chain is set. Ignore other mutations,
    // except a swap chain whose identity differs from the stored one: that one
    // replaces it. Keeping the old `IDXGISwapChain3` around would keep a swap
    // chain alive that the game has already replaced, and DXGI refuses to
    // create a new swap chain for an HWND that still has a live one.
    fn insert_swap_chain(&mut self, swap_chain: &IDXGISwapChain3) {
        *self = match mem::replace(self, InitializationContext::Empty) {
            InitializationContext::Empty => {
                InitializationContext::WithSwapChain(swap_chain.clone())
            },
            InitializationContext::WithSwapChain(stored) => {
                if same_swap_chain(&stored, swap_chain) {
                    InitializationContext::WithSwapChain(stored)
                } else {
                    debug!("Replacing stale captured swap chain {stored:?} with {swap_chain:?}");
                    InitializationContext::WithSwapChain(swap_chain.clone())
                }
            },
            InitializationContext::Complete(stored, command_queue) => {
                if same_swap_chain(&stored, swap_chain) {
                    InitializationContext::Complete(stored, command_queue)
                } else {
                    // The command queue was captured for the old swap chain, so
                    // it is dropped with it; the queue for the new one comes
                    // back through ExecuteCommandLists or swap-chain creation.
                    debug!("Replacing stale captured swap chain {stored:?} with {swap_chain:?}");
                    InitializationContext::WithSwapChain(swap_chain.clone())
                }
            },
            s => s,
        }
    }

    // Whether a strong reference to a swap chain is currently held.
    fn holds_swap_chain(&self) -> bool {
        matches!(
            self,
            InitializationContext::WithSwapChain(_) | InitializationContext::Complete(..)
        )
    }

    // Transition to a complete state with a command queue that was provided by
    // a DXGI factory/present-queue API and therefore does not need private
    // swap-chain layout probing.
    fn set_complete(&mut self, swap_chain: &IDXGISwapChain3, command_queue: &ID3D12CommandQueue) {
        if matches!(self, InitializationContext::Done) {
            return;
        }

        trace!(
            "Found command queue from swap chain creation path {swap_chain:?} at {command_queue:?}"
        );
        *self = InitializationContext::Complete(swap_chain.clone(), command_queue.clone());
    }

    // Transition to a complete state if the swap chain is set and the command queue
    // is associated with it.
    fn insert_command_queue(&mut self, command_queue: &ID3D12CommandQueue) {
        *self = match mem::replace(self, InitializationContext::Empty) {
            InitializationContext::WithSwapChain(swap_chain) => {
                if unsafe { Self::check_command_queue(&swap_chain, command_queue) } {
                    trace!(
                        "Found command queue matching swap chain {swap_chain:?} at \
                         {command_queue:?}"
                    );
                    InitializationContext::Complete(swap_chain, command_queue.clone())
                } else {
                    InitializationContext::WithSwapChain(swap_chain)
                }
            },
            s => s,
        }
    }

    // Retrieve the values if the context is complete.
    fn get(&self) -> Option<(IDXGISwapChain3, ID3D12CommandQueue)> {
        if let InitializationContext::Complete(swap_chain, command_queue) = self {
            Some((swap_chain.clone(), command_queue.clone()))
        } else {
            None
        }
    }

    // Mark the context as done so no further operations are executed on it.
    fn done(&mut self) {
        if let InitializationContext::Complete(..) = self {
            *self = InitializationContext::Done;
        }
    }

    unsafe fn check_command_queue(
        swap_chain: &IDXGISwapChain3,
        command_queue: &ID3D12CommandQueue,
    ) -> bool {
        let swap_chain_ptr = swap_chain.as_raw() as *mut *mut c_void;
        let readable_ptrs = util::readable_region(swap_chain_ptr, 512);

        match readable_ptrs.iter().position(|&ptr| std::ptr::eq(ptr, command_queue.as_raw())) {
            Some(idx) => {
                debug!(
                    "Found command queue pointer in swap chain struct at offset +0x{:x}",
                    idx * mem::size_of::<usize>(),
                );
                true
            },
            None => {
                warn!(
                    "Couldn't find command queue pointer in swap chain struct ({} out of 512 \
                     pointers were readable)",
                    readable_ptrs.len()
                );
                false
            },
        }
    }
}

/// Wraps the initialization state machine with a Mutex and tracks completion
/// via an internal AtomicBool so callers can skip the lock on the hot path.
struct InitState {
    inner: Mutex<InitializationContext>,
    done: AtomicBool,
}

impl InitState {
    const fn new() -> Self {
        Self { inner: Mutex::new(InitializationContext::Empty), done: AtomicBool::new(false) }
    }

    fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    fn lock(&self) -> parking_lot::MutexGuard<'_, InitializationContext> {
        self.inner.lock()
    }

    fn mark_done(&self) {
        self.inner.lock().done();
        self.done.store(true, Ordering::Release);
    }

    fn holds_swap_chain(&self) -> bool {
        self.inner.lock().holds_swap_chain()
    }

    fn reset(&self) {
        *self.inner.lock() = InitializationContext::Empty;
        self.done.store(false, Ordering::Release);
    }
}

static INIT_STATE: InitState = InitState::new();
static mut PIPELINE: OnceCell<Mutex<Pipeline<D3D12RenderEngine>>> = OnceCell::new();
static mut RENDER_LOOP: OnceCell<Box<dyn ImguiRenderLoop + Send + Sync>> = OnceCell::new();

// Serialize access to the cells themselves, including initialization and
// teardown. The inner pipeline mutex cannot protect a concurrent take().
// Never wait on another hook or hold this gate across a DXGI trampoline.
static PIPELINE_ACCESS: Mutex<()> = Mutex::new(());
// Thread affinity remains a separate restriction on reset.
static PRESENT_TID: AtomicU32 = AtomicU32::new(0);
static ACTIVE_CONTEXT: Mutex<Option<ActiveDx12Context>> = Mutex::new(None);
static COLOR_SPACE: Mutex<Option<ColorSpaceRecord>> = Mutex::new(None);

// The colour space `IDXGISwapChain3::SetColorSpace1` last set, together with
// the swap chain it was set on and the back buffer format it was set for.
//
// The swap chain is remembered by its `IUnknown` identity rather than by a
// reference: a strong reference here would bring back the very bug items 1 to 6
// of DESERT-CHANGES.md fix, since DXGI refuses to create a swap chain for an
// HWND whose previous one is still referenced. `same_swap_chain` compares two
// live references by exactly this identity; a record has only the identity
// left, so it compares that.
struct ColorSpaceRecord {
    swap_chain_identity: usize,
    format: DXGI_FORMAT,
    color_space: DXGI_COLOR_SPACE_TYPE,
}

#[derive(Clone)]
struct ActiveDx12Context {
    swap_chain_identity: usize,
    device_identity: usize,
    command_queue: ID3D12CommandQueue,
    command_queue_device_identity: usize,
    adapter_luid: LUID,
    rtv_format: DXGI_FORMAT,
    buffer_count: u32,
    hwnd: usize,
}

struct FmtLuid(LUID);

impl Display for FmtLuid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:08x}:{:08x}", self.0.HighPart, self.0.LowPart)
    }
}

fn identity_ptr(identity: &IUnknown) -> usize {
    identity.as_raw() as usize
}

// Two interface pointers name the same object iff their `IUnknown` identities
// match. A failed query is reported as "different" so the caller replaces what
// it holds rather than keeping something it can no longer identify.
fn same_swap_chain(lhs: &IDXGISwapChain3, rhs: &IDXGISwapChain3) -> bool {
    match (lhs.cast::<IUnknown>(), rhs.cast::<IUnknown>()) {
        (Ok(lhs), Ok(rhs)) => identity_ptr(&lhs) == identity_ptr(&rhs),
        _ => false,
    }
}

fn swap_chain_identity(swap_chain: &IDXGISwapChain3) -> Option<usize> {
    swap_chain.cast::<IUnknown>().ok().map(|identity| identity_ptr(&identity))
}

// Remember what a successful `SetColorSpace1` put the swap chain into, and
// publish it for the renderer. The format is recorded with it so that a resize
// to a different back buffer format drops back to DXGI's default, which is what
// the swap chain itself does.
fn record_color_space(swap_chain: &IDXGISwapChain3, color_space: DXGI_COLOR_SPACE_TYPE) {
    let Some(identity) = swap_chain_identity(swap_chain) else {
        warn!("Could not identify the swap chain SetColorSpace1 succeeded on; not recorded");
        return;
    };

    let format = match unsafe { swap_chain.GetDesc() } {
        Ok(desc) => desc.BufferDesc.Format,
        Err(e) => {
            warn!("Could not query the swap-chain format after SetColorSpace1: {e:?}");
            return;
        },
    };

    *COLOR_SPACE.lock() =
        Some(ColorSpaceRecord { swap_chain_identity: identity, format, color_space });
    output::set_detected_color_space(color_space);
}

// The colour space the swap chain is presenting in: what `SetColorSpace1` set
// for this very swap chain and this very format, or DXGI's default when there
// is no such record. DXGI's default is scRGB for an `R16G16B16A16_FLOAT` back
// buffer and sRGB for everything else, so a swap chain that was replaced, or
// resized to a new format, falls back to that on its own. A record that no
// longer matches is dropped rather than kept: an identity is a raw pointer, and
// a later allocation can be handed the same address.
fn effective_color_space(
    swap_chain: &IDXGISwapChain3,
    format: DXGI_FORMAT,
) -> DXGI_COLOR_SPACE_TYPE {
    let default =
        output::default_color_space_for_format(format == DXGI_FORMAT_R16G16B16A16_FLOAT);

    let Some(identity) = swap_chain_identity(swap_chain) else {
        return default;
    };

    let mut record = COLOR_SPACE.lock();
    match record.as_ref() {
        Some(recorded)
            if recorded.swap_chain_identity == identity && recorded.format == format =>
        {
            recorded.color_space
        },
        Some(_) => {
            *record = None;
            default
        },
        None => default,
    }
}

fn command_queue_from_unknown(device: &IUnknown) -> Option<ID3D12CommandQueue> {
    let Ok(command_queue) = device.cast::<ID3D12CommandQueue>() else {
        return None;
    };

    let desc = unsafe { command_queue.GetDesc() };
    if desc.Type == D3D12_COMMAND_LIST_TYPE_DIRECT {
        Some(command_queue)
    } else {
        None
    }
}

enum PresentQueueCapture {
    Missing,
    Valid(ID3D12CommandQueue),
    Invalid,
}

fn command_queue_from_present_queues(
    present_queue: *const Option<IUnknown>,
    creation_node_mask: *const u32,
    buffer_count: u32,
) -> PresentQueueCapture {
    if present_queue.is_null() {
        return PresentQueueCapture::Missing;
    }

    if buffer_count == 0 {
        warn!("ResizeBuffers1 supplied present queues but the queue count is unknown");
        return PresentQueueCapture::Invalid;
    }

    let present_queues =
        unsafe { std::slice::from_raw_parts(present_queue, buffer_count as usize) };
    let creation_node_masks = if creation_node_mask.is_null() {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts(creation_node_mask, buffer_count as usize) })
    };

    let Some(first_unknown) = present_queues.first().and_then(Option::as_ref) else {
        warn!("ResizeBuffers1 present queue array contains a null first queue");
        return PresentQueueCapture::Invalid;
    };
    let Some(first_queue) = command_queue_from_unknown(first_unknown) else {
        warn!("ResizeBuffers1 first present queue is not a direct D3D12 command queue");
        return PresentQueueCapture::Invalid;
    };
    let Ok(first_queue_identity) = first_queue.cast::<IUnknown>() else {
        warn!("ResizeBuffers1 first present queue identity query failed");
        return PresentQueueCapture::Invalid;
    };
    let first_queue_identity = identity_ptr(&first_queue_identity);
    let first_node_mask = creation_node_masks.and_then(|masks| masks.first().copied());

    for (idx, present_queue) in present_queues.iter().enumerate().skip(1) {
        let Some(present_queue) = present_queue.as_ref() else {
            warn!("ResizeBuffers1 present queue array contains a null queue at index {idx}");
            return PresentQueueCapture::Invalid;
        };
        let Some(command_queue) = command_queue_from_unknown(present_queue) else {
            warn!(
                "ResizeBuffers1 present queue at index {idx} is not a direct D3D12 command queue"
            );
            return PresentQueueCapture::Invalid;
        };
        let Ok(command_queue_identity) = command_queue.cast::<IUnknown>() else {
            warn!("ResizeBuffers1 present queue identity query failed at index {idx}");
            return PresentQueueCapture::Invalid;
        };
        if identity_ptr(&command_queue_identity) != first_queue_identity {
            warn!(
                "ResizeBuffers1 supplied multiple distinct present queues; skipping DX12 overlay \
                 reinitialization"
            );
            return PresentQueueCapture::Invalid;
        }

        if let (Some(masks), Some(first_node_mask)) = (creation_node_masks, first_node_mask) {
            if masks[idx] != first_node_mask {
                warn!(
                    "ResizeBuffers1 supplied different creation node masks; skipping DX12 overlay \
                     reinitialization"
                );
                return PresentQueueCapture::Invalid;
            }
        }
    }

    PresentQueueCapture::Valid(first_queue)
}

fn create_active_context(
    swap_chain: &IDXGISwapChain3,
    command_queue: &ID3D12CommandQueue,
    swap_chain_desc: &DXGI_SWAP_CHAIN_DESC,
    rtv_format: DXGI_FORMAT,
) -> Result<ActiveDx12Context> {
    let swap_chain_identity: IUnknown = swap_chain.cast()?;
    let device: ID3D12Device = unsafe { swap_chain.GetDevice()? };
    let device_identity: IUnknown = device.cast()?;
    let queue_device: ID3D12Device = util::try_out_ptr(|v| unsafe { command_queue.GetDevice(v) })?;
    let command_queue_device_identity: IUnknown = queue_device.cast()?;
    let adapter_luid = unsafe { device.GetAdapterLuid() };
    let hwnd = swap_chain_desc.OutputWindow.0 as usize;

    Ok(ActiveDx12Context {
        swap_chain_identity: identity_ptr(&swap_chain_identity),
        device_identity: identity_ptr(&device_identity),
        command_queue: command_queue.clone(),
        command_queue_device_identity: identity_ptr(&command_queue_device_identity),
        adapter_luid,
        rtv_format,
        buffer_count: swap_chain_desc.BufferCount,
        hwnd,
    })
}

// SAFETY: caller holds PIPELINE_ACCESS, with no outstanding borrow of PIPELINE.
unsafe fn reset_pipeline(reason: &str) {
    // Info, not warn: with ReShade in the chain the game resizes and recreates
    // its swapchain once at every launch, so this is routine there and only
    // worth a look when it repeats or is not followed by a new pipeline.
    info!("Resetting DX12 pipeline: {reason}");

    if let Some(pipeline) = PIPELINE.take() {
        let render_loop = pipeline.into_inner().take();
        if RENDER_LOOP.set(render_loop).is_err() {
            error!("Render loop cell was not empty while resetting DX12 pipeline");
        }
    }

    *ACTIVE_CONTEXT.lock() = None;
    INIT_STATE.reset();
}

// Whether hudhook currently holds anything that keeps a swap chain alive: the
// live pipeline, the active context, or a captured swap chain in the
// initialization state machine.
unsafe fn holds_swap_chain_references() -> bool {
    if PIPELINE.get().is_some() {
        return true;
    }
    if ACTIVE_CONTEXT.lock().is_some() {
        return true;
    }
    INIT_STATE.holds_swap_chain()
}

// Drop every reference hudhook holds before the game performs an operation DXGI
// validates against the swap chain's reference count: `ResizeBuffers`, and
// creating a second swap chain for a window that already has one (which fails
// with E_ACCESSDENIED while any reference is alive, ours included).
//
// It is a no-op when nothing is initialized. Everything is rebuilt on the next
// `Present` through the same path as at first start.
unsafe fn release_swap_chain_references(operation: &str) {
    let Some(_access) = PIPELINE_ACCESS.try_lock() else { return };
    let present = PRESENT_TID.load(Ordering::Relaxed);
    let current = GetCurrentThreadId();
    if present != 0 && present != current {
        // DXGI can still succeed. The caller logs any failure after the call.
        debug!(
            "Skipping DX12 pipeline reset before {operation} on thread {current} \
             because Present runs on thread {present}"
        );
        return;
    }

    if !holds_swap_chain_references() {
        return;
    }

    // The thread pair is logged on the way through, not only on refusal: a run
    // with no refusal in it is only evidence that the assumption holds if this
    // says the guard was in a position to refuse. `present == 0` means no frame
    // has been presented yet, so the comparison proved nothing and the reset was
    // safe for a different reason - which is a third outcome, not a pass.
    if present == 0 {
        debug!(
            "Releasing DX12 swap-chain references before {operation} on thread {current}; no \
             frame presented yet, so no pipeline reset can be racing"
        );
    } else {
        debug!(
            "Releasing DX12 swap-chain references before {operation} on thread {current}, which \
             is the Present thread"
        );
    }
    reset_pipeline(operation);
}

fn validate_pending_initialization_context(swap_chain: &IDXGISwapChain3) -> Result<bool> {
    if ACTIVE_CONTEXT.lock().is_some() {
        return Ok(true);
    }

    let Some((captured_swap_chain, _)) = ({ INIT_STATE.lock().get() }) else {
        return Ok(true);
    };

    let captured_identity: IUnknown = captured_swap_chain.cast()?;
    let current_identity: IUnknown = swap_chain.cast()?;
    if identity_ptr(&captured_identity) == identity_ptr(&current_identity) {
        return Ok(true);
    }

    warn!("DX12 pending initialization context belongs to a different swap chain; resetting");
    INIT_STATE.reset();
    INIT_STATE.lock().insert_swap_chain(swap_chain);
    Ok(false)
}

fn validate_active_context(swap_chain: &IDXGISwapChain3) -> Result<bool> {
    let Some(active) = ACTIVE_CONTEXT.lock().clone() else {
        return Ok(true);
    };

    let Ok(current_swap_chain_identity) = swap_chain.cast::<IUnknown>() else {
        unsafe { reset_pipeline("swap-chain identity query failed") };
        return Ok(false);
    };
    if identity_ptr(&current_swap_chain_identity) != active.swap_chain_identity {
        unsafe { reset_pipeline("swap-chain replacement") };
        return Ok(false);
    }

    let current_device: ID3D12Device = match unsafe { swap_chain.GetDevice() } {
        Ok(device) => device,
        Err(e) => {
            warn!("Could not query DX12 swap-chain device: {e:?}");
            unsafe { reset_pipeline("swap-chain device query failed") };
            return Ok(false);
        },
    };
    let Ok(current_device_identity) = current_device.cast::<IUnknown>() else {
        unsafe { reset_pipeline("swap-chain device identity query failed") };
        return Ok(false);
    };
    let current_device_identity_ptr = identity_ptr(&current_device_identity);
    if current_device_identity_ptr != active.device_identity {
        warn!(
            "DX12 swap-chain device changed; old adapter LUID {}, new adapter LUID {}",
            FmtLuid(active.adapter_luid),
            FmtLuid(unsafe { current_device.GetAdapterLuid() }),
        );
        unsafe { reset_pipeline("swap-chain device replacement") };
        return Ok(false);
    }

    let queue_device: ID3D12Device =
        match util::try_out_ptr(|v| unsafe { active.command_queue.GetDevice(v) }) {
            Ok(device) => device,
            Err(e) => {
                warn!("Could not query DX12 command queue device: {e:?}");
                unsafe { reset_pipeline("command queue device query failed") };
                return Ok(false);
            },
        };
    let Ok(queue_device_identity) = queue_device.cast::<IUnknown>() else {
        unsafe { reset_pipeline("command queue device identity query failed") };
        return Ok(false);
    };
    let queue_device_identity_ptr = identity_ptr(&queue_device_identity);
    if queue_device_identity_ptr != current_device_identity_ptr
        || queue_device_identity_ptr != active.command_queue_device_identity
    {
        warn!(
            "DX12 command queue device no longer matches swap-chain device; adapter LUID {}",
            FmtLuid(active.adapter_luid),
        );
        unsafe { reset_pipeline("command queue device mismatch") };
        return Ok(false);
    }

    let device_removed_reason = unsafe { current_device.GetDeviceRemovedReason() };
    if device_removed_reason.is_err() {
        warn!("DX12 device removed/reset: {device_removed_reason:?}");
        unsafe { reset_pipeline("device removed") };
        return Ok(false);
    }

    let swap_chain_desc = unsafe { swap_chain.GetDesc()? };
    let Some(current_rtv_format) =
        D3D12RenderEngine::rtv_format_for_swap_chain(swap_chain_desc.BufferDesc.Format)
    else {
        warn!(
            "DX12 swap-chain format {:?} is not supported by hudhook; skipping overlay",
            swap_chain_desc.BufferDesc.Format,
        );
        unsafe { reset_pipeline("unsupported swap-chain format") };
        return Ok(false);
    };
    if current_rtv_format != active.rtv_format || swap_chain_desc.BufferCount != active.buffer_count
    {
        let command_queue = active.command_queue.clone();
        unsafe {
            reset_pipeline("swap-chain format or buffer count changed");
            complete_initialization_from_queue(swap_chain, &command_queue);
        }
        return Ok(false);
    }

    Ok(true)
}

unsafe fn handle_present_result(where_: &str, result: HRESULT) {
    if result == DXGI_ERROR_DEVICE_REMOVED || result == DXGI_ERROR_DEVICE_RESET {
        let Some(_access) = PIPELINE_ACCESS.try_lock() else { return };
        reset_pipeline(where_);
    }
}

unsafe fn complete_initialization_from_queue(
    swap_chain: &IDXGISwapChain3,
    command_queue: &ID3D12CommandQueue,
) {
    INIT_STATE.lock().set_complete(swap_chain, command_queue);
}

unsafe fn handle_swap_chain_created(
    hwnd: HWND,
    device: &IUnknown,
    swap_chain: Option<IDXGISwapChain3>,
    result: HRESULT,
) {
    if result.is_err() {
        error!("DXGI swap-chain creation failed with {result:?} for {hwnd:?}");
        return;
    }

    let Some(swap_chain) = swap_chain else {
        return;
    };

    let Some(command_queue) = command_queue_from_unknown(device) else {
        return;
    };

    let Some(_access) = PIPELINE_ACCESS.try_lock() else { return };
    // Drop the context guard before reset_pipeline takes that lock again.
    let active = ACTIVE_CONTEXT.lock().clone();
    if let Some(active) = active {
        let hwnd = hwnd.0 as usize;
        if hwnd != 0 && active.hwnd != 0 && hwnd != active.hwnd {
            return;
        }

        if let Ok(current_identity) = swap_chain.cast::<IUnknown>() {
            if identity_ptr(&current_identity) != active.swap_chain_identity {
                reset_pipeline("swap-chain creation replacement");
            }
        }
    }

    trace!("Captured DX12 command queue from swap-chain creation for HWND {hwnd:?}");
    complete_initialization_from_queue(&swap_chain, &command_queue);
}

unsafe fn init_pipeline() -> Result<Mutex<Pipeline<D3D12RenderEngine>>> {
    let Some((swap_chain, command_queue)) = ({ INIT_STATE.lock().get() }) else {
        error!("Initialization context incomplete");
        return Err(Error::from_hresult(HRESULT(-1)));
    };

    let swap_chain_desc = unsafe { swap_chain.GetDesc() }?;
    let Some(rtv_format) =
        D3D12RenderEngine::rtv_format_for_swap_chain(swap_chain_desc.BufferDesc.Format)
    else {
        warn!(
            "DX12 swap-chain format {:?} is not supported by hudhook; skipping overlay",
            swap_chain_desc.BufferDesc.Format,
        );
        return Err(Error::from_hresult(HRESULT(-1)));
    };
    let hwnd = swap_chain_desc.OutputWindow;
    let active_context =
        create_active_context(&swap_chain, &command_queue, &swap_chain_desc, rtv_format)?;

    #[cfg(feature = "imgui")]
    let mut ctx = Context::create();
    #[cfg(feature = "imgui")]
    let engine = D3D12RenderEngine::new(&command_queue, &mut ctx, rtv_format)?;
    #[cfg(not(feature = "imgui"))]
    let (ctx, engine) = ([0.0; 2], D3D12RenderEngine::new(&command_queue, rtv_format)?);

    let Some(render_loop) = RENDER_LOOP.take() else {
        error!("Render loop not yet initialized");
        return Err(Error::from_hresult(HRESULT(-1)));
    };

    let pipeline = Pipeline::new(hwnd, ctx, engine, render_loop).map_err(|(e, render_loop)| {
        RENDER_LOOP.get_or_init(move || render_loop);
        e
    })?;

    *ACTIVE_CONTEXT.lock() = Some(active_context);
    INIT_STATE.mark_done();

    Ok(Mutex::new(pipeline))
}

fn update_pipeline_display_size_from_swap_chain(
    pipeline: &mut Pipeline<D3D12RenderEngine>,
    swap_chain: &IDXGISwapChain3,
) -> Result<()> {
    let desc = unsafe { swap_chain.GetDesc() }?;
    pipeline.update_display_size_from_swap_chain(desc.BufferDesc.Width, desc.BufferDesc.Height);
    Ok(())
}

unsafe fn wait_for_pipeline_idle() -> Result<()> {
    let Some(_access) = PIPELINE_ACCESS.try_lock() else { return Ok(()) };
    if let Some(pipeline) = PIPELINE.get() {
        pipeline.lock().wait_idle()?;
    }

    Ok(())
}

unsafe fn wait_for_pipeline_idle_before(operation: &str) {
    if let Err(error) = wait_for_pipeline_idle() {
        util::print_dxgi_debug_messages();
        error!("Could not wait for DX12 pipeline to become idle before {operation}: {error:?}");
    }
}

unsafe fn update_display_size_after_swap_chain_change(
    swap_chain: &IDXGISwapChain3,
    operation: &str,
) {
    let Some(_access) = PIPELINE_ACCESS.try_lock() else { return };
    let Some(pipeline) = PIPELINE.get() else {
        return;
    };
    let Some(mut pipeline) = pipeline.try_lock() else {
        warn!("Could not lock DX12 pipeline to update display size after {operation}");
        return;
    };

    if let Err(error) = update_pipeline_display_size_from_swap_chain(&mut pipeline, swap_chain) {
        warn!("Could not update DX12 display size after {operation}: {error:?}");
    }
}

fn render(swap_chain: &IDXGISwapChain3) -> Result<()> {
    let Some(_access) = PIPELINE_ACCESS.try_lock() else { return Ok(()) };
    unsafe {
        // Every frame, not once: if the game ever moves its present loop to
        // another thread, the guard in `release_swap_chain_references` has to
        // compare against where `Present` is now, not where it started.
        PRESENT_TID.store(GetCurrentThreadId(), Ordering::Relaxed);

        if !validate_pending_initialization_context(swap_chain)? {
            return Ok(());
        }
        if !validate_active_context(swap_chain)? {
            return Ok(());
        }

        let swap_chain_desc = swap_chain.GetDesc()?;
        output::set_detected_color_space(effective_color_space(
            swap_chain,
            swap_chain_desc.BufferDesc.Format,
        ));
        if D3D12RenderEngine::rtv_format_for_swap_chain(swap_chain_desc.BufferDesc.Format).is_none()
        {
            warn!(
                "DX12 swap-chain format {:?} is not supported by hudhook; skipping overlay",
                swap_chain_desc.BufferDesc.Format,
            );
            return Ok(());
        }

        if PIPELINE.get().is_none() && INIT_STATE.lock().get().is_none() {
            return Ok(());
        }

        let pipeline = PIPELINE.get_or_try_init(|| init_pipeline())?;

        let Some(mut pipeline) = pipeline.try_lock() else {
            error!("Could not lock pipeline");
            return Err(Error::from_hresult(HRESULT(-1)));
        };

        if let Err(e) = update_pipeline_display_size_from_swap_chain(&mut pipeline, swap_chain) {
            warn!("Could not update DX12 display size from swap chain: {e:?}");
        }

        pipeline.prepare_render()?;

        if let Err(e) = update_pipeline_display_size_from_swap_chain(&mut pipeline, swap_chain) {
            warn!(
                "Could not update DX12 display size from swap chain after window messages: {e:?}"
            );
        }

        let target: ID3D12Resource =
            swap_chain.GetBuffer(swap_chain.GetCurrentBackBufferIndex())?;

        pipeline.render(target)?;
    }

    Ok(())
}

unsafe extern "system" fn dxgi_swap_chain_present_impl(
    swap_chain: IDXGISwapChain,
    sync_interval: u32,
    flags: u32,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let swap_chain3 = swap_chain.cast::<IDXGISwapChain3>().ok();
    if let Some(swap_chain3) = &swap_chain3 {
        INIT_STATE.lock().insert_swap_chain(swap_chain3);
    }

    let Some(Trampolines { dxgi_swap_chain_present, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    if let Some(swap_chain3) = &swap_chain3 {
        if let Err(e) = render(swap_chain3) {
            util::print_dxgi_debug_messages();
            error!("Render error: {e:?}");
        }
    }

    trace!("Call IDXGISwapChain::Present trampoline");
    let result = dxgi_swap_chain_present(swap_chain, sync_interval, flags);
    handle_present_result("IDXGISwapChain::Present", result);

    if EJECT_REQUESTED.load(Ordering::SeqCst) {
        perform_eject();
    }

    result
}

unsafe extern "system" fn dxgi_swap_chain_present1_impl(
    swap_chain: IDXGISwapChain1,
    sync_interval: u32,
    present_flags: u32,
    present_parameters: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let swap_chain3 = swap_chain.cast::<IDXGISwapChain3>().ok();
    if let Some(swap_chain3) = &swap_chain3 {
        INIT_STATE.lock().insert_swap_chain(swap_chain3);
    }

    let Some(Trampolines { dxgi_swap_chain_present1, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    if let Some(swap_chain3) = &swap_chain3 {
        if let Err(e) = render(swap_chain3) {
            util::print_dxgi_debug_messages();
            error!("Render error: {e:?}");
        }
    }

    trace!("Call IDXGISwapChain::Present1 trampoline");
    let result =
        dxgi_swap_chain_present1(swap_chain, sync_interval, present_flags, present_parameters);
    handle_present_result("IDXGISwapChain1::Present1", result);

    if EJECT_REQUESTED.load(Ordering::SeqCst) {
        perform_eject();
    }

    result
}

unsafe extern "system" fn dxgi_swap_chain_resize_buffers_impl(
    p_this: IDXGISwapChain,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    flags: u32,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let Some(Trampolines { dxgi_swap_chain_resize_buffers, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    wait_for_pipeline_idle_before("ResizeBuffers");
    release_swap_chain_references("ResizeBuffers");

    let swap_chain3 = p_this.cast::<IDXGISwapChain3>().ok();

    trace!("Call IDXGISwapChain::ResizeBuffers trampoline");
    let result =
        dxgi_swap_chain_resize_buffers(p_this, buffer_count, width, height, new_format, flags);
    if result.is_err() {
        error!(
            "ResizeBuffers failed with {result:?} (size={width}x{height}, buffers={buffer_count}, \
             format={new_format:?}, flags={flags:#x})"
        );
        return result;
    }

    let Some(swap_chain3) = swap_chain3.as_ref() else {
        return result;
    };
    update_display_size_after_swap_chain_change(swap_chain3, "ResizeBuffers");

    result
}

unsafe extern "system" fn dxgi_swap_chain_set_source_size_impl(
    swap_chain: IDXGISwapChain2,
    width: u32,
    height: u32,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let Some(Trampolines { dxgi_swap_chain_set_source_size, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    wait_for_pipeline_idle_before("SetSourceSize");
    release_swap_chain_references("SetSourceSize");

    trace!("Call IDXGISwapChain2::SetSourceSize trampoline");
    let result = dxgi_swap_chain_set_source_size(swap_chain.clone(), width, height);
    if result.is_err() {
        error!("SetSourceSize failed with {result:?} (size={width}x{height})");
        return result;
    }

    let Ok(swap_chain3) = swap_chain.cast::<IDXGISwapChain3>() else {
        return result;
    };
    update_display_size_after_swap_chain_change(&swap_chain3, "SetSourceSize");

    result
}

unsafe extern "system" fn dxgi_swap_chain_set_color_space1_impl(
    swap_chain: IDXGISwapChain3,
    color_space: DXGI_COLOR_SPACE_TYPE,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let Some(Trampolines { dxgi_swap_chain_set_color_space1, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    trace!("Call IDXGISwapChain3::SetColorSpace1 trampoline");
    let result = dxgi_swap_chain_set_color_space1(swap_chain.clone(), color_space);
    if result.is_err() {
        // A refused colour space leaves the swap chain in the one it already
        // had, so the record must not move either.
        return result;
    }

    record_color_space(&swap_chain, color_space);

    result
}

unsafe extern "system" fn dxgi_swap_chain_resize_buffers1_impl(
    p_this: IDXGISwapChain3,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    flags: u32,
    creation_node_mask: *const u32,
    present_queue: *const Option<IUnknown>,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let Some(Trampolines { dxgi_swap_chain_resize_buffers1, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    wait_for_pipeline_idle_before("ResizeBuffers1");
    release_swap_chain_references("ResizeBuffers1");

    let swap_chain = p_this.clone();
    let present_queue_count = if present_queue.is_null() {
        0
    } else if buffer_count != 0 {
        buffer_count
    } else {
        match swap_chain.GetDesc() {
            Ok(desc) => desc.BufferCount,
            Err(e) => {
                warn!("Could not query DX12 swap-chain buffer count before ResizeBuffers1: {e:?}");
                0
            },
        }
    };
    let command_queue =
        command_queue_from_present_queues(present_queue, creation_node_mask, present_queue_count);

    trace!("Call IDXGISwapChain3::ResizeBuffers1 trampoline");
    let result = dxgi_swap_chain_resize_buffers1(
        p_this,
        buffer_count,
        width,
        height,
        new_format,
        flags,
        creation_node_mask,
        present_queue,
    );

    if result.is_err() {
        error!(
            "ResizeBuffers1 failed with {result:?} (size={width}x{height}, buffers={buffer_count}, \
             format={new_format:?}, flags={flags:#x})"
        );
        return result;
    }

    match command_queue {
        PresentQueueCapture::Valid(command_queue) => {
            let Some(_access) = PIPELINE_ACCESS.try_lock() else { return result };
            reset_pipeline("ResizeBuffers1 present queue update");
            complete_initialization_from_queue(&swap_chain, &command_queue);
        },
        PresentQueueCapture::Invalid => {
            let Some(_access) = PIPELINE_ACCESS.try_lock() else { return result };
            reset_pipeline("ResizeBuffers1 unsupported present queue configuration");
        },
        PresentQueueCapture::Missing => {
            update_display_size_after_swap_chain_change(&swap_chain, "ResizeBuffers1");
        },
    }

    result
}

unsafe extern "system" fn d3d12_command_queue_execute_command_lists_impl(
    command_queue: ID3D12CommandQueue,
    num_command_lists: u32,
    command_lists: *mut ID3D12CommandList,
) {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();

    if !INIT_STATE.is_done() {
        trace!(
            "ID3D12CommandQueue::ExecuteCommandLists({command_queue:?}, {num_command_lists}, \
             {command_lists:p}) invoked",
        );

        {
            INIT_STATE.lock().insert_command_queue(&command_queue);
        }
    }

    let Some(Trampolines { d3d12_command_queue_execute_command_lists, .. }) = TRAMPOLINES.get() else {
        return;
    };

    d3d12_command_queue_execute_command_lists(command_queue, num_command_lists, command_lists);
}

unsafe extern "system" fn dxgi_factory_create_swap_chain_impl(
    factory: IDXGIFactory,
    device: IUnknown,
    desc: *const DXGI_SWAP_CHAIN_DESC,
    swap_chain: *mut Option<IDXGISwapChain>,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let Some(Trampolines { dxgi_factory_create_swap_chain, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    release_swap_chain_references("swap-chain creation");

    trace!("Call IDXGIFactory::CreateSwapChain trampoline");
    let result = dxgi_factory_create_swap_chain(factory, device.clone(), desc, swap_chain);

    let hwnd = if desc.is_null() { HWND::default() } else { (*desc).OutputWindow };
    let swap_chain3 = if swap_chain.is_null() {
        None
    } else {
        (*swap_chain).as_ref().and_then(|swap_chain| swap_chain.cast().ok())
    };
    handle_swap_chain_created(hwnd, &device, swap_chain3, result);

    result
}

unsafe extern "system" fn dxgi_factory_create_swap_chain_for_hwnd_impl(
    factory: IDXGIFactory2,
    device: IUnknown,
    hwnd: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    fullscreen_desc: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    restrict_to_output: Option<IDXGIOutput>,
    swap_chain: *mut Option<IDXGISwapChain1>,
) -> HRESULT {
    let _hook_ejection_guard = HOOK_EJECTION_BARRIER.acquire_ejection_guard();
    let Some(Trampolines { dxgi_factory_create_swap_chain_for_hwnd, .. }) = TRAMPOLINES.get() else {
        return windows::Win32::Foundation::E_FAIL;
    };

    release_swap_chain_references("swap-chain creation");

    trace!("Call IDXGIFactory2::CreateSwapChainForHwnd trampoline");
    let result = dxgi_factory_create_swap_chain_for_hwnd(
        factory,
        device.clone(),
        hwnd,
        desc,
        fullscreen_desc,
        restrict_to_output,
        swap_chain,
    );

    let swap_chain3 = if swap_chain.is_null() {
        None
    } else {
        (*swap_chain).as_ref().and_then(|swap_chain| swap_chain.cast().ok())
    };
    handle_swap_chain_created(hwnd, &device, swap_chain3, result);

    result
}

fn get_target_addrs() -> windows::core::Result<(
    DXGIFactoryCreateSwapChainType,
    DXGIFactoryCreateSwapChainForHwndType,
    DXGISwapChainPresentType,
    DXGISwapChainPresent1Type,
    DXGISwapChainResizeBuffersType,
    DXGISwapChainSetSourceSizeType,
    DXGISwapChainSetColorSpace1Type,
    DXGISwapChainResizeBuffers1Type,
    D3D12CommandQueueExecuteCommandListsType,
)> {
    let dummy_hwnd = DummyHwnd::try_new()?;

    let factory: IDXGIFactory2 =
        unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }?;
    let adapter = unsafe { factory.EnumAdapters(0) }?;

    let device: ID3D12Device =
        util::try_out_ptr(|v| unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, v) })?;

    let command_queue: ID3D12CommandQueue = unsafe {
        device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            Priority: 0,
            Flags: D3D12_COMMAND_QUEUE_FLAG_NONE,
            NodeMask: 0,
        })
    }?;

    let swap_chain: IDXGISwapChain = util::try_out_ptr(|v| unsafe {
        factory
            .CreateSwapChain(
                &command_queue,
                &DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        ScanlineOrdering: DXGI_MODE_SCANLINE_ORDER_UNSPECIFIED,
                        Scaling: DXGI_MODE_SCALING_UNSPECIFIED,
                        Width: 640,
                        Height: 480,
                        RefreshRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    OutputWindow: dummy_hwnd.hwnd(),
                    Windowed: BOOL(1),
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH.0 as _,
                },
                v,
            )
            .ok()
    })?;

    let swap_chain2: IDXGISwapChain2 = swap_chain.cast()?;
    let swap_chain3: IDXGISwapChain3 = swap_chain.cast()?;

    let create_swap_chain_ptr: DXGIFactoryCreateSwapChainType =
        unsafe { mem::transmute(factory.vtable().base__.base__.CreateSwapChain) };
    let create_swap_chain_for_hwnd_ptr: DXGIFactoryCreateSwapChainForHwndType =
        unsafe { mem::transmute(factory.vtable().CreateSwapChainForHwnd) };
    let present_ptr: DXGISwapChainPresentType =
        unsafe { mem::transmute(swap_chain.vtable().Present) };
    let present1_ptr: DXGISwapChainPresent1Type =
        unsafe { mem::transmute(swap_chain3.vtable().base__.base__.Present1) };
    let resize_buffers_ptr: DXGISwapChainResizeBuffersType =
        unsafe { mem::transmute(swap_chain.vtable().ResizeBuffers) };
    let set_source_size_ptr: DXGISwapChainSetSourceSizeType =
        unsafe { mem::transmute(swap_chain2.vtable().SetSourceSize) };
    // The slot is taken from the `windows` crate's own `IDXGISwapChain3_Vtbl`
    // by naming the field, not by writing an index, so its declaration order is
    // what picks the function and a miscount cannot become a wrong patch. That
    // order is: `base__: IDXGISwapChain2_Vtbl`, then `GetCurrentBackBufferIndex`,
    // `CheckColorSpaceSupport`, `SetColorSpace1`, `ResizeBuffers1`. Counting the
    // bases - IUnknown 3, IDXGIObject 4, IDXGIDeviceSubObject 1, IDXGISwapChain
    // 10, IDXGISwapChain1 11, IDXGISwapChain2 7, which is 36 - puts
    // `SetColorSpace1` at slot 38, one before `ResizeBuffers1` at 39.
    let set_color_space1_ptr: DXGISwapChainSetColorSpace1Type =
        unsafe { mem::transmute(swap_chain3.vtable().SetColorSpace1) };
    let resize_buffers1_ptr: DXGISwapChainResizeBuffers1Type =
        unsafe { mem::transmute(swap_chain3.vtable().ResizeBuffers1) };
    let cqecl_ptr: D3D12CommandQueueExecuteCommandListsType =
        unsafe { mem::transmute(command_queue.vtable().ExecuteCommandLists) };

    Ok((
        create_swap_chain_ptr,
        create_swap_chain_for_hwnd_ptr,
        present_ptr,
        present1_ptr,
        resize_buffers_ptr,
        set_source_size_ptr,
        set_color_space1_ptr,
        resize_buffers1_ptr,
        cqecl_ptr,
    ))
}

/// Hooks for DirectX 12.
pub struct ImguiDx12Hooks([MhHook; 9]);

impl ImguiDx12Hooks {
    /// Construct a set of [`MhHook`]s that will render UI via the
    /// provided [`ImguiRenderLoop`].
    ///
    /// The following functions are hooked:
    /// - `IDXGIFactory::CreateSwapChain`
    /// - `IDXGIFactory2::CreateSwapChainForHwnd`
    /// - `IDXGISwapChain3::Present`
    /// - `IDXGISwapChain3::Present1`
    /// - `IDXGISwapChain3::ResizeBuffers`
    /// - `IDXGISwapChain2::SetSourceSize`
    /// - `IDXGISwapChain3::SetColorSpace1`
    /// - `IDXGISwapChain3::ResizeBuffers1`
    /// - `ID3D12CommandQueue::ExecuteCommandLists`
    ///
    /// # Safety
    ///
    /// yolo
    pub unsafe fn new<T>(t: T) -> std::result::Result<Self, crate::mh::MH_STATUS>
    where
        T: ImguiRenderLoop + Send + Sync + 'static,
    {
        let (
            dxgi_factory_create_swap_chain_addr,
            dxgi_factory_create_swap_chain_for_hwnd_addr,
            dxgi_swap_chain_present_addr,
            dxgi_swap_chain_present1_addr,
            dxgi_swap_chain_resize_buffers_addr,
            dxgi_swap_chain_set_source_size_addr,
            dxgi_swap_chain_set_color_space1_addr,
            dxgi_swap_chain_resize_buffers1_addr,
            d3d12_command_queue_execute_command_lists_addr,
        ) = get_target_addrs().map_err(|e| {
            error!("DX12 discovery failed: {e:?}");
            crate::mh::MH_STATUS::MH_UNKNOWN
        })?;

        // None of these hooks can execute until Hudhook::apply. Remove
        // only targets created by this attempt if a later creation fails.
        let mut created = Vec::with_capacity(9);
        let mut create = |addr, detour| {
            let hook = MhHook::new(addr, detour).inspect_err(|_| {
                for target in created.drain(..) {
                    let _ = crate::mh::MH_RemoveHook(target);
                }
            })?;
            created.push(addr);
            Ok::<_, crate::mh::MH_STATUS>(hook)
        };

        trace!(
            "IDXGIFactory::CreateSwapChain = {:p}",
            dxgi_factory_create_swap_chain_addr as *const c_void
        );
        let hook_create_swap_chain = create(
            dxgi_factory_create_swap_chain_addr as *mut _,
            dxgi_factory_create_swap_chain_impl as *mut _,
        )?;
        trace!(
            "IDXGIFactory2::CreateSwapChainForHwnd = {:p}",
            dxgi_factory_create_swap_chain_for_hwnd_addr as *const c_void
        );
        let hook_create_swap_chain_for_hwnd = create(
            dxgi_factory_create_swap_chain_for_hwnd_addr as *mut _,
            dxgi_factory_create_swap_chain_for_hwnd_impl as *mut _,
        )?;
        trace!("IDXGISwapChain::Present = {:p}", dxgi_swap_chain_present_addr as *const c_void);
        let hook_present = create(
            dxgi_swap_chain_present_addr as *mut _,
            dxgi_swap_chain_present_impl as *mut _,
        )?;
        trace!("IDXGISwapChain1::Present1 = {:p}", dxgi_swap_chain_present1_addr as *const c_void);
        let hook_present1 = create(
            dxgi_swap_chain_present1_addr as *mut _,
            dxgi_swap_chain_present1_impl as *mut _,
        )?;
        let hook_resize_buffers = create(
            dxgi_swap_chain_resize_buffers_addr as *mut _,
            dxgi_swap_chain_resize_buffers_impl as *mut _,
        )?;
        let hook_set_source_size = create(
            dxgi_swap_chain_set_source_size_addr as *mut _,
            dxgi_swap_chain_set_source_size_impl as *mut _,
        )?;
        let hook_set_color_space1 = create(
            dxgi_swap_chain_set_color_space1_addr as *mut _,
            dxgi_swap_chain_set_color_space1_impl as *mut _,
        )?;
        let hook_resize_buffers1 = create(
            dxgi_swap_chain_resize_buffers1_addr as *mut _,
            dxgi_swap_chain_resize_buffers1_impl as *mut _,
        )?;
        let hook_cqecl = create(
            d3d12_command_queue_execute_command_lists_addr as *mut _,
            d3d12_command_queue_execute_command_lists_impl as *mut _,
        )?;

        // Initialization precedes activation of this batch.
        let _access = PIPELINE_ACCESS.lock();
        RENDER_LOOP.get_or_init(|| Box::new(t));

        TRAMPOLINES.get_or_init(|| Trampolines {
            dxgi_factory_create_swap_chain: mem::transmute::<
                *mut c_void,
                DXGIFactoryCreateSwapChainType,
            >(hook_create_swap_chain.trampoline()),
            dxgi_factory_create_swap_chain_for_hwnd: mem::transmute::<
                *mut c_void,
                DXGIFactoryCreateSwapChainForHwndType,
            >(
                hook_create_swap_chain_for_hwnd.trampoline()
            ),
            dxgi_swap_chain_present: mem::transmute::<*mut c_void, DXGISwapChainPresentType>(
                hook_present.trampoline(),
            ),
            dxgi_swap_chain_present1: mem::transmute::<*mut c_void, DXGISwapChainPresent1Type>(
                hook_present1.trampoline(),
            ),
            dxgi_swap_chain_resize_buffers: mem::transmute::<
                *mut c_void,
                DXGISwapChainResizeBuffersType,
            >(hook_resize_buffers.trampoline()),
            dxgi_swap_chain_set_source_size: mem::transmute::<
                *mut c_void,
                DXGISwapChainSetSourceSizeType,
            >(hook_set_source_size.trampoline()),
            dxgi_swap_chain_set_color_space1: mem::transmute::<
                *mut c_void,
                DXGISwapChainSetColorSpace1Type,
            >(hook_set_color_space1.trampoline()),
            dxgi_swap_chain_resize_buffers1: mem::transmute::<
                *mut c_void,
                DXGISwapChainResizeBuffers1Type,
            >(hook_resize_buffers1.trampoline()),
            d3d12_command_queue_execute_command_lists: mem::transmute::<
                *mut c_void,
                D3D12CommandQueueExecuteCommandListsType,
            >(hook_cqecl.trampoline()),
        });

        Ok(Self([
            hook_create_swap_chain,
            hook_create_swap_chain_for_hwnd,
            hook_present,
            hook_present1,
            hook_resize_buffers,
            hook_set_source_size,
            hook_set_color_space1,
            hook_resize_buffers1,
            hook_cqecl,
        ]))
    }
}

impl Hooks for ImguiDx12Hooks {
    fn from_render_loop<T>(t: T) -> std::result::Result<Box<Self>, crate::mh::MH_STATUS>
    where
        Self: Sized,
        T: ImguiRenderLoop + Send + Sync + 'static,
    {
        unsafe { Self::new(t) }.map(Box::new)
    }

    fn hooks(&self) -> &[MhHook] {
        &self.0
    }

    unsafe fn unhook(&mut self) {
        let _access = PIPELINE_ACCESS.lock();
        TRAMPOLINES.take();
        PIPELINE.take().map(|p| p.into_inner().take());
        RENDER_LOOP.take();

        *ACTIVE_CONTEXT.lock() = None;
        *COLOR_SPACE.lock() = None;
        INIT_STATE.reset();
    }
}
