//! Push-to-Talk global shortcut controller with off-thread portal registration and
//! in-window fallback when global shortcuts are unavailable or declined.

mod fallback;
mod host;
mod worker;

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use emumble_audio::AudioEngine;
use emumble_core::PttRegistrationStatusDto;
use rune::{KeyEvent, Shortcut, ShortcutId, Tx};

pub use host::{NoopShortcutHost, RuneShortcutHost, ShortcutHost};
use worker::{WorkerJob, run_worker_job};

#[derive(Debug, Default)]
pub(super) struct PttInner {
    generation: u64,
    desired_shortcut: Option<String>,
    parsed_shortcut: Option<Shortcut>,
    active_id: Option<ShortcutId>,
    status: PttRegistrationStatusDto,
    global_held: bool,
    fallback_held: bool,
    shut_down: bool,
}

/// Manages global hold-to-talk registration (off-thread for Wayland portal safety) and
/// automatic in-window key-capture fallback when global shortcuts are unavailable or denied.
pub struct PttController {
    host: Arc<dyn ShortcutHost>,
    audio: Arc<dyn AudioEngine>,
    on_status: Arc<dyn Fn(PttRegistrationStatusDto) + Send + Sync>,
    inner: Arc<Mutex<PttInner>>,
    worker_tx: Mutex<Option<Sender<WorkerJob>>>,
}

impl PttController {
    /// Creates a new [`PttController`] wired to `host`, `audio`, and `on_status`.
    pub fn new(
        host: Arc<dyn ShortcutHost>,
        audio: Arc<dyn AudioEngine>,
        on_status: Arc<dyn Fn(PttRegistrationStatusDto) + Send + Sync>,
    ) -> Self {
        let inner = Arc::new(Mutex::new(PttInner::default()));
        let (tx, rx) = mpsc::channel::<WorkerJob>();
        let worker_host = Arc::clone(&host);
        let worker_audio = Arc::clone(&audio);
        let worker_on_status = Arc::clone(&on_status);
        let worker_inner = Arc::clone(&inner);

        let _ = thread::Builder::new()
            .name("emumble-ptt-reg".to_owned())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    run_worker_job(
                        job,
                        &worker_host,
                        &worker_audio,
                        &worker_on_status,
                        &worker_inner,
                    );
                }
            });

        Self {
            host,
            audio,
            on_status,
            inner,
            worker_tx: Mutex::new(Some(tx)),
        }
    }

    /// Returns the latest [`PttRegistrationStatusDto`].
    pub fn status(&self) -> PttRegistrationStatusDto {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
            .clone()
    }

    /// Returns `true` when in-window key capture fallback should handle PTT keys.
    pub fn is_fallback_active(&self) -> bool {
        !matches!(
            self.status(),
            PttRegistrationStatusDto::Active { global: true, .. }
        )
    }

    /// Updates the desired PTT shortcut (`None` or blank unbinds). Offloads portal
    /// registration onto the dedicated worker thread so the UI loop never blocks.
    pub fn set_shortcut(&self, shortcut: Option<String>) {
        let normalized = shortcut
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let (job, status_to_emit) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.shut_down || guard.desired_shortcut == normalized {
                return;
            }
            guard.desired_shortcut = normalized.clone();
            guard.generation = guard.generation.saturating_add(1);
            let gen_id = guard.generation;
            let old_id = guard.active_id.take();
            guard.global_held = false;
            guard.fallback_held = false;
            let _ = self.audio.set_ptt_active(false);

            match normalized {
                None => {
                    guard.parsed_shortcut = None;
                    guard.status = PttRegistrationStatusDto::Unbound;
                    (
                        old_id.map(|id| WorkerJob::Unregister { id }),
                        Some(guard.status.clone()),
                    )
                }
                Some(raw) => match raw.parse::<Shortcut>() {
                    Err(err) => {
                        guard.parsed_shortcut = None;
                        guard.status = PttRegistrationStatusDto::Error {
                            shortcut: raw,
                            reason: err.to_string(),
                        };
                        (
                            old_id.map(|id| WorkerJob::Unregister { id }),
                            Some(guard.status.clone()),
                        )
                    }
                    Ok(parsed) => {
                        guard.parsed_shortcut = Some(parsed.clone());
                        if self.host.is_headless() {
                            guard.status = PttRegistrationStatusDto::Unbound;
                            (
                                old_id.map(|id| WorkerJob::Unregister { id }),
                                Some(guard.status.clone()),
                            )
                        } else {
                            let display_str = parsed.to_string();
                            guard.status = PttRegistrationStatusDto::PendingPortal {
                                shortcut: display_str.clone(),
                            };
                            (
                                Some(WorkerJob::Register {
                                    generation: gen_id,
                                    old_id,
                                    shortcut: parsed,
                                    display_str,
                                }),
                                Some(guard.status.clone()),
                            )
                        }
                    }
                },
            }
        };

        if let Some(status) = status_to_emit {
            (self.on_status)(status);
        }
        if let Some(job) = job
            && let Some(tx) = self
                .worker_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
        {
            let _ = tx.send(job);
        }
    }

    /// Handles a window key-down event when global shortcuts are inactive.
    pub fn handle_key_down(&self, ev: &KeyEvent, tx: &Tx) -> bool {
        self.handle_key_event_down(
            ev,
            tx.key_base(),
            tx.physical_key(),
            Some(tx.key_modifier_state()),
            tx.key_platform(),
            tx.text_focused(),
        )
    }

    /// Handles a window key-up event when fallback PTT is currently held.
    pub fn handle_key_up(&self, ev: &KeyEvent, tx: &Tx) -> bool {
        self.handle_key_event_up(
            ev,
            tx.key_base(),
            tx.physical_key(),
            Some(tx.key_modifier_state()),
            tx.key_platform(),
        )
    }

    /// Unregisters any active global shortcut, clears PTT active state, and stops the worker.
    pub fn shutdown(&self) {
        let active_id = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.shut_down = true;
            guard.generation = guard.generation.saturating_add(1);
            guard.global_held = false;
            guard.fallback_held = false;
            guard.status = PttRegistrationStatusDto::Unbound;
            guard.active_id.take()
        };
        let _ = self.audio.set_ptt_active(false);
        if let Some(id) = active_id {
            let _ = self.host.unregister_shortcut(id);
        }
        let _ = self
            .worker_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}

impl Drop for PttController {
    fn drop(&mut self) {
        self.shutdown();
    }
}
