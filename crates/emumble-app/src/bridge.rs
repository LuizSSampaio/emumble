//! Non-blocking, bounded async-to-UI bridge connecting a background `tokio` runtime to `rune`.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_core::{
    AppEvent, BackendCommand, ConnectionPhase, NoticeLevel, ServerEndpointKey, UiWaker,
};
use emumble_mumble::MumbleConnectRequest;
use tokio::runtime::{Builder as RuntimeBuilder, Handle as RuntimeHandle, Runtime};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::services::Phase1Services;
use crate::state::AppState;

/// Default bounded capacity of the UI -> backend command queue.
pub const DEFAULT_COMMAND_CAPACITY: usize = 64;

/// Default bounded capacity of the backend -> UI event queue.
pub const DEFAULT_EVENT_CAPACITY: usize = 256;

/// Default total timeout budget applied during [`UiBridge::shutdown`].
pub const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Errors returned by [`UiBridge`] startup and [`BridgeHandle::send_command`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeError {
    /// Failed to validate bridge configuration or build the background `tokio` runtime.
    RuntimeInit(String),
    /// The bounded command queue is full; the UI thread did not block.
    QueueFull,
    /// The backend coordinator has shut down or stopped accepting commands.
    Closed,
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeInit(msg) => write!(f, "failed to initialize backend runtime: {msg}"),
            Self::QueueFull => f.write_str("backend command queue is full"),
            Self::Closed => f.write_str("backend bridge is closed"),
        }
    }
}

impl Error for BridgeError {}

/// Configuration parameters for [`UiBridge`].
#[derive(Clone, Debug)]
pub struct BridgeConfig {
    pub command_capacity: usize,
    pub event_capacity: usize,
    pub shutdown_timeout: Duration,
    pub worker_threads: Option<usize>,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            command_capacity: DEFAULT_COMMAND_CAPACITY,
            event_capacity: DEFAULT_EVENT_CAPACITY,
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
            worker_threads: None,
        }
    }
}

/// Control decision returned by [`BackendHandler::handle_command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinatorControl {
    Continue,
    Stop,
}

/// Handles commands on the background `tokio` coordinator task and emits [`AppEvent`]s.
pub trait BackendHandler: Send + 'static {
    fn handle_command(&mut self, cmd: BackendCommand, events: &EventEmitter) -> CoordinatorControl;
}

/// Honest Phase 1 backend handler that holds the four decoupled domain service stubs,
/// validates commands, and never fabricates a `Connected` state.
#[derive(Debug, Default)]
pub struct DefaultBackendHandler {
    phase: ConnectionPhase,
    services: Phase1Services,
}

impl DefaultBackendHandler {
    /// Creates a handler wired to the supplied [`Phase1Services`].
    pub fn with_services(services: Phase1Services) -> Self {
        Self {
            phase: ConnectionPhase::Disconnected,
            services,
        }
    }

    /// Returns a reference to the wired Phase 1 domain services.
    pub fn services(&self) -> &Phase1Services {
        &self.services
    }
}

