//! The game's main module metadata and a temporary, owned scan image.

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

use crate::pe::{self, Headers};

#[derive(Clone)]
pub struct MainModule {
    pub base: usize,
    pub size: usize,
    pub headers: Headers,
}

impl MainModule {
    pub fn locate() -> Option<MainModule> {
        // SAFETY: GetModuleHandleW(null) asks for the handle of the process's
        // own exe. It borrows no memory of ours, returns null on failure (checked
        // on the next line), and the handle it returns is not reference-counted,
        // so there is nothing to release.
        let base = unsafe { GetModuleHandleW(core::ptr::null()) } as usize;
        if base == 0 {
            return None;
        }
        let mut hdr = [0; 4096];
        crate::safe::read_into(base, &mut hdr).then_some(())?;
        let headers = pe::parse(&hdr)?;
        let size = headers.size_of_image as usize;
        base.checked_add(size)?;
        Some(MainModule { base, size, headers })
    }

    pub fn contains(&self, va: usize) -> bool {
        va.checked_sub(self.base).is_some_and(|rva| rva < self.size)
    }

    pub fn rva(&self, va: usize) -> usize {
        va.wrapping_sub(self.base)
    }
}

/// Both hook installers scan the same pre-install bytes. Workers retain only
/// the metadata afterwards. Writable globals must always be read afresh.
#[derive(Clone)]
pub struct ScanImage {
    module: MainModule,
    image: std::sync::Arc<Vec<u8>>,
}

impl std::ops::Deref for ScanImage {
    type Target = MainModule;
    fn deref(&self) -> &MainModule { &self.module }
}

impl ScanImage {
    pub fn capture() -> Option<Self> {
        let module = MainModule::locate()?;
        let mut image = Vec::new();
        image.try_reserve_exact(module.size).ok()?;
        image.resize(module.size, 0);
        crate::safe::read_into(module.base, image.get_mut(..4096)?).then_some(())?;
        for section in &module.headers.sections {
            // Discardable sections may have been unmapped by the loader.
            const READ: u32 = 0x4000_0000;
            const DISCARDABLE: u32 = 0x0200_0000;
            if section.characteristics & (READ | DISCARDABLE) != READ {
                continue;
            }
            let start = section.virtual_address as usize;
            let end = start.checked_add(section.virtual_size.max(section.raw_size) as usize)?;
            let buf = image.get_mut(start..end)?;
            crate::safe::read_into(module.base.checked_add(start)?, buf).then_some(())?;
        }
        Some(Self { module, image: std::sync::Arc::new(image) })
    }

    pub fn bytes(&self) -> &[u8] { &self.image }
    pub fn into_module(self) -> MainModule { self.module }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_owns_a_snapshot_of_this_test_executable() {
        let image = ScanImage::capture().expect("mapped test executable");
        assert!(image.bytes().starts_with(b"MZ"));
        assert_eq!(image.bytes().len(), image.size);
        let module = image.clone().into_module();
        assert!(module.contains(module.base));
        assert!(!module.contains(module.base + module.size));
    }
}
