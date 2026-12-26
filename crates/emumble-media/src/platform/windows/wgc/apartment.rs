//! WinRT apartment RAII guard, signaling condvar, and CPU mapped texture copy.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

use emumble_core::error::EmumbleError;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct3D11::D3D11_MAPPED_SUBRESOURCE;
#[cfg(target_os = "windows")]
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

use crate::traits::MediaError;

/// RAII guard for WinRT multithreaded apartment initialization.
pub struct WinRtApartmentGuard {
    should_uninit: bool,
}

impl WinRtApartmentGuard {
    #[cfg(target_os = "windows")]
    pub fn init_mta() -> Result<Self, EmumbleError> {
        // SAFETY: initializes WinRT MTA on the worker thread.
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => Ok(Self {
                should_uninit: true,
            }),
            Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self {
                should_uninit: false,
            }),
            Err(err) => {
                Err(MediaError::BackendUnavailable(format!("RoInitialize failed: {err}")).into())
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WinRtApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: pairs with successful `RoInitialize` on the same thread.
            unsafe {
                RoUninitialize();
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub(super) struct SignalPair {
    ready: Mutex<bool>,
    cv: Condvar,
}

#[cfg(target_os = "windows")]
impl SignalPair {
    pub(super) fn new() -> Self {
        Self {
            ready: Mutex::new(false),
            cv: Condvar::new(),
        }
    }

    pub(super) fn notify(&self) {
        let mut guard = self.ready.lock().expect("wgc signal lock");
        *guard = true;
        self.cv.notify_all();
    }

    pub(super) fn wait_timeout(&self, dur: Duration) {
        let mut guard = self.ready.lock().expect("wgc signal lock");
        if !*guard {
            let (new_guard, _) = self.cv.wait_timeout(guard, dur).expect("wgc condvar wait");
            guard = new_guard;
        }
        *guard = false;
    }
}

#[cfg(target_os = "windows")]
pub(super) fn copy_wgc_mapped_bgra(
    mapped: &D3D11_MAPPED_SUBRESOURCE,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, EmumbleError> {
    let row_bytes = (width as usize) * 4;
    let pitch = mapped.RowPitch as usize;
    if mapped.pData.is_null() || pitch < row_bytes {
        return Err(MediaError::InvalidFrame("invalid WGC mapped row pitch".to_owned()).into());
    }
    let mut out = vec![0u8; row_bytes * (height as usize)];
    let base = mapped.pData.cast::<u8>();
    for y in 0..height as usize {
        // SAFETY: `base` points to `height` rows of `pitch >= row_bytes` bytes while mapped.
        let src_row = unsafe { std::slice::from_raw_parts(base.add(y * pitch), row_bytes) };
        out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src_row);
    }
    Ok(out)
}
