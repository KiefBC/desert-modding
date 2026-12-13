//! Read the game's local, single-row pickup transaction on its own thread.
//! Nothing here touches the bag, the scene actor, or the later HUD notice.
use std::sync::atomic::{AtomicU32, Ordering};
use crate::looter::{game, native, payload, tables};
use crate::{hook, module::ScanImage, safe, trampoline};

static RATE: AtomicU32 = AtomicU32::new(1);
static LOGGED: AtomicU32 = AtomicU32::new(0);

pub(crate) fn publish(cfg: &crate::config::Config) {
    RATE.store(super::multiplier(cfg), Ordering::Relaxed);
}

fn fresh_item(instance: usize) -> Option<(u16, u32)> {
    let mut header = [0u8; 24];
    if !safe::read_into(instance, &mut header) || header.get(..8)? != u64::MAX.to_le_bytes() {
        return None;
    }
    payload::notice_fields(header.get(8..)?)
}

/// # Safety
/// The verified pickup handler must own the local vector and its deep copy
/// exclusively for this call. Tests supply owned buffers of the same shape.
unsafe fn apply(frame: usize, rate: u32, key_for: impl FnOnce(u16) -> Option<u32>) -> Option<(u32, u32, u32)> {
    // The alternate path returns the original to its caller without granting.
    if rate <= 1 || safe::read::<u8>(frame.checked_add(0x40)?)? == 0 { return None; }
    let row = frame.checked_add(0x140)?;
    if safe::read_ptr(frame.checked_add(0x130)?)? != row
        || safe::read::<u32>(frame.checked_add(0x138)?)? != 1
        || safe::read::<u32>(frame.checked_add(0x13c)?)? != 2
        || safe::read::<u8>(row)? != 0 { return None; }

    // The copy helper resets *every* copy's UID. Only the original
    // distinguishes fresh world loot (source 0x20) from re-pickups (9).
    let owner = safe::read_ptr(frame.checked_add(0x3c8)?)?;
    let original = safe::read_ptr(owner)?;
    let copy = safe::read_ptr(row.checked_add(0x30)?)?;
    if copy.abs_diff(original) < 0xc8 || !copy.is_multiple_of(8) { return None; }
    let (idx, before) = fresh_item(original)?;
    if fresh_item(copy)? != (idx, before) { return None; }
    let key = key_for(idx)?;
    let after = super::scaled(key, before, rate)?;
    // SAFETY: the callback owns this grant's separate copy for this call.
    // Its 64-bit count matched the original and only this field is changed.
    unsafe { safe::write(copy.checked_add(0x10)?, i64::from(after)) }.then_some((key, before, after))
}

/// # Safety
/// Only the pickup site's trampoline may supply this live frame pointer.
unsafe extern "system" fn on_pickup(frame: usize) -> u32 {
    let rate = RATE.load(Ordering::Relaxed);
    // SAFETY: the verified site runs after the copy and before inventory processing.
    if let Some((key, old, new)) = unsafe { apply(frame, rate, tables::item_key) } {
        if LOGGED.fetch_add(1, Ordering::Relaxed) < 100 {
            crate::log!("[ground] item {key} grant {old} -> {new} ({rate}x)");
        }
    }
    0 // count_hook_stub writes r8d, which is dead at this site.
}

pub(crate) fn install(module: &ScanImage, anchors: &game::Anchors) {
    let hit = |name: &str| anchors.get(name)?.checked_sub(module.base);
    let Some(site) = native::ground_site(module.bytes(), hit) else {
        crate::log!("[ground] pickup layout unverified, leaving vanilla");
        return;
    };
    let Some(target) = module.base.checked_add(site) else { return };
    let mut replay = [0; native::GROUND_REPLAY.len()];
    if !safe::read_into(target, &mut replay) || replay != native::GROUND_REPLAY {
        crate::log!("[ground] pickup code changed, leaving vanilla");
        return;
    }
    let Some(resume) = target.checked_add(replay.len()) else { return };
    let callback: hook::CountCallback = on_pickup;
    let stub = trampoline::count_hook_stub(callback as usize, resume, &replay, 5); // rbp
    // SAFETY: startup only. The adjacent call has returned, rsp is aligned,
    // no volatile register or flags are live, no branch enters the four
    // position-independent instructions, and the stub replays all four.
    match unsafe { hook::install_raw(target, replay.len(), &stub) } {
        Ok(_) => crate::log!("[ground] pickup grant +0x{site:X} installed"),
        Err(e) => crate::log!("[ground] hook refused: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_fresh_copy_changes_even_after_a_failed_pickup() {
        let mut original = [0u64; 25];
        original[..3].copy_from_slice(&[u64::MAX, 1338, 1]);
        let mut copy = original;
        let mut frame = [0usize; 128];
        frame[0x40 / 8] = 1;
        frame[0x130 / 8] = frame.as_ptr() as usize + 0x140;
        frame[0x138 / 8] = 2usize << 32 | 1;
        frame[0x170 / 8] = copy.as_mut_ptr() as usize;
        frame[0x3c8 / 8] = frame.as_ptr() as usize + 0x380;
        frame[0x380 / 8] = original.as_ptr() as usize;
        let run = |f: &[usize], rate| {
            // SAFETY: f and both 0xc8-byte items belong to this test and outlive the call.
            unsafe { apply(f.as_ptr() as usize, rate, |i| (i == 1338).then_some(710001)) }
        };
        assert_eq!(run(&frame, 1), None);
        assert_eq!(run(&frame, 10), Some((710001, 1, 10)));
        assert_eq!(copy[2], 10);
        assert_eq!(original[2], 1);
        assert_eq!(run(&frame, 10), None);
        copy = original;
        assert_eq!(run(&frame, 10), Some((710001, 1, 10)));
        assert_eq!(copy[2], 10);
        copy = original;
        original[0] = 42;
        assert_eq!(run(&frame, 10), None);
        original[0] = u64::MAX;
        copy[1] += 1;
        assert_eq!(run(&frame, 10), None);
        copy[1] -= 1;
        for (off, bad) in [(0x40, 0), (0x130, 0), (0x138, 2), (0x140, 1), (0x170, 1),
                           (0x170, original.as_ptr() as usize), (0x3c8, 1)] {
            let old = frame[off / 8];
            frame[off / 8] = bad;
            assert_eq!(run(&frame, 10), None);
            frame[off / 8] = old;
        }
        assert_eq!(copy, original);
    }
}
