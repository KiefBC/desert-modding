//! A physical click has exactly one source for the duration of menu capture.
//! A render-thread sample can precede the corresponding queued window message
//! by a frame, so merging both as rising edges can immediately undo a toggle.
use hudhook::windows::Win32::{
    Devices::HumanInterfaceDevice::{HID_USAGE_GENERIC_MOUSE, HID_USAGE_PAGE_GENERIC},
    UI::Input::{GetRegisteredRawInputDevices, RAWINPUTDEVICE, RIDEV_NOLEGACY},
};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Mouse {
    pending: VecDeque<[f32; 2]>,
    // Only populated when the application has suppressed window button events.
    polled_down: Option<bool>,
}

impl Mouse {
    pub(super) fn open(held: bool) -> Self {
        let mut devices = [RAWINPUTDEVICE::default(); 32];
        let mut count = devices.len() as u32;
        // SAFETY: the buffer holds count elements of exactly the reported size.
        // The query only reads the current process's device registrations.
        let written = unsafe {
            GetRegisteredRawInputDevices(
                Some(devices.as_mut_ptr()),
                &mut count,
                std::mem::size_of::<RAWINPUTDEVICE>() as u32,
            )
        };
        let raw_only = devices.get(..written as usize).is_some_and(|list| {
            list.iter().any(|d| {
                d.usUsagePage == HID_USAGE_PAGE_GENERIC
                    && d.usUsage == HID_USAGE_GENERIC_MOUSE
                    && d.dwFlags.contains(RIDEV_NOLEGACY)
            })
        });
        crate::log!("[menu] click source: {}", if raw_only { "poll" } else { "window" });
        Self::new(raw_only, held)
    }

    fn new(raw_only: bool, held: bool) -> Self {
        Self { pending: VecDeque::new(), polled_down: raw_only.then_some(held) }
    }

    pub(super) fn press(&mut self, lparam: isize) {
        if self.polled_down.is_none() {
            // WM_LBUTTONDOWN and WM_LBUTTONDBLCLK pack signed client coordinates.
            self.pending.push_back([lparam as i16 as f32, (lparam >> 16) as i16 as f32]);
        }
    }

    pub(super) fn next_press(&mut self, held: bool, cursor: [f32; 2]) -> Option<[f32; 2]> {
        if let Some(previous) = &mut self.polled_down {
            let edge = held && !*previous;
            *previous = held;
            return edge.then_some(cursor);
        }
        // Each queued press targets the location at the time of the click.
        // Deliver one per frame, even if two quick clicks arrived together.
        self.pending.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CURSOR: [f32; 2] = [300., 400.];
    const CLICK: isize = (110 << 16) | 42;

    #[test]
    fn poll_before_window_message_cannot_toggle_twice() {
        let mut mouse = Mouse::new(false, false);
        assert_eq!(mouse.next_press(true, CURSOR), None);
        mouse.press(CLICK);
        assert_eq!(mouse.next_press(true, CURSOR), Some([42., 110.]));
        assert_eq!(mouse.next_press(true, CURSOR), None);
        assert_eq!(mouse.next_press(false, CURSOR), None);
    }

    #[test]
    fn quick_clicks_keep_their_own_coordinates_after_release() {
        let mut mouse = Mouse::new(false, false);
        mouse.press(CLICK);
        mouse.press((27 << 16) | 0xffff);
        assert_eq!(mouse.next_press(false, CURSOR), Some([42., 110.]));
        assert_eq!(mouse.next_press(false, CURSOR), Some([-1., 27.]));
        assert_eq!(mouse.next_press(false, CURSOR), None);
    }

    #[test]
    fn raw_only_polls_once_per_press_and_ignores_a_held_button_on_open() {
        let mut mouse = Mouse::new(true, true);
        assert_eq!(mouse.next_press(true, CURSOR), None);
        assert_eq!(mouse.next_press(false, CURSOR), None);
        assert_eq!(mouse.next_press(true, CURSOR), Some(CURSOR));
        mouse.press(CLICK);
        assert_eq!(mouse.next_press(true, CURSOR), None);
        assert_eq!(mouse.next_press(false, CURSOR), None);
        assert_eq!(mouse.next_press(true, CURSOR), Some(CURSOR));
    }
}
