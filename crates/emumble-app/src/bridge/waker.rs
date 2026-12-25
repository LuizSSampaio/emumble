//! UI waker adapters, synchronized waker slot, and non-blocking event emitter.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::{AppEvent, UiWaker};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tracing::warn;

/// Adapts a [`rune::Waker`] (`Arc<dyn Fn() + Send + Sync>`) to [`emumble_core::UiWaker`].
#[derive(Clone)]
pub struct RuneWaker(pub rune::Waker);

impl UiWaker for RuneWaker {
    fn wake(&self) {
        (self.0)();
    }
}

/// Adapts a [`rune::AppHandle<S>`] to [`emumble_core::UiWaker`].
#[derive(Clone)]
pub struct AppHandleWaker<S: 'static>(pub rune::AppHandle<S>);

impl<S: 'static> UiWaker for AppHandleWaker<S> {
    fn wake(&self) {
        self.0.wake();
    }
}

#[derive(Clone)]
pub(super) struct WakerSlot(Arc<Mutex<Arc<dyn UiWaker>>>);

impl WakerSlot {
    pub(super) fn new(waker: Arc<dyn UiWaker>) -> Self {
        Self(Arc::new(Mutex::new(waker)))
    }

    pub(super) fn replace(&self, waker: Arc<dyn UiWaker>) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *guard = waker;
    }

    pub(super) fn wake(&self) {
        let waker = {
            let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
            Arc::clone(&*guard)
        };
        waker.wake();
    }
}

impl UiWaker for WakerSlot {
    fn wake(&self) {
        Self::wake(self);
    }
}

/// Non-blocking backend-to-UI event producer.
#[derive(Clone)]
pub struct EventEmitter {
    event_tx: mpsc::Sender<AppEvent>,
    waker: WakerSlot,
    total_dropped: Arc<AtomicU64>,
    unreported_dropped: Arc<AtomicU64>,
}

impl EventEmitter {
    pub(super) fn new(
        event_tx: mpsc::Sender<AppEvent>,
        waker: WakerSlot,
        total_dropped: Arc<AtomicU64>,
        unreported_dropped: Arc<AtomicU64>,
    ) -> Self {
        Self {
            event_tx,
            waker,
            total_dropped,
            unreported_dropped,
        }
    }

    /// Creates an [`EventEmitter`] paired with a bounded receiver for testing or custom harnesses.
    pub fn channel(
        event_capacity: usize,
        waker: Arc<dyn UiWaker>,
    ) -> (Self, mpsc::Receiver<AppEvent>) {
        let (event_tx, event_rx) = mpsc::channel(event_capacity);
        let emitter = Self::new(
            event_tx,
            WakerSlot::new(waker),
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
        );
        (emitter, event_rx)
    }

    /// Enqueues an [`AppEvent`] without blocking; returns `false` if dropped or closed.
    ///
    /// Always invokes the registered [`UiWaker`] outside all locks.
    pub fn emit(&self, event: AppEvent) -> bool {
        match self.event_tx.try_send(event) {
            Ok(()) => {
                self.waker.wake();
                true
            }
            Err(TrySendError::Full(_)) => {
                self.total_dropped.fetch_add(1, Ordering::Relaxed);
                let prev = self.unreported_dropped.fetch_add(1, Ordering::AcqRel);
                if prev == 0 || (prev + 1).is_multiple_of(100) {
                    warn!(
                        dropped_since_drain = prev + 1,
                        "UI event queue is full; dropping backend event"
                    );
                }
                if prev == 0 {
                    self.waker.wake();
                }
                false
            }
            Err(TrySendError::Closed(_)) => false,
        }
    }
}
