//! COM MTA initialization guard and WASAPI `IMMNotificationClient` default-device watcher.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wasapi::{DeviceEnumerator, DeviceEventCallbacks, DeviceEventRegistration, Direction, Role};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use crate::traits::MediaError;

/// RAII guard initializing COM (`COINIT_MULTITHREADED`) and uninitializing on drop if owned.
#[cfg(target_os = "windows")]
pub(super) struct ComGuard {
    should_uninit: bool,
}

#[cfg(target_os = "windows")]
impl ComGuard {
    /// Initializes COM in multithreaded apartment mode, treating `RPC_E_CHANGED_MODE` as non-fatal.
    pub(super) fn init_mta() -> Result<Self, MediaError> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(MediaError::BackendUnavailable(format!(
                "CoInitializeEx(COINIT_MULTITHREADED) failed: {hr:?}"
            )))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Shared signal updated by `IMMNotificationClient::OnDefaultDeviceChanged`.
#[derive(Clone, Default)]
pub(super) struct DefaultDeviceSignal {
    changed: Arc<AtomicBool>,
    latest_id: Arc<Mutex<Option<String>>>,
}

impl DefaultDeviceSignal {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn take_changed(&self) -> Option<Option<String>> {
        if self.changed.swap(false, Ordering::AcqRel) {
            let id = self.latest_id.lock().ok().and_then(|g| g.clone());
            Some(id)
        } else {
            None
        }
    }
}

/// Registers an `IMMNotificationClient` watching default `Direction::Render` endpoint changes.
pub(super) fn register_default_render_notifier(
    enumerator: &DeviceEnumerator,
    signal: DefaultDeviceSignal,
) -> Option<DeviceEventRegistration> {
    let mut callbacks = DeviceEventCallbacks::new();
    callbacks.set_default_device_callback(move |direction, role, device_id| {
        if direction == Direction::Render && matches!(role, Role::Console | Role::Multimedia) {
            if let Ok(mut guard) = signal.latest_id.lock() {
                *guard = device_id;
            }
            signal.changed.store(true, Ordering::Release);
        }
    });
    enumerator.register_notification_callback(callbacks).ok()
}
