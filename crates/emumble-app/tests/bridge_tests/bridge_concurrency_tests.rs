use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use emumble_app::bridge::{
    BackendHandler, BridgeConfig, BridgeError, CoordinatorControl, EventEmitter, UiBridge,
};
use emumble_app::state::{AppState, MAX_NOTIFICATIONS};
use emumble_core::{AppEvent, BackendCommand, NoopUiWaker, NoticeLevel};

use crate::helpers::{TEST_WAIT_TIMEOUT, sample_endpoint, wait_for_raw_events, wait_until};

#[test]
fn bridge_command_backpressure_and_shutdown_under_saturation() {
    struct Gate {
        state: Mutex<(bool, bool)>,
        cvar: Condvar,
    }

    impl Gate {
        fn new() -> Self {
            Self {
                state: Mutex::new((false, false)),
                cvar: Condvar::new(),
            }
        }

        fn release(&self) {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.1 = true;
            self.cvar.notify_all();
        }
    }

    struct GateReleaser(Arc<Gate>);

    impl Drop for GateReleaser {
        fn drop(&mut self) {
            self.0.release();
        }
    }

    struct BlockingHandler(Arc<Gate>);

    impl BackendHandler for BlockingHandler {
        fn handle_command(
            &mut self,
            _cmd: BackendCommand,
            _events: &EventEmitter,
        ) -> CoordinatorControl {
            let mut guard = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.0 = true;
            self.0.cvar.notify_all();
            drop(
                self.0
                    .cvar
                    .wait_while(guard, |st| !st.1)
                    .unwrap_or_else(|e| e.into_inner()),
            );
            CoordinatorControl::Continue
        }
    }

    let gate = Arc::new(Gate::new());
    let releaser = GateReleaser(Arc::clone(&gate));

    let config = BridgeConfig {
        command_capacity: 2,
        event_capacity: 8,
        shutdown_timeout: Duration::from_millis(120),
        worker_threads: Some(2),
    };
    let mut bridge = UiBridge::start_with_handler(
        Arc::new(NoopUiWaker),
        config,
        BlockingHandler(Arc::clone(&gate)),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let _ = wait_for_raw_events(&handle, 1, TEST_WAIT_TIMEOUT);

    // Command 1 enters handler and blocks.
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("enqueue blocking cmd");

    {
        let guard = gate.state.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = gate
            .cvar
            .wait_timeout_while(guard, TEST_WAIT_TIMEOUT, |st| !st.0)
            .unwrap_or_else(|e| e.into_inner());
        assert!(guard.0, "handler never entered blocking command");
    }

    // Commands 2 and 3 fill command_capacity = 2.
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("slot 1");
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("slot 2");
    assert_eq!(
        handle.send_command(BackendCommand::Disconnect),
        Err(BridgeError::QueueFull)
    );
    assert_eq!(
        handle.send_command(BackendCommand::Shutdown),
        Err(BridgeError::QueueFull)
    );

    // Out-of-band shutdown completes within the bounded timeout even while saturated & stalled.
    let start = Instant::now();
    bridge.shutdown();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "shutdown exceeded bounded timeout: {elapsed:?}"
    );
    assert!(handle.is_closed());
    assert_eq!(
        handle.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );

    drop(releaser);
}

#[test]
fn bridge_event_overflow_never_deadlocks_and_tracks_drops() {
    struct BurstHandler {
        done: mpsc::SyncSender<()>,
    }

    impl BackendHandler for BurstHandler {
        fn handle_command(
            &mut self,
            cmd: BackendCommand,
            events: &EventEmitter,
        ) -> CoordinatorControl {
            if matches!(cmd, BackendCommand::Disconnect) {
                for i in 0..200 {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Info,
                        message: format!("burst-{i}"),
                    });
                }
                let _ = self.done.try_send(());
            }
            CoordinatorControl::Continue
        }
    }

    let (done_tx, done_rx) = mpsc::sync_channel(1);
    let config = BridgeConfig {
        command_capacity: 8,
        event_capacity: 4,
        shutdown_timeout: Duration::from_secs(2),
        worker_threads: Some(2),
    };
    let bridge = UiBridge::start_with_handler(
        Arc::new(NoopUiWaker),
        config,
        BurstHandler { done: done_tx },
    )
    .expect("start bridge");
    let handle = bridge.handle();

    let mut state = AppState::default();
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        handle.drain_events(&mut state)
    }));
    assert!(state.backend_ready);

    handle
        .send_command(BackendCommand::Disconnect)
        .expect("send burst trigger");
    done_rx
        .recv_timeout(TEST_WAIT_TIMEOUT)
        .expect("burst handler must finish without deadlocking");

    assert_eq!(handle.dropped_events(), 196);
    assert!(handle.drain_events(&mut state));
    assert_eq!(state.notifications.len(), 5);
    let (level, msg) = state.notifications.last().expect("overflow warning");
    assert_eq!(*level, NoticeLevel::Warning);
    assert!(msg.contains("196"), "msg={msg}");
}

#[test]
fn bridge_concurrent_multi_thread_send_and_drain() {
    let bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
    let handle = bridge.handle();
    let stop_drain = Arc::new(AtomicBool::new(false));
    let drain_flag = Arc::clone(&stop_drain);
    let drain_handle = handle.clone();

    let drain_thread = thread::spawn(move || {
        let mut state = AppState::default();
        while !drain_flag.load(Ordering::Acquire) {
            let _ = drain_handle.drain_events(&mut state);
            assert!(state.notifications.len() <= MAX_NOTIFICATIONS);
            thread::sleep(Duration::from_millis(1));
        }
        let _ = drain_handle.drain_events(&mut state);
        assert!(state.notifications.len() <= MAX_NOTIFICATIONS);
        state
    });

    let mut producers = Vec::new();
    for tid in 0..4 {
        let tx = handle.clone();
        producers.push(thread::spawn(move || {
            for i in 0..100 {
                let cmd = BackendCommand::Connect {
                    bookmark_id: None,
                    endpoint: sample_endpoint(),
                    username: format!("user-{tid}-{i}"),
                    password: None,
                    identity_id: None,
                };
                match tx.send_command(cmd) {
                    Ok(()) | Err(BridgeError::QueueFull) => {}
                    Err(BridgeError::Closed | BridgeError::RuntimeInit(_)) => {
                        panic!("unexpected send error during concurrent run");
                    }
                }
            }
        }));
    }

    for producer in producers {
        producer.join().expect("producer thread panicked");
    }

    stop_drain.store(true, Ordering::Release);
    let final_state = drain_thread.join().expect("drain thread panicked");
    assert!(final_state.notifications.len() <= MAX_NOTIFICATIONS);
    assert!(!final_state.is_connected());
}
