//! Off-thread global shortcut registration worker for Wayland portal safety.

use std::sync::{Arc, Mutex};

use emumble_audio::AudioEngine;
use emumble_core::PttRegistrationStatusDto;
use rune::{Shortcut, ShortcutError, ShortcutId, ShortcutPhase};

use super::PttInner;
use super::host::ShortcutHost;

const PTT_PORTAL_ID: &str = "emumble-ptt";
const PTT_PORTAL_DESCRIPTION: &str = "Push-to-Talk";

pub(super) enum WorkerJob {
    Register {
        generation: u64,
        old_id: Option<ShortcutId>,
        shortcut: Shortcut,
        display_str: String,
    },
    Unregister {
        id: ShortcutId,
    },
}

pub(super) fn run_worker_job(
    job: WorkerJob,
    host: &Arc<dyn ShortcutHost>,
    audio: &Arc<dyn AudioEngine>,
    on_status: &Arc<dyn Fn(PttRegistrationStatusDto) + Send + Sync>,
    inner: &Arc<Mutex<PttInner>>,
) {
    match job {
        WorkerJob::Unregister { id } => {
            let _ = host.unregister_shortcut(id);
        }
        WorkerJob::Register {
            generation,
            old_id,
            shortcut,
            display_str,
        } => {
            if let Some(id) = old_id {
                let _ = host.unregister_shortcut(id);
            }
            {
                let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.shut_down || guard.generation != generation {
                    return;
                }
            }
            let cb_inner = Arc::clone(inner);
            let cb_audio = Arc::clone(audio);
            let phase_cb: Arc<dyn Fn(ShortcutPhase) + Send + Sync> = Arc::new(move |phase| {
                let mut guard = cb_inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.shut_down || guard.generation != generation {
                    return;
                }
                guard.global_held = matches!(phase, ShortcutPhase::Pressed);
                let active = guard.global_held || guard.fallback_held;
                let _ = cb_audio.set_ptt_active(active);
            });

            let reg_res = host.register_hold_shortcut_named(
                shortcut,
                PTT_PORTAL_ID,
                PTT_PORTAL_DESCRIPTION,
                phase_cb,
            );

            let mut stale_id = None;
            let status_to_emit = {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.shut_down || guard.generation != generation {
                    if let Ok(id) = reg_res {
                        stale_id = Some(id);
                    }
                    None
                } else {
                    let status = map_registration_result(&mut guard, reg_res, display_str);
                    guard.status = status.clone();
                    Some(status)
                }
            };
            if let Some(id) = stale_id {
                let _ = host.unregister_shortcut(id);
            }
            if let Some(status) = status_to_emit {
                on_status(status);
            }
        }
    }
}

fn map_registration_result(
    guard: &mut PttInner,
    reg_res: Result<ShortcutId, ShortcutError>,
    display_str: String,
) -> PttRegistrationStatusDto {
    match reg_res {
        Ok(id) => {
            guard.active_id = Some(id);
            PttRegistrationStatusDto::Active {
                shortcut: display_str,
                global: true,
            }
        }
        Err(ShortcutError::Unsupported) => PttRegistrationStatusDto::PortalUnsupported {
            shortcut: display_str,
            reason: ShortcutError::Unsupported.to_string(),
        },
        Err(ShortcutError::PermissionDenied) => PttRegistrationStatusDto::PortalDenied {
            shortcut: display_str,
            reason: ShortcutError::PermissionDenied.to_string(),
        },
        Err(err) => PttRegistrationStatusDto::Error {
            shortcut: display_str,
            reason: err.to_string(),
        },
    }
}
