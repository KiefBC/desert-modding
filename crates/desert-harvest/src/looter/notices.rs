//! Alternative receipt source for builds without the named event descriptor.
//! The HUD gate copies scalars only. Resolve the item key and update the
//! optional yield cache on the worker, independently of HUD visibility.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, OnceLock};
use std::time::Instant;
use super::{events, itemlog, payload};

const CAPACITY: usize = 64;
static TX: OnceLock<mpsc::SyncSender<Notice>> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
static DROPPED: AtomicU64 = AtomicU64::new(0);

struct Notice {
    at: Instant,
    index: u16,
    count: u32,
    source: u16,
}

pub(crate) struct Inbox(mpsc::Receiver<Notice>);

pub(crate) fn listen() -> Option<Inbox> {
    let (tx, rx) = mpsc::sync_channel(CAPACITY);
    TX.set(tx).ok()?;
    Some(Inbox(rx))
}

pub(crate) fn available() -> bool { TX.get().is_some() }

pub(crate) fn enable(enabled: bool) {
    ENABLED.store(enabled, Ordering::Release);
}

/// Called before the HUD filter, including when the display tier is zero.
/// The handler itself ignores sources 7 and 0x18. Never keep a grant pointer.
pub(super) fn observe(grant: usize, source: u16) {
    if !ENABLED.load(Ordering::Acquire) || matches!(source, 7 | 0x18) { return; }
    let Some(tx) = TX.get() else { return };
    let at = Instant::now();
    let Some(addr) = grant.checked_add(itemlog::GRANT_INDEX) else { return };
    let mut data = [0; 16];
    if !crate::safe::read_into(addr, &mut data) { return; }
    let Some((index, count)) = payload::notice_fields(&data) else { return };
    if tx.try_send(Notice { at, index, count, source }).is_err() {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

impl Inbox {
    pub(crate) fn drain(&self) {
        for n in self.0.try_iter().take(CAPACITY) {
            if !ENABLED.load(Ordering::Acquire) { continue; }
            let Some(key) = super::tables::item_key(n.index).filter(|k| *k != 0) else { continue };
            // 0x1C is the gather source in the recorded Marigold, Hellebore
            // and firewood notifications. Catches and loose items differ.
            events::received(key, n.count, n.at, n.source == 0x1c);
        }
        let lost = DROPPED.swap(0, Ordering::Relaxed);
        if lost != 0 { crate::log!("[recv] dropped {lost} item notifications (queue full)"); }
    }
}
