use std::collections::HashMap;
use std::mem;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
#[cfg(feature = "imgui")]
use std::time::{Duration, Instant};

#[cfg(feature = "imgui")]
use imgui::Context;
use once_cell::sync::Lazy;
#[cfg(feature = "imgui")]
use once_cell::sync::OnceCell;
#[cfg(not(feature = "imgui"))]
type Context = [f32; 2];
#[cfg(not(feature = "imgui"))]
type WndProcType = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
use parking_lot::Mutex;
use tracing::error;
#[cfg(feature = "imgui")]
use tracing::warn;
use windows::core::{Error, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC,
};

#[cfg(feature = "imgui")]
use crate::renderer::input::{imgui_wnd_proc_impl, WndProcType};
use crate::renderer::RenderEngine;
#[cfg(feature = "imgui")]
use crate::util;
use crate::{ImguiRenderLoop, MessageFilter};

type RenderLoop = Box<dyn ImguiRenderLoop + Send + Sync>;

// Safety: HWND is an opaque integer handle, safe to send/share across threads.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub(crate) struct SendableHwnd(HWND);
unsafe impl Send for SendableHwnd {}
unsafe impl Sync for SendableHwnd {}

static PIPELINE_STATES: Lazy<Mutex<HashMap<usize, Arc<PipelineSharedState>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

#[derive(Debug)]
pub(crate) struct PipelineMessage(
    pub(crate) SendableHwnd,
    pub(crate) u32,
    pub(crate) WPARAM,
    pub(crate) LPARAM,
);

pub(crate) struct PipelineSharedState {
    pub(crate) message_filter: AtomicU32,
    pub(crate) wnd_proc: WndProcType,
    pub(crate) tx: Sender<PipelineMessage>,
}

pub(crate) struct Pipeline<T: RenderEngine> {
    hwnd: HWND,
    ctx: Context,
    engine: T,
    render_loop: RenderLoop,
    rx: Receiver<PipelineMessage>,
    shared_state: Arc<PipelineSharedState>,
    #[cfg(feature = "imgui")]
    queue_buffer: Vec<PipelineMessage>,
    #[cfg(feature = "imgui")]
    start_of_first_frame: OnceCell<Instant>,
}

impl<T: RenderEngine> Pipeline<T> {
    pub(crate) fn new(
        hwnd: HWND,
        ctx: Context,
        mut engine: T,
        mut render_loop: RenderLoop,
    ) -> std::result::Result<Self, (Error, RenderLoop)> {
        #[cfg(feature = "imgui")]
        let mut ctx = ctx;

        #[cfg(feature = "imgui")]
        let initialized = {
            let (width, height) = util::win_size(hwnd);
            ctx.io_mut().display_size = [width as f32, height as f32];
            render_loop.initialize(&mut ctx, &mut engine);
            engine.setup_fonts(&mut ctx)
        };
        #[cfg(not(feature = "imgui"))]
        let initialized = render_loop.initialize(&mut engine);
        if let Err(e) = initialized {
            return Err((e, render_loop));
        }

        let wnd_proc = unsafe {
            #[cfg(target_arch = "x86")]
            type SwlpRet = i32;
            #[cfg(target_arch = "x86_64")]
            type SwlpRet = isize;

            let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, pipeline_wnd_proc as *const () as _);
            if previous == 0 {
                return Err((Error::from_thread(), render_loop));
            }
            mem::transmute::<SwlpRet, WndProcType>(previous)
        };

        let (tx, rx) = mpsc::channel();
        let shared_state = Arc::new(PipelineSharedState {
            message_filter: AtomicU32::new(MessageFilter::empty().bits()),
            wnd_proc,
            tx,
        });

        PIPELINE_STATES.lock().insert(hwnd.0 as usize, Arc::clone(&shared_state));

        #[cfg(feature = "imgui")]
        let queue_buffer = Vec::new();