fn is_valid_even_hex(raw: &str) -> bool {
    !raw.is_empty() && raw.len().is_multiple_of(2) && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

impl BackendHandler for DefaultBackendHandler {
    fn handle_command(&mut self, cmd: BackendCommand, events: &EventEmitter) -> CoordinatorControl {
        debug!(command = ?cmd, "backend received command");

        match cmd {
            BackendCommand::Connect {
                bookmark_id,
                endpoint,
                username,
                password,
                identity_id,
            } => {
                debug!(
                    ?bookmark_id,
                    ?endpoint,
                    ?username,
                    has_password = password.is_some(),
                    ?identity_id,
                    "handling connect command"
                );

                let normalized_endpoint =
                    match ServerEndpointKey::new(&endpoint.host, endpoint.port) {
                        Ok(valid) => valid,
                        Err(err) => {
                            events.emit(AppEvent::Notification {
                                level: NoticeLevel::Error,
                                message: format!("Invalid server endpoint: {err}"),
                            });
                            return CoordinatorControl::Continue;
                        }
                    };

                let mut connect_req =
                    MumbleConnectRequest::new(normalized_endpoint.clone(), username);
                if let Some(pw) = password {
                    connect_req = connect_req.with_password(pw);
                }
                if let Some(id) = identity_id {
                    connect_req = connect_req.with_identity(id);
                }
                if let Err(err) = connect_req.validate() {
                    debug!(error = %err, "rejected invalid connect command");
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: "Username cannot be empty or contain control characters."
                            .to_owned(),
                    });
                    return CoordinatorControl::Continue;
                }

                debug!(services = ?self.services, "phase 1 services inspected for connect");
                self.phase = ConnectionPhase::Connecting;
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Connecting,
                ));
                events.emit(AppEvent::Notification {
                    level: NoticeLevel::Warning,
                    message: format!(
                        "Live Mumble connections are not implemented in Phase 1 (target: {normalized_endpoint})."
                    ),
                });
                self.phase = ConnectionPhase::Disconnected;
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
                CoordinatorControl::Continue
            }
            BackendCommand::Disconnect => {
                debug!(phase = ?self.phase, "handling disconnect command");
                if self.phase != ConnectionPhase::Disconnected {
                    self.phase = ConnectionPhase::Disconnecting;
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnecting,
                    ));
                    self.phase = ConnectionPhase::Disconnected;
                }
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
                CoordinatorControl::Continue
            }
            BackendCommand::TofuDecision {
                endpoint,
                sha256_hex,
                remember,
                accept,
            } => {
                let normalized_endpoint =
                    match ServerEndpointKey::new(&endpoint.host, endpoint.port) {
                        Ok(valid) => valid,
                        Err(err) => {
                            events.emit(AppEvent::Notification {
                                level: NoticeLevel::Error,
                                message: format!("Invalid server endpoint: {err}"),
                            });
                            return CoordinatorControl::Continue;
                        }
                    };

                if !is_valid_even_hex(&sha256_hex) {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: "Invalid certificate SHA-256 fingerprint.".to_owned(),
                    });
                    return CoordinatorControl::Continue;
                }

                if accept {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Warning,
                        message: format!(
                            "Certificate accepted for {normalized_endpoint} (remember={remember}); live TLS connections are not implemented in Phase 1."
                        ),
                    });
                } else {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Info,
                        message: format!("Certificate rejected for {normalized_endpoint}."),
                    });
                }

                self.phase = ConnectionPhase::Disconnected;
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
                CoordinatorControl::Continue
            }
            BackendCommand::Shutdown => {
                debug!(phase = ?self.phase, "handling shutdown command");
                if self.phase != ConnectionPhase::Disconnected {
                    self.phase = ConnectionPhase::Disconnecting;
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnecting,
                    ));
                    self.phase = ConnectionPhase::Disconnected;
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnected,
                    ));
                }
                CoordinatorControl::Stop
            }
        }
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
struct WakerSlot(Arc<Mutex<Arc<dyn UiWaker>>>);

impl WakerSlot {
    fn new(waker: Arc<dyn UiWaker>) -> Self {
        Self(Arc::new(Mutex::new(waker)))
    }

