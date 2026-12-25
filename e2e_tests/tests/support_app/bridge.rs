use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use emumble_app::bridge::{BridgeHandle, UiBridge};
use emumble_app::state::AppState;
use emumble_core::error::EmumbleError;
use emumble_core::events::{BackendCommand, NoticeLevel, TrustedServerCertSummary, UiWaker};
use emumble_core::ids::ServerEndpointKey;
use rune::Waker as RuneWaker;

// ---------------------------------------------------------------------------
// Async-to-UI Bridge Harness & Command/Event Builders
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct CountingWaker {
    count: AtomicUsize,
    lock: Mutex<()>,
    cv: Condvar,
}

impl CountingWaker {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    pub fn wait_for_at_least(&self, target: usize, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut guard = self.lock.lock().expect("waker mutex poisoned");
        while self.count.load(Ordering::Acquire) < target {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            if rem.is_zero() {
                return false;
            }
            let (next_guard, wait_res) = self
                .cv
                .wait_timeout(guard, rem)
                .expect("waker condvar poisoned");
            guard = next_guard;
            if wait_res.timed_out() && self.count.load(Ordering::Acquire) < target {
                return false;
            }
        }
        true
    }
}

impl UiWaker for CountingWaker {
    fn wake(&self) {
        let _guard = self.lock.lock().expect("waker mutex poisoned");
        self.count.fetch_add(1, Ordering::AcqRel);
        self.cv.notify_all();
    }
}

pub struct RuneWakerBridge {
    inner: RuneWaker,
    wakes: Arc<AtomicUsize>,
}

impl RuneWakerBridge {
    pub fn new(inner: RuneWaker, wakes: Arc<AtomicUsize>) -> Arc<Self> {
        Arc::new(Self { inner, wakes })
    }
}

impl UiWaker for RuneWakerBridge {
    fn wake(&self) {
        self.wakes.fetch_add(1, Ordering::AcqRel);
        (self.inner)();
    }
}

pub struct BridgeHarness {
    bridge: UiBridge,
    handle: BridgeHandle,
    state: AppState,
    waker: Arc<CountingWaker>,
}

impl BridgeHarness {
    pub fn start() -> Result<Self, EmumbleError> {
        let waker = CountingWaker::new();
        let waker_trait: Arc<dyn UiWaker> = waker.clone();
        let bridge =
            UiBridge::start(waker_trait).map_err(|err| EmumbleError::Protocol(err.to_string()))?;
        let handle = bridge.handle();
        Ok(Self {
            bridge,
            handle,
            state: AppState::default(),
            waker,
        })
    }

    pub fn handle(&self) -> BridgeHandle {
        self.handle.clone()
    }

    pub fn waker(&self) -> &CountingWaker {
        &self.waker
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.state
    }

    pub fn poll_into_state(&mut self) -> bool {
        self.handle.drain_events(&mut self.state)
    }

    pub fn wait_and_poll(&mut self, min_wakes: usize, timeout: Duration) -> bool {
        let woke = self.waker.wait_for_at_least(min_wakes, timeout);
        let changed = self.poll_into_state();
        woke || changed
    }

    pub fn wait_until_state<P>(&mut self, timeout: Duration, mut pred: P) -> bool
    where
        P: FnMut(&AppState) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            let _ = self.poll_into_state();
            if pred(&self.state) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            let current = self.waker.count();
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(25));
            let _ = self.waker.wait_for_at_least(current + 1, rem);
        }
    }

    pub fn send(&self, cmd: BackendCommand) -> Result<(), EmumbleError> {
        self.handle
            .send_command(cmd)
            .map_err(|err| EmumbleError::Protocol(err.to_string()))
    }

    pub fn shutdown(mut self) -> Result<(), EmumbleError> {
        self.bridge.shutdown();
        Ok(())
    }
}

pub fn make_connect_command(
    endpoint: ServerEndpointKey,
    password: Option<String>,
) -> BackendCommand {
    BackendCommand::Connect {
        bookmark_id: None,
        endpoint,
        username: "e2e_user".to_string(),
        password,
        identity_id: None,
    }
}

pub fn make_tofu_summary(
    sha256_hex: &str,
    subject: &str,
    issuer: &str,
) -> TrustedServerCertSummary {
    TrustedServerCertSummary {
        sha256_hex: sha256_hex.to_string(),
        sha1_hex: None,
        subject: Some(subject.to_string()),
        issuer: Some(issuer.to_string()),
        valid_from: None,
        valid_until: None,
    }
}

pub fn sample_notice_levels() -> [NoticeLevel; 3] {
    [NoticeLevel::Info, NoticeLevel::Warning, NoticeLevel::Error]
}
