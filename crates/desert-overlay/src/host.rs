//! Windows integration shared by the two menu frontends.
use super::Overlay;
use crate::config::ColorSpace;
use crate::store::{FilePoll, Flushed};
use std::time::Instant;

const PLUGIN_POLL: std::time::Duration = std::time::Duration::from_secs(1);

impl Overlay {
    /// The Windows display scaling as a factor (125% = 1.25), clamped to a
    /// sane range. The game is per-monitor DPI aware, so its back buffer is in
    /// physical pixels and imgui's default 13 px font is tiny on a 4K screen;
    /// following the user's own scaling setting is the least surprising size.
    pub(super) fn system_scale() -> f32 {
        // SAFETY: GetDpiForSystem takes no arguments, reads only system state
        // and is callable from any thread; it returns 0 on failure.
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() };
        if dpi == 0 {
            return 1.0;
        }
        (dpi as f32 / 96.0).clamp(1.0, 4.0)
    }

    /// The ini's `ColorSpace` as hudhook's own override. The two enums are
    /// deliberately separate: `config` compiles and unit-tests on Linux, where
    /// hudhook does not build at all.
    pub(super) fn color_space_override(value: ColorSpace) -> hudhook::output::ColorSpaceOverride {
        match value {
            ColorSpace::Auto => hudhook::output::ColorSpaceOverride::Auto,
            ColorSpace::Sdr => hudhook::output::ColorSpaceOverride::Sdr,
            ColorSpace::Hdr10 => hudhook::output::ColorSpaceOverride::Hdr10,
            ColorSpace::ScRgb => hudhook::output::ColorSpaceOverride::ScRgb,
        }
    }

    /// Release the cursor's confining rectangle on the frame the menu opens.
    ///
    /// The game hides the cursor and calls `ClipCursor` to pin it inside the
    /// window (and, in camera control, to a single point). imgui gets its
    /// mouse position from the raw-input deltas hudhook feeds it, but hudhook
    /// also assigns it the absolute position out of every `WM_MOUSEMOVE`, so
    /// a pinned cursor snaps the pointer back as fast as the deltas move it.
    ///
    /// This call alone would fix nothing - the game re-clips on the next
    /// frame. It is [`crate::cursor`]'s hook on `ClipCursor` that keeps the
    /// clip off, and its hook on `SetCursorPos` that keeps the game from
    /// re-centring the pointer; this releases whatever clip was already in
    /// force when the menu came up, which the hook has no way to undo. The
    /// clip is never restored here: the game establishes its own again as soon
    /// as the menu closes and the hooks stand aside.
    pub(super) fn unclip_cursor() {
        // SAFETY: ClipCursor(NULL) is the documented way to release the
        // cursor's confining rectangle. Null is the argument's own "no
        // rectangle" value, so no memory of ours is read, and the call is
        // valid from any thread of the process that owns the foreground
        // window.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::ClipCursor(core::ptr::null());
        }
    }

    /// Whether Windows is currently showing a hardware cursor for this
    /// process. In the open world the game hides it, and imgui has to draw
    /// its own; in the game's own menus it is visible, and drawing a second
    /// one on top puts two cursors on screen (seen on the first in-game run).
    pub(super) fn hardware_cursor_visible() -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetCursorInfo, CURSORINFO, CURSOR_SHOWING,
        };
        let mut info = CURSORINFO {
            cbSize: core::mem::size_of::<CURSORINFO>() as u32,
            flags: 0,
            hCursor: core::ptr::null_mut(),
            ptScreenPos: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
        };
        // SAFETY: `info` is a properly sized, initialised CURSORINFO on our
        // own stack and lives for the whole call; GetCursorInfo only writes
        // into it. A failed call leaves `flags` at 0, which reads as hidden.
        let ok = unsafe { GetCursorInfo(&mut info) } != 0;
        ok && (info.flags & CURSOR_SHOWING) != 0
    }

    pub(super) fn toggle(&mut self) {
        self.visible = !self.visible;
        crate::cursor::set_menu_open(self.visible);
        if self.visible {
            Self::unclip_cursor();
        }
        if self.cfg.debug {
            crate::log!("[menu] {}", if self.visible { "shown" } else { "hidden" });
        }
    }

    /// One frame's worth of file watching, for both stores.
    /// Is a DLL of this file name loaded in the game process? Asking the
    /// loader is the honest check: a file sitting in bin64 that failed to load
    /// (wrong build, missing loader) is not installed in any useful sense.
    pub(super) fn module_loaded(name: &str) -> bool {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 buffer that outlives the
        // call; GetModuleHandleW only reads it and returns null when no such
        // module is loaded, without taking a reference.
        let h =
            unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(wide.as_ptr()) };
        !h.is_null()
    }

    /// Once a second: which of the sections' plugins are actually present.
    /// A section whose schema names no `Module` is always treated as loaded.
    pub(super) fn poll_plugins(&mut self, now: Instant) {
        if self.last_plugin_poll.is_some_and(|t| now.duration_since(t) < PLUGIN_POLL) {
            return;
        }
        self.last_plugin_poll = Some(now);
        for entry in &mut self.sections {
            // Cloned rather than borrowed so the flag beside it can be written
            // in the same breath; it is one small string a second.
            let Some(module) = entry.store.model.section.module.clone() else { continue };
            let loaded = Self::module_loaded(&module);
            if loaded != entry.loaded {
                crate::log!("[menu] {module} is {}", if loaded { "loaded" } else { "not loaded" });
            }
            entry.loaded = loaded;
        }
    }

    /// Clean sections share one observation of the ini for this frame.
    pub(super) fn poll_files(&mut self, now: Instant) {
        let debug = self.cfg.debug;
        let mut file = FilePoll::default();
        for entry in &mut self.sections {
            if entry.store.poll_shared(now, &mut file) && debug {
                crate::log!(
                    "[ini] {} changed on disk, [{}] refreshed",
                    entry.store.file_name(),
                    entry.ini_section()
                );
            }
        }
    }

    /// End of frame: write back whatever the widgets changed.
    pub(super) fn flush_files(&mut self, now: Instant, released: bool) {
        let debug = self.cfg.debug;
        for entry in &mut self.sections {
            let outcome = entry.store.flush(now, released);
            let name = entry.store.file_name();
            match outcome {
                Some(Flushed::Wrote) if debug => {
                    crate::log!(
                        "[ini] wrote [{}] into {name}",
                        entry.store.model.section.ini_section
                    );
                }
                Some(Flushed::Created) => {
                    crate::log!("[ini] {name} was missing; created it");
                }
                Some(Flushed::Failed) => {
                    // The store already put the reason in its status line; log
                    // it once here so a bug report carries it too.
                    let status = entry.store.status.as_deref().unwrap_or(name);
                    crate::log!("[ini] {status}");
                }
                _ => {}
            }
        }
    }
}
