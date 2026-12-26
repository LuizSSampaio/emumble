//! Strict FIFO lifecycle actor serializing `Connect`, `TofuDecision`, and `Disconnect`.

use std::sync::Arc;

use emumble_core::{AppEvent, ConnectionPhase, NoticeLevel};
use emumble_mumble::{MumbleClient, MumbleConnectRequest, TofuResolution};
use tokio::sync::{Notify, mpsc};

use crate::services::LiveServices;

use super::super::audio_ops::spawn_sync_audio_streams;
use super::super::waker::EventEmitter;

pub(in super::super) enum LifecycleJob {
    Connect {
        gen_id: u64,
        req: MumbleConnectRequest,
    },
    Tofu {
        gen_id: u64,
        decision: TofuResolution,
    },
    Disconnect {
        gen_id: u64,
    },
}

/// Strict FIFO lifecycle actor serializing `Connect`, `TofuDecision`, and `Disconnect`
/// so a prior `Disconnect` always finishes before a subsequent `Connect` starts.
#[derive(Debug, Default)]
pub(in super::super) struct LifecycleQueue {
    tx: Option<mpsc::UnboundedSender<LifecycleJob>>,
    cancel_notify: Arc<Notify>,
}

impl LifecycleQueue {
    pub(super) fn enqueue(
        &mut self,
        services: &LiveServices,
        events: &EventEmitter,
        job: LifecycleJob,
    ) {
        if self.tx.is_none() {
            let (tx, rx) = mpsc::unbounded_channel();
            let svc = services.clone();
            let ev = events.clone();
            let notify = Arc::clone(&self.cancel_notify);
            tokio::spawn(async move {
                run_lifecycle_worker(rx, svc, ev, notify).await;
            });
            self.tx = Some(tx);
        }
        self.cancel_notify.notify_waiters();
        if let Some(tx) = &self.tx {
            let _ = tx.send(job);
        }
    }

    pub(in super::super) fn shutdown(&mut self, services: &LiveServices) {
        let _ = services.next_lifecycle_gen();
        services.set_pending_connect(false);
        services.audio_bridge.set_active_bookmark_id(None);
        self.cancel_notify.notify_waiters();
        self.tx = None;
    }
}

async fn wait_until_stale(services: &LiveServices, notify: &Notify, gen_id: u64) {
    loop {
        let notified = notify.notified();
        if services.current_lifecycle_gen() != gen_id {
            return;
        }
        notified.await;
    }
}

async fn run_lifecycle_worker(
    mut rx: mpsc::UnboundedReceiver<LifecycleJob>,
    services: LiveServices,
    events: EventEmitter,
    cancel_notify: Arc<Notify>,
) {
    while let Some(job) = rx.recv().await {
        match job {
            LifecycleJob::Connect { gen_id, req } => {
                if services.current_lifecycle_gen() != gen_id {
                    continue;
                }
                let res = tokio::select! {
                    biased;
                    () = wait_until_stale(&services, &cancel_notify, gen_id) => continue,
                    res = MumbleClient::connect(&*services.mumble, req) => res,
                };
                if services.current_lifecycle_gen() == gen_id
                    && res.is_err()
                    && services.mumble.phase() == ConnectionPhase::Disconnected
                {
                    services.set_pending_connect(false);
                    services.audio_bridge.set_active_bookmark_id(None);
                }
            }
            LifecycleJob::Tofu { gen_id, decision } => {
                if services.current_lifecycle_gen() != gen_id {
                    continue;
                }
                let res = tokio::select! {
                    biased;
                    () = wait_until_stale(&services, &cancel_notify, gen_id) => continue,
                    res = MumbleClient::resolve_tofu(&*services.mumble, decision) => res,
                };
                if let Err(err) = res {
                    let msg = err.to_string();
                    if !msg.contains("TOFU verification required")
                        && !msg.contains("TOFU certificate rejected")
                    {
                        events.emit(AppEvent::Notification {
                            level: NoticeLevel::Error,
                            message: msg,
                        });
                    }
                    if services.current_lifecycle_gen() == gen_id
                        && services.mumble.phase() == ConnectionPhase::Disconnected
                    {
                        services.set_pending_connect(false);
                        services.audio_bridge.set_active_bookmark_id(None);
                    }
                }
            }
            LifecycleJob::Disconnect { gen_id } => {
                if let Err(err) = MumbleClient::disconnect(&*services.mumble).await {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: err.to_string(),
                    });
                }
                if services.current_lifecycle_gen() == gen_id {
                    spawn_sync_audio_streams(&services, &events);
                }
            }
        }
    }
}
