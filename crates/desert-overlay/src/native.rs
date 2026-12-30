//! Windows frontend for Desert UI. The render loop survives swapchain
//! recreation. Only the atlas texture belongs to an individual device.
use crate::{
    config::Config,
    dynmodel::{self, SectionEntry},
    menu::{accent, Menu},
};
use desert_core::{hotkey::Hotkey, schema::Section};
use desert_ui::{Atlas, Frame, Icon, Input, Ui, TEXT};
use hudhook::{
    windows::{
        core::Result as WinResult,
        Win32::{
            Foundation::{HWND, LPARAM, POINT, WPARAM},
            Graphics::Gdi::ScreenToClient,
            UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow},
        },
    },
    DesertRenderLoop, MessageFilter, RenderContext,
};
use std::time::Instant;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[path = "host.rs"]
mod host;
#[path = "mouse.rs"]
mod mouse;
use mouse::Mouse;

pub struct Overlay {
    cfg: Config,
    sections: Vec<SectionEntry>,
    last_plugin_poll: Option<Instant>,
    menu_key: Hotkey,
    visible: bool,
    capturing: bool,
    scale: f32,
    atlas: Atlas,
    frame: Frame,
    menu: Menu,
    input: Input,
    mouse: Mouse,
}

impl Overlay {
    pub fn new(cfg: Config, sections: Vec<Section>) -> Result<Self, &'static str> {
        let atlas = Atlas::new()?;
        let scale = if cfg.scale > 0. { cfg.scale } else { Self::system_scale() };
        let sections = dynmodel::entries(&desert_core::log::exe_dir(), sections, Instant::now());
        Ok(Self {
            sections,
            last_plugin_poll: None,
            menu_key: Hotkey::new(cfg.key_menu),
            visible: cfg.show_on_start,
            capturing: false,
            scale: scale * cfg.font_size / crate::config::DEFAULT_FONT_SIZE,
            cfg,
            atlas,
            frame: Frame::default(),
            menu: Menu::default(),
            input: Input::default(),
            mouse: Mouse::default(),
        })
    }

    fn client_cursor(hwnd: HWND) -> [f32; 2] {
        let mut p = POINT::default();
        // SAFETY: p is a live writable POINT. The window is the swapchain's
        // OutputWindow and neither API retains the pointer.
        let ok = unsafe { GetCursorPos(&mut p).is_ok() && ScreenToClient(hwnd, &mut p).as_bool() };
        if !ok {
            return [-1.; 2];
        }
        [p.x as f32, p.y as f32]
    }
}