        Ok(Self {
            hwnd,
            ctx,
            engine,
            render_loop,
            rx,
            shared_state: Arc::clone(&shared_state),
            #[cfg(feature = "imgui")]
            queue_buffer,
            #[cfg(feature = "imgui")]
            start_of_first_frame: OnceCell::new(),
        })
    }

    #[cfg(feature = "imgui")]
    pub(crate) fn prepare_render(&mut self) -> Result<()> {
        let mut queue_buffer = mem::take(&mut self.queue_buffer);
        queue_buffer.clear();
        queue_buffer.extend(self.rx.try_iter());
        queue_buffer.drain(..).for_each(
            |PipelineMessage(SendableHwnd(hwnd), umsg, wparam, lparam)| {
                imgui_wnd_proc_impl(hwnd, umsg, wparam, lparam, self);
            },
        );
        self.queue_buffer = queue_buffer;

        let message_filter = self.render_loop.message_filter(self.ctx.io());

        self.shared_state.message_filter.store(message_filter.bits(), Ordering::SeqCst);

        let io = self.ctx.io_mut();

        io.nav_active = true;
        io.nav_visible = true;

        self.render_loop.before_render(&mut self.ctx, &mut self.engine);

        Ok(())
    }

    #[cfg(feature = "imgui")]
    pub(crate) fn render(&mut self, render_target: T::RenderTarget) -> Result<()> {
        let delta_time = Instant::now()
            .checked_duration_since(*self.start_of_first_frame.get_or_init(Instant::now))
            .unwrap_or(Duration::ZERO)
            .checked_sub(Duration::from_secs_f64(self.ctx.time()))
            .unwrap_or(Duration::ZERO);

        self.ctx.io_mut().update_delta_time(delta_time);

        let [w, h] = self.ctx.io().display_size;
        let [fsw, fsh] = self.ctx.io().display_framebuffer_scale;

        if (w * fsw) <= 0.0 || (h * fsh) <= 0.0 {
            warn!(
                "Insufficient display size: {w}x{h}, framebuffer_scale: {fsw}x{fsh}; skipping \
                 frame"
            );
            return Ok(());
        }

        let ui = self.ctx.frame();
        self.render_loop.render(ui);
        let draw_data = self.ctx.render();

        self.engine.render(draw_data, render_target)?;

        Ok(())
    }

    #[cfg(feature = "imgui")]
    pub(crate) fn context(&mut self) -> &mut Context {
        &mut self.ctx
    }

    #[cfg(feature = "imgui")]
    pub(crate) fn render_loop(&mut self) -> &mut RenderLoop {
        &mut self.render_loop
    }

    #[cfg(feature = "imgui")]
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.ctx.io_mut().display_size = [width as f32, height as f32];
        }
    }

    #[cfg(feature = "imgui")]
    pub(crate) fn update_display_size_from_swap_chain(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            let io = self.ctx.io_mut();
            io.display_size = [width as f32, height as f32];

            // `display_size` IS the back buffer here, so the framebuffer scale is
            // 1 by definition. Upstream set it to the window's DPI scale, which
            // made the viewport (display_size * scale) larger than the back
            // buffer while the scissor rects stayed unscaled: at 125% Windows
            // scaling the UI drew 1.25x too large and was clipped to 80% of
            // itself. DPI belongs in font/style scaling, which the render loop
            // owns.
            io.display_framebuffer_scale = [1.0, 1.0];
        }
    }

    #[cfg(not(feature = "imgui"))]
    pub(crate) fn prepare_render(&mut self) -> Result<()> {
        for PipelineMessage(hwnd, msg, w, l) in self.rx.try_iter() {
            if hwnd.0 == self.hwnd {
                self.render_loop.message(msg, w, l);
            }
        }
        Ok(())
    }

    #[cfg(not(feature = "imgui"))]
    pub(crate) fn update_display_size_from_swap_chain(&mut self, width: u32, height: u32) {
        self.ctx = [width as f32, height as f32];
    }

    #[cfg(not(feature = "imgui"))]
    pub(crate) fn render(&mut self, target: T::RenderTarget) -> Result<()> {
        if self.ctx[0] <= 0.0 || self.ctx[1] <= 0.0 {
            return Ok(());
        }
        let frame = self.render_loop.render(self.hwnd, self.ctx);
        let result = if frame.indices().is_empty() {
            Ok(())
        } else {
            self.engine.render(frame, target)
        };
        self.shared_state.message_filter.store(
            self.render_loop.message_filter().bits(), Ordering::SeqCst,
        );
        result
    }

    pub(crate) fn wait_idle(&mut self) -> Result<()> {
        self.engine.wait_idle()
    }

    pub(crate) fn cleanup(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_WNDPROC, self.shared_state.wnd_proc as usize as _)
        };
        PIPELINE_STATES.lock().remove(&(self.hwnd.0 as usize));
    }

    pub(crate) fn take(mut self) -> RenderLoop {
        self.cleanup();
        self.render_loop
    }
}

unsafe extern "system" fn pipeline_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let shared_state = {
        let Some(shared_state_guard) = PIPELINE_STATES.try_lock() else {
            error!("Could not lock shared state in window procedure");
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };

        let Some(shared_state) = shared_state_guard.get(&(hwnd.0 as usize)) else {
            error!("Could not get shared state for handle {hwnd:?}");
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };

        Arc::clone(shared_state)
    };

    if let Err(e) = shared_state.tx.send(PipelineMessage(SendableHwnd(hwnd), msg, wparam, lparam)) {
        error!("Could not send window message through pipeline: {e:?}");
    }

    // CONCURRENCY: as the message interpretation now happens out of band, this
    // expresses the intent as of *before* the current message was received.
    let message_filter =
        MessageFilter::from_bits_retain(shared_state.message_filter.load(Ordering::SeqCst));

    if message_filter.is_blocking(msg) {
        LRESULT(1)
    } else {
        CallWindowProcW(Some(shared_state.wnd_proc), hwnd, msg, wparam, lparam)
    }
}
