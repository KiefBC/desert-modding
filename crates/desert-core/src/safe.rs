//! Guarded reads of arbitrary game memory.
//!
//! Every read goes through `ReadProcessMemory` on our own process. Unlike a
//! direct dereference guarded by `VirtualQuery`, this cannot fault: if any byte
//! of the range is unmapped at the moment of the copy, the call fails and we
//! return `None`. That closes the race that killed the game during loading,
//! when heap pages vanish between a check and the read. No caching: the answer
//! is only valid for the instant of the call.

use std::ffi::c_void;

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const USER_MAX: usize = 0x7FFF_FFFF_FFFF;

/// Copy `buf.len()` bytes from `addr`. All-or-nothing.
pub fn read_into(addr: usize, buf: &mut [u8]) -> bool {
    if buf.is_empty() {
        return true;
    }
    if addr < 0x10000 || addr.checked_add(buf.len()).is_none_or(|e| e > USER_MAX) {
        return false;
    }
    let mut got: usize = 0;
    // SAFETY: the pseudo-handle GetCurrentProcess returns always names this
    // process, cannot fail and must not be closed. `buf` is a live `&mut [u8]`,
    // so its pointer and `buf.len()` describe exactly the bytes we own and are
    // allowed to overwrite; `addr` was range-checked above and is only ever
    // dereferenced by the kernel, which reports an unmapped page as a failed
    // call instead of faulting in our thread.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            addr as *const c_void,
            buf.as_mut_ptr() as *mut c_void,
            buf.len(),
            &mut got,
        )
    };
    ok != 0 && got == buf.len()
}

/// True if `[addr, addr+len)` can be read right now.
pub fn readable(addr: usize, len: usize) -> bool {
    if len == 0 {
        return (0x10000..USER_MAX).contains(&addr);
    }
    if addr < 0x10000 || addr.checked_add(len).is_none_or(|e| e > USER_MAX) {
        return false;
    }
    // Probe page by page so a huge range does not need a huge buffer.
    let mut probe = [0u8; 8];
    let mut cur = addr;
    let end = addr + len;
    loop {
        let want = end.saturating_sub(cur).min(probe.len());
        let Some(chunk) = probe.get_mut(..want) else { return false };
        if !read_into(cur, chunk) {
            return false;
        }
        let next_page = (cur & !0xFFF) + 0x1000;
        if next_page >= end {
            // last partial page: check its tail too
            if end - 8 > cur && !read_into(end - 8, &mut probe) {
                return false;
            }
            return true;
        }
        cur = next_page;
    }
}

mod sealed {
    pub trait Sealed {}
}

/// Exactly the padding-free numeric values used in the game wire format.
/// In particular, Copy alone would also admit references, bools and enums.
pub trait Scalar: sealed::Sealed + Copy {
    type Bytes: Default + AsMut<[u8]> + AsRef<[u8]>;
    fn decode(bytes: Self::Bytes) -> Self;
    fn encode(self) -> Self::Bytes;
}

macro_rules! scalars {
    ($($t:ty),*) => {$(
        impl sealed::Sealed for $t {}
        impl Scalar for $t {
            type Bytes = [u8; size_of::<$t>()];
            fn decode(bytes: Self::Bytes) -> Self { Self::from_le_bytes(bytes) }
            fn encode(self) -> Self::Bytes { self.to_le_bytes() }
        }
    )*};
}
scalars!(u8, u16, u32, u64, i8, i16, i32, i64, usize, f32, f64);

pub fn read<T: Scalar>(addr: usize) -> Option<T> {
    let mut bytes = T::Bytes::default();
    read_into(addr, bytes.as_mut()).then(|| T::decode(bytes))
}

pub fn read_ptr(addr: usize) -> Option<usize> {
    read::<usize>(addr).filter(|&p| crate::manager::plausible(p))
}

