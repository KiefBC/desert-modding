//! DirectX 12 graphics hooks for Desert Tooling.
//!
//! Implement [`DesertRenderLoop`] and pass it to [`HudhookBuilder::with`] with
//! [`hooks::dx12::Dx12Hooks`]. The host owns the UI and its CPU-side atlas.
//! The pipeline uploads the atlas whenever the game replaces its device.
#![allow(static_mut_refs)]
#![deny(missing_docs)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

/// A single-atlas renderer driven by the DX12 present thread.
pub trait DesertRenderLoop {
    /// Recreate device resources before installing the window subclass.
    fn initialize(&mut self, engine: &mut dyn RenderContext) -> windows::core::Result<()>;
    /// Process queued window messages on the present thread.
    fn message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM);
    /// An empty frame skips GPU work.
    fn render(&mut self, hwnd: HWND, size: [f32; 2]) -> &desert_render::Frame;
    /// Select which messages to hold back from the application.
    fn message_filter(&self) -> MessageFilter;
}

use once_cell::sync::OnceCell;
pub use tracing;
use tracing::{error, trace, warn};
pub use windows;
use windows::core::Error;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Console::{
    AllocConsole, FreeConsole, GetConsoleMode, GetStdHandle, SetConsoleMode, CONSOLE_MODE,
    ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::LibraryLoader::FreeLibraryAndExitThread;

use crate::mh::{MH_ApplyQueued, MH_Initialize, MH_Uninitialize, MhHook, MH_STATUS};
use crate::util::HookEjectionBarrier;

pub mod hooks;
#[cfg(feature = "inject")]
pub mod inject;
pub mod mh;
pub mod output;
pub(crate) mod renderer;

pub use renderer::msg_filter::MessageFilter;

pub mod util;

// Global state objects.
static mut MODULE: OnceCell<HINSTANCE> = OnceCell::new();
static mut HUDHOOK: OnceCell<Hudhook> = OnceCell::new();
static CONSOLE_ALLOCATED: AtomicBool = AtomicBool::new(false);
static EJECT_REQUESTED: AtomicBool = AtomicBool::new(false);
static HOOK_EJECTION_BARRIER: HookEjectionBarrier = HookEjectionBarrier::new();

/// Device resources used by [`DesertRenderLoop::initialize`].
pub trait RenderContext {
    /// Upload the single RGBA atlas for this pipeline.
    fn load_atlas(&mut self, data: &[u8], width: u32, height: u32) -> Result<(), Error>;
}

/// Allocate a Windows console.
pub fn alloc_console() -> Result<(), Error> {
    if !CONSOLE_ALLOCATED.swap(true, Ordering::SeqCst) {
        unsafe { AllocConsole()? };
    }

    Ok(())
}

/// Enable console colors if the console is allocated.
pub fn enable_console_colors() {
    if CONSOLE_ALLOCATED.load(Ordering::SeqCst) {
        unsafe {
            // Get the stdout handle
            let stdout_handle = GetStdHandle(STD_OUTPUT_HANDLE).unwrap();

            // Call GetConsoleMode to get the current mode of the console
            let mut current_console_mode = CONSOLE_MODE(0);
            GetConsoleMode(stdout_handle, &mut current_console_mode).unwrap();

            // Set the new mode to include ENABLE_VIRTUAL_TERMINAL_PROCESSING for ANSI
            // escape sequences
            current_console_mode.0 |= ENABLE_VIRTUAL_TERMINAL_PROCESSING.0;

            // Call SetConsoleMode to set the new mode
            SetConsoleMode(stdout_handle, current_console_mode).unwrap();
        }
    }
}

/// Free the previously allocated Windows console.
pub fn free_console() -> Result<(), Error> {
    if CONSOLE_ALLOCATED.swap(false, Ordering::SeqCst) {
        unsafe { FreeConsole()? };
    }

    Ok(())
}

/// Disable hooks and eject the DLL.
///
/// ## Ejecting a DLL
///
/// To eject your DLL, invoke the [`eject`] method from anywhere in your
/// render loop. This will disable the hooks, free the console (if it has
/// been created before) and invoke
/// [`windows::Win32::System::LibraryLoader::FreeLibraryAndExitThread`].
///
/// Befor calling [`eject`], make sure to perform any manual cleanup (e.g.
/// dropping/resetting the contents of static mutable variables).
pub fn eject() {
    trace!("Requesting eject");
    EJECT_REQUESTED.store(true, Ordering::SeqCst);
}

/// Perform the ejection that was previously requested
unsafe fn perform_eject() {
    trace!("Performing eject");
    if let Err(e) = free_console() {
        error!("{e:?}");
    }

    if let Some(mut hudhook) = HUDHOOK.take() {
        if let Err(e) = hudhook.unapply() {
            error!("Couldn't unapply hooks: {e:?}");
        }
    }

    thread::spawn(|| unsafe {
        // Wait for all hook ejection guards to complete. As we have
        // already called `hudhook.unapply()` above any future invocations
        // of the hooked functions will call the original code, so we just
        // have to wait for the previous hook invocations to complete before
        // we continue to free the library.
        HOOK_EJECTION_BARRIER.wait_for_all_guards();

        if let Some(module) = MODULE.take() {
            FreeLibraryAndExitThread(module.into(), 0);
        }
        trace!("Finished ejecting!");
    });
}

/// Graphics hooks implemented by [`hooks::dx12::Dx12Hooks`].
pub trait Hooks {
    /// Construct a boxed instance of the implementor, storing the provided
    /// render loop where appropriate.
    fn from_render_loop<T>(t: T) -> Result<Box<Self>, MH_STATUS>
    where
        Self: Sized,
        T: DesertRenderLoop + Send + Sync + 'static;

    /// Return the list of hooks to be enabled, in order.
    fn hooks(&self) -> &[MhHook];

    /// Cleanup global data and disable the hooks.
    ///
    /// # Safety
    ///
    /// Is most definitely UB.
    unsafe fn unhook(&mut self);
}

/// Holds all the activated hooks and manages their lifetime.
pub struct Hudhook(Vec<Box<dyn Hooks>>, Option<MH_STATUS>);
unsafe impl Send for Hudhook {}
unsafe impl Sync for Hudhook {}

impl Hudhook {
    /// Create a builder object.
    pub fn builder() -> HudhookBuilder {
        HudhookBuilder(Hudhook::new())
    }

    fn new() -> Self {
        // Initialize minhook.
        match unsafe { MH_Initialize() } {
            MH_STATUS::MH_OK => {},
            MH_STATUS::MH_ERROR_ALREADY_INITIALIZED => {
                warn!("Minhook already initialized");
            },
            status => return Hudhook(Vec::new(), Some(status)),
        }

        Hudhook(Vec::new(), None)
    }

    /// Return an iterator of all the activated raw hooks.
    fn hooks(&self) -> impl IntoIterator<Item = &MhHook> {
        self.0.iter().flat_map(|h| h.hooks())
    }

    /// Apply the hooks.
    pub fn apply(self) -> Result<(), MH_STATUS> {
        if let Some(error) = self.1 { return Err(error); }
        // SAFETY: all trampolines have been published before enabling. If
        // activation was partial, disable the batch but keep trampolines
        // allocated for callbacks that may already be in flight.
        let result = unsafe {
            self.hooks().into_iter().try_for_each(|h| h.queue_enable())
                .and_then(|_| MH_ApplyQueued().ok_context("MH_ApplyQueued"))
        };
        if let Err(error) = result {
            unsafe {
                for hook in self.hooks() { let _ = hook.queue_disable(); }
                let _ = MH_ApplyQueued().ok_context("rolling back hook activation");
            }
            return Err(error);
        }

        unsafe { HUDHOOK.set(self).ok() };

        Ok(())
    }

    /// Disable and cleanup the hooks.
    pub fn unapply(&mut self) -> Result<(), MH_STATUS> {
        trace!("Unapply hook");
        // Queue disabling all the hooks.
        for hook in self.hooks() {
            unsafe { hook.queue_disable()? };
        }

        // Apply the queue of disable actions.
        unsafe { MH_ApplyQueued().ok_context("MH_ApplyQueued")? };

        // Uninitialize minhook.
        unsafe { MH_Uninitialize().ok_context("MH_Uninitialize")? };

        // Invoke cleanup for all hooks.
        for hook in &mut self.0 {
            unsafe { hook.unhook() };
        }
        trace!("Finished removing hook");

        Ok(())
    }
}

/// Builder for [`Hudhook`].
pub struct HudhookBuilder(Hudhook);

impl HudhookBuilder {
    /// Add a hook object.
    pub fn with<T: Hooks + 'static>(
        mut self,
        render_loop: impl DesertRenderLoop + Send + Sync + 'static,
    ) -> Self {
        if self.0 .1.is_none() {
            match T::from_render_loop(render_loop) {
                Ok(hooks) => self.0 .0.push(hooks),
                Err(status) => self.0 .1 = Some(status),
            }
        }
        self
    }

    /// Save the DLL instance (for the [`eject`] method).
    pub fn with_hmodule(self, module: HINSTANCE) -> Self {
        let _ = unsafe { MODULE.set(module) };
        self
    }

    /// Build the [`Hudhook`] object.
    pub fn build(self) -> Hudhook {
        self.0
    }
}

/// Generate a DLL entry point for a hook and its render loop.
#[macro_export]
macro_rules! hudhook {
    ($t:ty, $hooks:expr) => {
        /// Entry point created by the `hudhook` library.
        #[no_mangle]
        pub unsafe extern "system" fn DllMain(
            hmodule: ::hudhook::windows::Win32::Foundation::HINSTANCE,
            reason: u32,
            _: *mut ::std::ffi::c_void,
        ) {
            use ::hudhook::*;

            if reason == ::hudhook::windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH {
                ::hudhook::tracing::trace!("DllMain()");
                let hmodule_raw = hmodule.0 as usize;
                ::std::thread::spawn(move || {
                    let hmodule =
                        ::hudhook::windows::Win32::Foundation::HINSTANCE(hmodule_raw as _);
                    if let Err(e) = ::hudhook::Hudhook::builder()
                        .with::<$t>({ $hooks })
                        .with_hmodule(hmodule)
                        .build()
                        .apply()
                    {
                        ::hudhook::tracing::error!("Couldn't apply hooks: {e:?}");
                        ::hudhook::eject();
                    }
                });
            }
        }
    };
}