impl DesertRenderLoop for Overlay {
    fn initialize(&mut self, engine: &mut dyn RenderContext) -> WinResult<()> {
        self.capturing = false;
        crate::cursor::set_menu_open(false);
        self.menu.cancel();
        self.input = Input::default();
        hudhook::output::set_paper_white_nits(self.cfg.hdr_brightness);
        hudhook::output::set_color_space_override(Self::color_space_override(self.cfg.color_space));
        let [w, h] = self.atlas.size();
        engine.load_atlas(self.atlas.pixels(), w, h)?;
        crate::log!("[menu] Desert UI DX12 atlas ready, scale {:.2}", self.scale);
        Ok(())
    }
    fn message(&mut self, msg: u32, w: WPARAM, l: LPARAM) {
        if !self.capturing {
            return;
        }
        match msg {
            WM_KILLFOCUS | WM_CANCELMODE => {
                self.input = Input::default();
                self.capturing = false;
                crate::cursor::set_menu_open(false);
                self.menu.cancel();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => self.mouse.press(l.0),
            WM_MOUSEWHEEL => self.input.wheel += (w.0 >> 16) as i16 as f32 / 120.,
            WM_KEYDOWN => match w.0 {
                0x1b => self.input.escape = true,
                0x09 => self.input.page = 1,
                0x0d => self.input.enter = true,
                0x08 => self.input.backspace = true,
                _ => {}
            },
            WM_CHAR => {
                if let Some(c) = char::from_u32(w.0 as u32).filter(|c| !c.is_control()) {
                    if self.input.text.len() < 64 {
                        self.input.text.push(c);
                    }
                }
            }
            _ => {}
        }
    }
    fn render(&mut self, hwnd: HWND, size: [f32; 2]) -> &Frame {
        let now = Instant::now();
        // SAFETY: no arguments, returns an opaque window handle for comparison.
        let focused = unsafe { GetForegroundWindow() } == hwnd;
        if self.menu_key.pressed() && focused {
            self.toggle();
            self.menu.cancel();
            self.input = Input::default();
        }
        self.poll_files(now);
        self.poll_plugins(now);
        let capture = self.visible && focused;
        let opening = capture && !self.capturing;
        if capture != self.capturing {
            self.capturing = capture;
            crate::cursor::set_menu_open(capture);
            if capture {
                Self::unclip_cursor();
            }
        }
        if !capture {
            self.input = Input::default();
            self.menu.cancel();
            self.flush_files(now, true);
            self.frame.begin(size);
            return &self.frame;
        }

        let mut input = std::mem::take(&mut self.input);
        // A release outside the client area may not deliver WM_LBUTTONUP.
        // SAFETY: GetAsyncKeyState reads the current virtual key state only.
        let held =
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) } < 0;
        if opening {
            self.mouse = Mouse::open(held);
        }
        let cursor = Self::client_cursor(hwnd);
        let press = self.mouse.next_press(held, cursor);
        let (cw, ch) = hudhook::util::win_size(hwnd);
        let [x, y] = press.unwrap_or(cursor);
        let [w, h] = size;
        input.down = held;
        input.pressed = press.is_some() && cw > 0 && ch > 0;
        input.pointer = [x * w / cw.max(1) as f32, y * h / ch.max(1) as f32];
        let mut ui = Ui::begin(
            &self.atlas,
            &mut self.frame,
            size,
            self.scale,
            input,
            accent(&self.sections),
        );
        let close = self.menu.draw(&mut ui, &mut self.sections, false);
        if ui.input.pressed && self.cfg.debug {
            let [x, y] = ui.input.pointer;
            crate::log!("[menu] click at {x:.0}, {y:.0}");
        }
        if !Self::hardware_cursor_visible() {
            let [x, y] = ui.input.pointer;
            ui.icon(Icon::Cursor, x + 13., y + 13., 29., [0, 0, 0, 255]);
            ui.icon(Icon::Cursor, x + 12., y + 12., 27., TEXT);
        }
        if close {
            self.toggle();
            self.capturing = false;
            self.menu.cancel();
        }
        self.flush_files(now, !self.menu.dragging());
        &self.frame
    }
    fn message_filter(&self) -> MessageFilter {
        if self.capturing {
            MessageFilter::InputAll
        } else {
            MessageFilter::empty()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hudhook::windows::Win32::Foundation::E_FAIL;

    #[derive(Default)]
    struct TestDevice {
        reject_upload: bool,
        uploads: usize,
    }

    impl RenderContext for TestDevice {
        fn load_atlas(&mut self, data: &[u8], width: u32, height: u32) -> WinResult<()> {
            self.uploads += 1;
            assert_eq!(data.len(), width as usize * height as usize * 4);
            assert!(data.iter().any(|&byte| byte != 0));
            if self.reject_upload {
                return Err(E_FAIL.into());
            }
            Ok(())
        }
    }

    #[test]
    fn desert_ui_initializes_each_device_with_its_embedded_atlas() {
        let mut overlay = Overlay::new(Config::default(), Vec::new()).unwrap();
        let mut unavailable = TestDevice { reject_upload: true, ..TestDevice::default() };
        assert_eq!(overlay.initialize(&mut unavailable).unwrap_err().code(), E_FAIL);
        for _ in 0..2 {
            let mut device = TestDevice::default();
            overlay.initialize(&mut device).unwrap();
            assert_eq!(device.uploads, 1);
        }
    }
}