/// Read a NUL-terminated ASCII string of at most `max` bytes.
pub fn read_cstr(addr: usize, max: usize) -> Option<String> {
    let mut buf = vec![0u8; max];
    // Whole-range copy first; if that crosses into an unmapped page, fall back
    // to a byte-by-byte read that stops at the first failure.
    let n = if read_into(addr, &mut buf) {
        max
    } else {
        let mut n = 0;
        let mut b = [0u8; 1];
        while n < max && addr.checked_add(n).is_some_and(|a| read_into(a, &mut b)) {
            let Some(slot) = buf.get_mut(n) else { break };
            *slot = b[0];
            n += 1;
            if b[0] == 0 {
                break;
            }
        }
        n
    };
    let mut out = Vec::new();
    for &b in buf.iter().take(n) {
        if b == 0 {
            break;
        }
        if !(0x20..0x7F).contains(&b) {
            return None;
        }
        out.push(b);
    }
    if out.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// Copy `buf` to `addr` in our own process through `WriteProcessMemory`, which
/// fails instead of faulting if the page is gone.
///
/// # Safety
/// The caller must own or have permission to modify the destination bytes
/// for this operation. Page accessibility alone does not establish this.
pub unsafe fn write_into(addr: usize, buf: &[u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
    if buf.is_empty() {
        return true;
    }
    if addr < 0x10000 || addr.checked_add(buf.len()).is_none_or(|e| e > USER_MAX) {
        return false;
    }
    let mut done: usize = 0;
    // SAFETY: as in `read_into`: the GetCurrentProcess pseudo-handle names this
    // process and needs no close, `buf` is a live `&[u8]` so its pointer and
    // length describe exactly the bytes the kernel may read, and `addr` was
    // range-checked above and is touched only by the kernel, which fails the
    // call rather than faulting if the destination page is gone.
    let ok = unsafe {
        WriteProcessMemory(
            GetCurrentProcess(),
            addr as *const c_void,
            buf.as_ptr() as *const c_void,
            buf.len(),
            &mut done,
        )
    };
    ok != 0 && done == buf.len()
}

/// # Safety
/// The destination must satisfy the contract of [write_into] for this scalar.
pub unsafe fn write<T: Scalar>(addr: usize, v: T) -> bool {
    // SAFETY: the caller guarantees the destination for exactly T's width.
    unsafe { write_into(addr, v.encode().as_ref()) }
}

/// Guard a related pair of numeric fields through both stores and recovery.
///
/// # Safety
/// The caller must identify both fields and supply a current owner check.
/// A loader with exclusive access to the source stream can use `|| true`.
pub unsafe fn write_range<T: Scalar + Ord>(
    addresses: (usize, usize),
    old: (T, T),
    new: (T, T),
    owned: impl Fn() -> bool,
) -> crate::range::Outcome {
    let (lo, hi) = addresses;
    if lo.checked_add(size_of::<T>()).is_none_or(|end| end > hi) {
        return crate::range::Outcome::Refused;
    }
    crate::range::update(old, new, || {
        if !owned() { return None; }
        Some((read(lo)?, read(hi)?))
    }, |bound, value| {
        if !owned() { return false; }
        let at = match bound {
            crate::range::Bound::Min => lo,
            crate::range::Bound::Max => hi,
        };
        // SAFETY: the caller identified both fields and ownership still holds.
        unsafe { write(at, value) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarded_range_rejects_lost_ownership_and_stale_pairs() {
        use crate::range::Outcome;
        let mut pair = [2u64, 3];
        let lo = pair.as_mut_ptr() as usize;
        let update = |old, owned| {
            // SAFETY: both fields are in the same live array for this test.
            unsafe { write_range((lo, lo + 8), old, (2u64, 6), || owned) }
        };
        assert_eq!(update((2, 3), false), Outcome::Refused);
        assert_eq!(update((1, 3), true), Outcome::Refused);
        assert_eq!(pair, [2, 3]);
        assert_eq!(update((2, 3), true), Outcome::Complete);
        assert_eq!(pair, [2, 6]);
    }

    #[test]
    fn guarded_scalar_round_trip() {
        let mut word = 0u64;
        let addr = (&raw mut word) as usize;
        // SAFETY: the destination is our own live u64.
        assert!(unsafe { write(addr, u64::MAX) });
        assert_eq!(read::<u64>(addr), Some(u64::MAX));
        assert_eq!(read::<u16>(usize::MAX), None);
    }
}
