//! In-process substitutes for the four game calls reached by the sweep.
//! No signatures, hooks or game executable. Check results outside the FFI calls.

use super::*;
use std::sync::atomic::AtomicUsize;

pub(in crate::looter) static PAYLOAD_DUMPS: AtomicUsize = AtomicUsize::new(0);
static TRUST: AtomicUsize = AtomicUsize::new(0);
static EVENT: AtomicUsize = AtomicUsize::new(0);
static DELIVERED: AtomicUsize = AtomicUsize::new(0);
static OWNED_TARGET: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn lookup(_: usize, id: u32, _: u32) -> usize {
    if id == 2073 { TRUST.load(Ordering::Relaxed) } else { 0 }
}
unsafe extern "system" fn prepare() -> usize { 0 }
unsafe extern "system" fn allocate(_: usize, size: u32) -> usize {
    if size > TRUST_PAYLOAD_SIZE as u32 { return 0; }
    EVENT.load(Ordering::Relaxed)
}
unsafe extern "system" fn enqueue(_: usize, event: usize, _: usize, _: u8) {
    DELIVERED.store(event, Ordering::Relaxed);
}
unsafe extern "system" fn owned(_: usize, _: usize, _: usize, _: usize, _: u32) -> u8 {
    u8::from(OWNED_TARGET.load(Ordering::Relaxed))
}

pub(in crate::looter) fn install(queue_slot: usize, event: usize, descriptor: usize) {
    let prep: PrepareFn = prepare;
    let alloc: AllocEventFn = allocate;
    let send: EnqueueFn = enqueue;
    let check: StealCheckFn = owned;
    EVENT.store(event, Ordering::Relaxed);
    API.set(EventApi {
        native: Some(super::super::native::EventIds { trust: Some(2073), ..Default::default() }),
        prepare: prep as usize, alloc_event: alloc as usize, enqueue: send as usize,
        queue_slot, steal_check: check as usize, steal_ctx: descriptor, desc_by_id: lookup as DescByIdFn as usize, desc_mask: 0,
    }).unwrap();
    let desc = |name: &str, id, payload_size| Descriptor {
        name: name.into(), id, ptr: descriptor, payload_size, dispatch: 1,
    };
    DESCRIPTOR.set(desc(PICKUP_DESCRIPTOR, 2062, 13)).unwrap();
    CATCH_DESCRIPTOR_SLOT.set(desc(CATCH_DESCRIPTOR, 2052, 8)).unwrap();
    SKIN_DESCRIPTOR_SLOT.set(desc(SKIN_DESCRIPTOR, 2026, 7)).unwrap();
    assert_eq!(sweep(false), None); // establish the simulated game thread
}

/// Return the actual payload the plugin passed to the enqueue stub.
pub(in crate::looter) fn sweep(is_owned: bool) -> Option<String> {
    OWNED_TARGET.store(is_owned, Ordering::Relaxed);
    let before = sent_count();
    // SAFETY: only called on the replay thread with all foreign calls replaced
    // by the typed stubs above. This and item are diagnostic values only.
    unsafe { on_sweep(0, 0, 0, 0) };
    let event = DELIVERED.swap(0, Ordering::Relaxed);
    assert_eq!(sent_count() - before, u32::from(event != 0));
    if event == 0 { return None; }
    assert_eq!(event, EVENT.load(Ordering::Relaxed));
    assert_eq!(safe::read::<u32>(event + 0x50), Some(0xA0100001));
    let size = safe::read::<u16>(event + 0x68).unwrap();
    assert!(matches!(size, 7 | 8 | 13));
    let mut bytes = vec![0; usize::from(size)];
    assert!(safe::read_into(safe::read_ptr(event + 0x70).unwrap(), &mut bytes));
    Some(hex(&bytes))
}

/// Observe the receipt window without synthesizing a receipt from the game.
pub(in crate::looter) fn skin_window() -> Option<(u32, bool, u8)> {
    SKIN_PENDING.lock().unwrap().as_ref().map(|p| (p.eid, p.body, p.cat))
}

pub(in crate::looter) fn trust_descriptor(descriptor: usize) {
    TRUST.store(descriptor, Ordering::Relaxed);
}

pub(in crate::looter) fn trust_sweep() -> Option<[u8; TRUST_PAYLOAD_SIZE]> {
    let before = sent_count();
    // SAFETY: all calls use the owned replay buffers and typed stubs above.
    unsafe { on_sweep(0, 0, 0, 0) };
    assert_eq!(sent_count(), before);
    let event = DELIVERED.swap(0, Ordering::Relaxed);
    if event == 0 { return None; }
    assert_eq!(safe::read::<u32>(event + 0x50), Some(0xA0100001));
    assert_eq!(safe::read_ptr(event + 0x60), Some(TRUST.load(Ordering::Relaxed)));
    assert_eq!(safe::read::<u16>(event + 0x68), Some(20));
    let mut bytes = [0; TRUST_PAYLOAD_SIZE];
    assert!(safe::read_into(safe::read_ptr(event + 0x70).unwrap(), &mut bytes));
    Some(bytes)
}
