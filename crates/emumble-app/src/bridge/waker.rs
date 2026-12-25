//! UI waker adapters, synchronized waker slot, and non-blocking event emitter.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use emumble_core::{AppEvent, UiWaker};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tracing::warn;

thread_local! {
    static IN_WAKER_DEPTH: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn is_in_waker_callback() -> bool {
    IN_WAKER_DEPTH.with(|depth| depth.get() > 0)
}

struct InWakerGuard;

impl InWakerGuard {
    fn enter() -> Self {
        IN_WAKER_DEPTH.with(|depth| depth.set(depth.get() + 1));
        Self
    }
}

impl Drop for InWakerGuard {
    fn drop(&mut self) {
        IN_WAKER_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// Synchronizes non-blocking `emit` + `wake()` with off-callback drains without holding
/// any lock across [`UiWaker::wake`].
pub(super) struct WakeSync {
    in_flight: AtomicUsize,
    waiters: AtomicUsize,
    mu: Mutex<()>,
    cv: Condvar,
}

impl WakeSync {
    pub(super) fn new() -> Self {
        Self {
            in_flight: AtomicUsize::new(0),
            waiters: AtomicUsize::new(0),
            mu: Mutex::new(()),
            cv: Condvar::new(),
        }
    }

    fn enter(&self) -> WakingGuard<'_> {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
        WakingGuard(self)
    }

    pub(super) fn wait_if_in_flight(&self) {
        if self.in_flight.load(Ordering::Acquire) == 0 {
            return;
        }
        let _waiter = WaiterGuard::enter(&self.waiters);
        let deadline = Instant::now() + Duration::from_millis(2);
        let mut guard = self.mu.lock().unwrap_or_else(|e| e.into_inner());
        while self.in_flight.load(Ordering::SeqCst) > 0 {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if rem.is_zero() {
                break;
            }
            let (next_guard, wait_res) = self
                .cv
                .wait_timeout(guard, rem)
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if wait_res.timed_out() {
                break;
            }
        }
    }
}

struct WakingGuard<'a>(&'a WakeSync);

impl Drop for WakingGuard<'_> {
    fn drop(&mut self) {
        if self.0.in_flight.fetch_sub(1, Ordering::SeqCst) == 1
            && self.0.waiters.load(Ordering::SeqCst) > 0
        {
            let _guard = self.0.mu.lock().unwrap_or_else(|e| e.into_inner());
            self.0.cv.notify_all();
        }
    }
}

struct WaiterGuard<'a>(&'a AtomicUsize);

impl<'a> WaiterGuard<'a> {
    fn enter(waiters: &'a AtomicUsize) -> Self {
        waiters.fetch_add(1, Ordering::SeqCst);
        Self(waiters)
    }
}

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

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
        let _guard = InWakerGuard::enter();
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
    wake_sync: Arc<WakeSync>,
}

impl EventEmitter {
    pub(super) fn new(
        event_tx: mpsc::Sender<AppEvent>,
        waker: WakerSlot,
        total_dropped: Arc<AtomicU64>,
        unreported_dropped: Arc<AtomicU64>,
        wake_sync: Arc<WakeSync>,
    ) -> Self {
        Self {
            event_tx,
            waker,
            total_dropped,
            unreported_dropped,
            wake_sync,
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
            Arc::new(WakeSync::new()),
        );
        (emitter, event_rx)
    }

    /// Enqueues an [`AppEvent`] without blocking; returns `false` if dropped or closed.
    ///
    /// Always invokes the registered [`UiWaker`] outside all locks.
    pub fn emit(&self, event: AppEvent) -> bool {
        match self.event_tx.try_reserve() {
            Ok(permit) => {
                let _guard = self.wake_sync.enter();
                permit.send(event);
                self.waker.wake();
                true
            }
            Err(TrySendError::Full(())) => {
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
            Err(TrySendError::Closed(())) => false,
        }
    }
}
