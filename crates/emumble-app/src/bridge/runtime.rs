//! Background multi-threaded `tokio` runtime and coordinator task ownership.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use emumble_core::{AppEvent, UiWaker};
use tokio::runtime::{Builder as RuntimeBuilder, Handle as RuntimeHandle, Runtime};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::services::Phase1Services;

use super::handle::{BridgeHandle, BridgeHandleParts};
use super::handler::{BackendHandler, CoordinatorControl, DefaultBackendHandler};
use super::waker::{EventEmitter, WakeSync, WakerSlot};
use super::{BridgeConfig, BridgeError};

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
        let wake_sync = Arc::new(WakeSync::new());

        let emitter = EventEmitter::new(
            event_tx,
            waker_slot.clone(),
            Arc::clone(&total_dropped),
            Arc::clone(&unreported_dropped),
            Arc::clone(&wake_sync),
        );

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

        let handle = BridgeHandle::from_parts(BridgeHandleParts {
            cmd_tx,
            event_rx,
            shutdown_tx,
            accepting_commands,
            closed,
            waker: waker_slot,
            total_dropped,
            unreported_dropped,
            wake_sync,
            command_capacity: config.command_capacity,
            event_capacity: config.event_capacity,
        });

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
            self.handle.mark_closed();
            return;
        };
        let task = self.coordinator_task.take();

        if RuntimeHandle::try_current().is_ok() {
            if let Some(task) = task {
                task.abort();
            }
            runtime.shutdown_background();
            self.handle.mark_closed();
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
        self.handle.mark_closed();
    }
}

impl Drop for UiBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}
