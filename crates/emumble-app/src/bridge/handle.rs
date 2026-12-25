//! Cloneable UI-facing handle for sending commands and draining queued events.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::{AppEvent, BackendCommand, NoticeLevel, UiWaker};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};

use crate::state::AppState;

use super::BridgeError;
use super::waker::{WakeSync, WakerSlot, is_in_waker_callback};

pub(super) struct BridgeHandleParts {
    pub(super) cmd_tx: mpsc::Sender<BackendCommand>,
    pub(super) event_rx: mpsc::Receiver<AppEvent>,
    pub(super) shutdown_tx: watch::Sender<bool>,
    pub(super) accepting_commands: Arc<AtomicBool>,
    pub(super) closed: Arc<AtomicBool>,
    pub(super) waker: WakerSlot,
    pub(super) total_dropped: Arc<AtomicU64>,
    pub(super) unreported_dropped: Arc<AtomicU64>,
    pub(super) wake_sync: Arc<WakeSync>,
    pub(super) command_capacity: usize,
    pub(super) event_capacity: usize,
}

/// Cloneable UI-facing handle for sending commands and draining queued [`AppEvent`]s.
#[derive(Clone)]
pub struct BridgeHandle {
    cmd_tx: mpsc::Sender<BackendCommand>,
    event_rx: Arc<Mutex<mpsc::Receiver<AppEvent>>>,
    shutdown_tx: watch::Sender<bool>,
    accepting_commands: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    waker: WakerSlot,
    total_dropped: Arc<AtomicU64>,
    unreported_dropped: Arc<AtomicU64>,
    wake_sync: Arc<WakeSync>,
    command_capacity: usize,
    event_capacity: usize,
}

impl fmt::Debug for BridgeHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BridgeHandle")
            .field("closed", &self.is_closed())
            .field("dropped_events", &self.dropped_events())
            .field("command_capacity", &self.command_capacity)
            .field("event_capacity", &self.event_capacity)
            .finish()
    }
}

impl BridgeHandle {
    pub(super) fn from_parts(parts: BridgeHandleParts) -> Self {
        Self {
            cmd_tx: parts.cmd_tx,
            event_rx: Arc::new(Mutex::new(parts.event_rx)),
            shutdown_tx: parts.shutdown_tx,
            accepting_commands: parts.accepting_commands,
            closed: parts.closed,
            waker: parts.waker,
            total_dropped: parts.total_dropped,
            unreported_dropped: parts.unreported_dropped,
            wake_sync: parts.wake_sync,
            command_capacity: parts.command_capacity,
            event_capacity: parts.event_capacity,
        }
    }

    pub(super) fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    /// Sends a command to the backend coordinator without blocking the UI thread.
    pub fn send_command(&self, cmd: BackendCommand) -> Result<(), BridgeError> {
        if !self.accepting_commands.load(Ordering::Acquire) {
            return Err(BridgeError::Closed);
        }

        let is_shutdown = matches!(cmd, BackendCommand::Shutdown);
        match self.cmd_tx.try_send(cmd) {
            Ok(()) => {
                if is_shutdown {
                    self.accepting_commands.store(false, Ordering::Release);
                }
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err(BridgeError::QueueFull),
            Err(TrySendError::Closed(_)) => {
                self.accepting_commands.store(false, Ordering::Release);
                Err(BridgeError::Closed)
            }
        }
    }

    /// Drains up to `event_capacity` queued events into `state` without holding locks while
    /// updating UI state or invoking the waker. Returns `true` if the UI should redraw.
    pub fn drain_events(&self, state: &mut AppState) -> bool {
        let (batch, hit_cap) = self.pop_batch();

        let mut changed = false;
        for event in batch {
            changed |= state.apply_event(event);
        }

        let dropped = self.unreported_dropped.swap(0, Ordering::AcqRel);
        if dropped > 0 {
            state.push_notification(
                NoticeLevel::Warning,
                format!("{dropped} backend event(s) dropped because the UI event queue was full."),
            );
            changed = true;
        }

        if hit_cap {
            self.waker.wake();
        }

        changed
    }

    /// Drains up to `event_capacity` raw [`AppEvent`]s, re-waking if more remain queued.
    pub fn drain_raw(&self) -> Vec<AppEvent> {
        let (batch, hit_cap) = self.pop_batch();
        if hit_cap {
            self.waker.wake();
        }
        batch
    }

    fn pop_batch(&self) -> (Vec<AppEvent>, bool) {
        if !is_in_waker_callback() {
            self.wake_sync.wait_if_in_flight();
        }
        let mut rx = self.event_rx.lock().unwrap_or_else(|e| e.into_inner());
        let mut batch = Vec::new();
        while batch.len() < self.event_capacity {
            match rx.try_recv() {
                Ok(event) => batch.push(event),
                Err(_) => break,
            }
        }
        let hit_cap = batch.len() == self.event_capacity && !rx.is_empty();
        drop(rx);
        (batch, hit_cap)
    }

    /// Replaces the registered [`UiWaker`], waking immediately if events or drops are pending.
    pub fn set_waker(&self, waker: Arc<dyn UiWaker>) {
        self.waker.replace(waker);

        let has_pending_events = {
            let rx = self.event_rx.lock().unwrap_or_else(|e| e.into_inner());
            !rx.is_empty()
        };
        let has_pending_drops = self.unreported_dropped.load(Ordering::Acquire) > 0;
        if has_pending_events || has_pending_drops {
            self.waker.wake();
        }
    }

    /// Signals out-of-band shutdown even if the command channel is saturated.
    pub fn request_shutdown(&self) {
        self.accepting_commands.store(false, Ordering::Release);
        self.shutdown_tx.send_replace(true);
    }

    /// Returns `true` when the coordinator has exited or closed its command channel.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.cmd_tx.is_closed()
    }

    /// Returns the cumulative number of backend events dropped due to queue overflow.
    pub fn dropped_events(&self) -> u64 {
        self.total_dropped.load(Ordering::Relaxed)
    }

    /// Returns the configured command channel capacity.
    pub fn command_capacity(&self) -> usize {
        self.command_capacity
    }

    /// Returns the configured event channel capacity.
    pub fn event_capacity(&self) -> usize {
        self.event_capacity
    }
}
