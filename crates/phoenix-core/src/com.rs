//! COM apartment for the calling thread, released on drop.

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

pub(crate) struct Apartment {
    initialized: bool,
}

impl Apartment {
    /// Joins a single-threaded apartment; when the thread already has another
    /// apartment, COM calls still work there and nothing is released on drop.
    pub(crate) fn enter() -> Self {
        // SAFETY: balanced by CoUninitialize in Drop when this call succeeded.
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        Self { initialized }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: matches the successful CoInitializeEx in `enter`.
            unsafe { CoUninitialize() };
        }
    }
}