    fn replace(&self, waker: Arc<dyn UiWaker>) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *guard = waker;
    }

    fn wake(&self) {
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
    /// Creates an [`EventEmitter`] paired with a bounded receiver for testing or custom harnesses.
    pub fn channel(
        event_capacity: usize,
        waker: Arc<dyn UiWaker>,
    ) -> (Self, mpsc::Receiver<AppEvent>) {
        let (event_tx, event_rx) = mpsc::channel(event_capacity);
        let emitter = Self {
            event_tx,
            waker: WakerSlot::new(waker),
            total_dropped: Arc::new(AtomicU64::new(0)),
            unreported_dropped: Arc::new(AtomicU64::new(0)),
        };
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

struct ExitGuard {
    accepting_commands: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl Drop for ExitGuard {
    fn drop(&mut self) {
        self.accepting_commands.store(false, Ordering::Release);
        self.closed.store(true, Ordering::Release);
    }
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

/// Owns the background multi-threaded `tokio` runtime and coordinator task.
pub struct UiBridge {
    runtime: Option<Runtime>,
    coordinator_task: Option<JoinHandle<()>>,
    handle: BridgeHandle,
    shutdown_timeout: Duration,
}

impl UiBridge {
    /// Starts the bridge with default configuration and [`DefaultBackendHandler`].
    pub fn start(waker: Arc<dyn UiWaker>) -> Result<Self, BridgeError> {
        Self::start_with_config(waker, BridgeConfig::default())
    }

    /// Starts the bridge with custom [`BridgeConfig`] and [`DefaultBackendHandler`].
    ///
    /// Wires the four Phase 1 domain service stubs to a shared waker slot so later
    /// calls to [`Self::set_waker`] stay synchronized across both bridge events and services.
    pub fn start_with_config(
        waker: Arc<dyn UiWaker>,
        config: BridgeConfig,
    ) -> Result<Self, BridgeError> {
        let waker_slot = WakerSlot::new(waker);
        let services = Phase1Services::with_waker(Arc::new(waker_slot.clone()));
        Self::start_with_handler_and_slot(
            waker_slot,
            config,
            DefaultBackendHandler::with_services(services),
        )
    }

    /// Starts the bridge with custom [`BridgeConfig`] and pre-built [`Phase1Services`].
    pub fn start_with_services(
        waker: Arc<dyn UiWaker>,
        config: BridgeConfig,
        services: Phase1Services,
    ) -> Result<Self, BridgeError> {
        Self::start_with_handler(
            waker,
            config,
            DefaultBackendHandler::with_services(services),
        )
    }

    /// Starts the bridge with custom [`BridgeConfig`] and [`BackendHandler`].
    pub fn start_with_handler<H: BackendHandler>(
        waker: Arc<dyn UiWaker>,
        config: BridgeConfig,
        handler: H,
    ) -> Result<Self, BridgeError> {
        Self::start_with_handler_and_slot(WakerSlot::new(waker), config, handler)
    }

    fn start_with_handler_and_slot<H: BackendHandler>(
        waker_slot: WakerSlot,
        config: BridgeConfig,
        mut handler: H,
    ) -> Result<Self, BridgeError> {
        if config.command_capacity == 0 {
            return Err(BridgeError::RuntimeInit(
                "command_capacity must be at least 1".to_owned(),
            ));
        }
        if config.event_capacity == 0 {
            return Err(BridgeError::RuntimeInit(
                "event_capacity must be at least 1".to_owned(),
            ));
        }
        if config.worker_threads == Some(0) {
            return Err(BridgeError::RuntimeInit(
                "worker_threads must be at least 1 when specified".to_owned(),
            ));
        }

        let mut builder = RuntimeBuilder::new_multi_thread();
        builder.thread_name("emumble-backend").enable_all();
        if let Some(threads) = config.worker_threads {
            builder.worker_threads(threads);
        }
        let runtime = builder
            .build()
            .map_err(|err| BridgeError::RuntimeInit(err.to_string()))?;

        let (cmd_tx, mut cmd_rx) = mpsc::channel(config.command_capacity);
        let (event_tx, event_rx) = mpsc::channel(config.event_capacity);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let accepting_commands = Arc::new(AtomicBool::new(true));
        let closed = Arc::new(AtomicBool::new(false));
        let total_dropped = Arc::new(AtomicU64::new(0));
        let unreported_dropped = Arc::new(AtomicU64::new(0));

        let emitter = EventEmitter {
            event_tx,
            waker: waker_slot.clone(),
            total_dropped: Arc::clone(&total_dropped),
            unreported_dropped: Arc::clone(&unreported_dropped),
        };

        let task_accepting = Arc::clone(&accepting_commands);
        let task_closed = Arc::clone(&closed);

        let coordinator_task = runtime.spawn(async move {
            let _exit_guard = ExitGuard {
                accepting_commands: task_accepting,
                closed: task_closed,
            };

            if *shutdown_rx.borrow() {
                return;
            }

            emitter.emit(AppEvent::BackendReady);

            loop {
                tokio::select! {
                    biased;
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    maybe_cmd = cmd_rx.recv() => {
                        let Some(cmd) = maybe_cmd else {
                            break;
                        };
                        if matches!(
                            handler.handle_command(cmd, &emitter),
                            CoordinatorControl::Stop
                        ) {
                            break;
                        }
                    }
                }
            }
        });

        let handle = BridgeHandle {
            cmd_tx,
            event_rx: Arc::new(Mutex::new(event_rx)),
            shutdown_tx,
            accepting_commands,
            closed,
            waker: waker_slot,
            total_dropped,
            unreported_dropped,
            command_capacity: config.command_capacity,
            event_capacity: config.event_capacity,
        };

        Ok(Self {
            runtime: Some(runtime),
            coordinator_task: Some(coordinator_task),
            handle,
            shutdown_timeout: config.shutdown_timeout,
        })
    }

    /// Returns a cloneable UI-side [`BridgeHandle`].
    pub fn handle(&self) -> BridgeHandle {
        self.handle.clone()
    }

    /// Replaces the [`UiWaker`] used by this bridge.
    pub fn set_waker(&self, waker: Arc<dyn UiWaker>) {
        self.handle.set_waker(waker);
    }

    /// Shuts down the coordinator and background `tokio` runtime idempotently within a single
    /// timeout budget. Safe to invoke from inside an existing `tokio` runtime.
    pub fn shutdown(&mut self) {
        self.handle.request_shutdown();
        let Some(runtime) = self.runtime.take() else {
            self.handle.closed.store(true, Ordering::Release);
            return;
        };
        let task = self.coordinator_task.take();

        if RuntimeHandle::try_current().is_ok() {
            if let Some(task) = task {
                task.abort();
            }
            runtime.shutdown_background();
            self.handle.closed.store(true, Ordering::Release);
            return;
        }

        let deadline = Instant::now() + self.shutdown_timeout;
        if let Some(mut task) = task {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                task.abort();
            } else {
                let joined =
                    runtime.block_on(async { tokio::time::timeout(remaining, &mut task).await });
                if joined.is_err() {
                    task.abort();
                }
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        runtime.shutdown_timeout(remaining);
        self.handle.closed.store(true, Ordering::Release);
    }
}

impl Drop for UiBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}
