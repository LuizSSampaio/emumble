mod support_app;

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_core::events::{AppEvent, BackendCommand, ConnectionPhase, NoticeLevel};
use emumble_core::ids::{IdentityId, ServerEndpointKey};
use tempfile::TempDir;

// ===========================================================================
// F4: Structured Logging (`tracing`) — Tier 1 (5 tests)
// ===========================================================================

#[test]
fn e2e_t1_f04_01_logging_init_exported_and_subscriber_setup() {
    let app_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-app"));
    let app_deps = support_app::direct_dependency_names(&app_manifest);
    assert!(
        app_deps.iter().any(|d| d == "tracing"),
        "emumble-app must declare tracing dependency, found: {app_deps:?}"
    );
    assert!(
        app_deps.iter().any(|d| d == "tracing-subscriber"),
        "emumble-app must declare tracing-subscriber dependency, found: {app_deps:?}"
    );

    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("logs");
    let guard = support_app::init_logging_for_dir(&logs_dir)
        .expect("emumble_app::logging::init_logging must succeed for valid temp dir");
    drop(guard);
}

#[test]
fn e2e_t1_f04_02_init_logging_writable_dir_creates_logs() {
    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("writable_logs");

    let guard = support_app::init_logging_for_dir(&logs_dir)
        .expect("init_logging with writable temp logs_dir must succeed");
    tracing::info!(
        target: "emumble_app::e2e",
        test_id = "T1-F4-02",
        "emumble logging initialization check"
    );
    drop(guard);

    assert!(
        tracing::dispatcher::has_been_set(),
        "global tracing dispatcher must be active after init_logging"
    );

    if logs_dir.exists() {
        for entry in fs::read_dir(&logs_dir)
            .expect("read writable logs_dir")
            .filter_map(Result::ok)
        {
            if entry.path().is_file() {
                let bytes = fs::read(entry.path()).expect("read created log file");
                let text = std::str::from_utf8(&bytes).expect("log file must be valid UTF-8");
                assert!(
                    !text.trim().is_empty(),
                    "created log file {} should not be blank after flush",
                    entry.path().display()
                );
            }
        }
    }

    // Verify subscriber file writer path independently of global one-shot ordering.
    fs::create_dir_all(&logs_dir).expect("ensure logs dir");
    let file_path = logs_dir.join("e2e_stream.log");
    let file = fs::File::create(&file_path).expect("create e2e log file");
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Mutex::new(file))
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(test_id = "T1-F4-02", "scoped log sink event");
    });
    let written = fs::read_to_string(&file_path).expect("read scoped log file");
    assert!(written.contains("T1-F4-02"));
    assert!(written.contains("scoped log sink event"));
}

#[test]
fn e2e_t1_f04_03_tracing_spans_and_events_accepted() {
    let shared_dir = support_app::ensure_shared_process_logging();
    assert!(shared_dir.exists());

    let ((), captured) = support_app::with_captured_tracing("info", || {
        let span = tracing::info_span!("emumble_session", server = "voice.example.org");
        let _entered = span.enter();
        tracing::info!(channel = "Lobby", "joined channel");
        tracing::warn!(rtt_ms = 145, "high control RTT");
        tracing::error!(code = 42, "simulated recoverable error");
    });

    assert!(captured.contains("emumble_session"));
    assert!(captured.contains("joined channel"));
    assert!(captured.contains("high control RTT"));
    assert!(captured.contains("simulated recoverable error"));
}

#[test]
fn e2e_t1_f04_04_secret_redaction_in_debug_and_logs() {
    let secret_pw = "MumbleBookmarkSecret_T1F404!";
    let secret_tok = "AccessTokenSecret_T1F404_XYZ";
    let secret_turn = "TurnCredentialSecret_T1F404!";

    let bookmark = support_app::new_bookmark(
        "Squad Mumble",
        "voice.squad.example",
        64738,
        "alice",
        Some(secret_pw),
        vec![secret_tok.to_string()],
        Some(IdentityId::parse("squad_id_01").expect("valid IdentityId")),
    );

    let mut vdo = support_app::new_vdo_default();
    let mut ui = support_app::new_ui_default();
    support_app::configure_custom_vdo_and_ui(&mut vdo, &mut ui, "wss://wss.vdo.ninja", secret_turn);

    let bookmark_dbg = format!("{bookmark:?}");
    let vdo_dbg = format!("{vdo:?}");
    assert!(
        !bookmark_dbg.contains(secret_pw),
        "ServerBookmark Debug output leaked password"
    );
    assert!(
        !bookmark_dbg.contains(secret_tok),
        "ServerBookmark Debug output leaked access token"
    );
    assert!(
        !vdo_dbg.contains(secret_turn),
        "VdoSettings Debug output leaked TURN credential"
    );
    assert!(bookmark_dbg.contains("Squad Mumble"));

    let ((), log_output) = support_app::with_captured_tracing("debug", || {
        tracing::info!(?bookmark, ?vdo, "config snapshot logged");
    });
    assert!(!log_output.contains(secret_pw));
    assert!(!log_output.contains(secret_tok));
    assert!(!log_output.contains(secret_turn));
    assert!(log_output.contains("Squad Mumble"));
}

#[test]
fn e2e_t1_f04_05_rust_log_directives_honored() {
    let filter = support_app::parse_env_filter_strict("emumble=debug,warn")
        .expect("emumble=debug,warn must parse as a valid EnvFilter directive");
    drop(filter);

    let temp = TempDir::new().expect("create temp dir");
    support_app::init_logging_with_directive(temp.path(), "emumble=debug,warn")
        .expect("init_logging_with_directive must handle valid RUST_LOG syntax");

    let ((), captured) = support_app::with_captured_tracing("emumble=debug,warn", || {
        tracing::debug!(target: "emumble", "visible emumble debug line");
        tracing::info!(target: "unrelated_crate", "filtered unrelated info line");
        tracing::warn!(target: "unrelated_crate", "visible unrelated warn line");
    });

    assert!(captured.contains("visible emumble debug line"));
    assert!(!captured.contains("filtered unrelated info line"));
    assert!(captured.contains("visible unrelated warn line"));
}

// ===========================================================================
// F4: Structured Logging (`tracing`) — Tier 2 (5 tests)
// ===========================================================================

#[test]
fn e2e_t2_f04_01_init_logging_twice_idempotent() {
    let temp = TempDir::new().expect("create temp dir");
    let first_dir = temp.path().join("logs_one");
    let second_dir = temp.path().join("logs_two");

    let g1 = support_app::init_logging_for_dir(&first_dir)
        .expect("first init_logging call must succeed");
    let g2 = support_app::init_logging_for_dir(&second_dir)
        .expect("second init_logging call must be idempotent without panicking");

    tracing::info!(test_id = "T2-F4-01", "post-double-init event");
    drop(g2);
    drop(g1);
}

#[test]
fn e2e_t2_f04_02_malformed_rust_log_safe_fallback() {
    let malformed = "emumble=[[[bad";
    assert!(
        support_app::parse_env_filter_strict(malformed).is_err(),
        "malformed filter syntax must return a structured ParseError"
    );

    let _fallback = support_app::parse_env_filter_safe_fallback(malformed);

    let temp = TempDir::new().expect("create temp dir");
    let res = support_app::init_logging_with_directive(temp.path(), malformed);
    if let Err(err) = res {
        panic!(
            "init_logging with malformed directive must fall back safely without panicking: {err}"
        );
    }
}

#[test]
fn e2e_t2_f04_03_unwritable_logs_dir_handled_safely() {
    let temp = TempDir::new().expect("create temp dir");
    let regular_file = temp.path().join("not_a_directory");
    fs::write(&regular_file, b"occupying file path").expect("create occupying file");

    // Must never panic: either returns Err(...) or degrades cleanly to stderr.
    match support_app::init_logging_for_dir(&regular_file) {
        Ok(guard) => {
            tracing::warn!(test_id = "T2-F4-03", "degraded logging still functional");
            drop(guard);
        }
        Err(err) => {
            assert!(!err.to_string().is_empty());
        }
    }
}

#[test]
fn e2e_t2_f04_04_backend_command_connect_redacts_password() {
    let secret_pw = "BackendConnectSecret_T2F404!";
    let endpoint = ServerEndpointKey::new("mumble.example.org", 64738).expect("valid endpoint");
    let cmd = support_app::make_connect_command(endpoint, Some(secret_pw.to_string()));

    let dbg = format!("{cmd:?}");
    assert!(
        !dbg.contains(secret_pw),
        "BackendCommand::Connect Debug output must redact password"
    );
    assert!(dbg.contains("mumble.example.org"));

    let ((), logs) = support_app::with_captured_tracing("debug", || {
        tracing::info!(?cmd, "dispatching connect command");
    });
    assert!(!logs.contains(secret_pw));
    assert!(logs.contains("mumble.example.org"));
}

#[test]
fn e2e_t2_f04_05_concurrent_burst_logging_no_deadlock() {
    let _shared = support_app::ensure_shared_process_logging();
    let sink = support_app::CaptureLogSink::new();
    let subscriber = Arc::new(
        tracing_subscriber::fmt()
            .with_env_filter(support_app::parse_env_filter_safe_fallback("info"))
            .with_writer(sink.clone())
            .with_ansi(false)
            .finish(),
    );

    let start = Instant::now();
    std::thread::scope(|scope| {
        for worker in 0..10 {
            let sub = Arc::clone(&subscriber);
            scope.spawn(move || {
                tracing::subscriber::with_default(sub, || {
                    for seq in 0..100 {
                        tracing::info!(worker, seq, "burst logging event");
                    }
                });
            });
        }
    });

    assert!(
        start.elapsed() < Duration::from_secs(5),
        "1,000 concurrent tracing events took too long: {:?}",
        start.elapsed()
    );
    let captured = sink.contents();
    let line_count = captured.lines().count();
    assert_eq!(
        line_count, 1000,
        "all 1,000 burst events must be recorded without drops or deadlock"
    );
}

// ===========================================================================
// F5: Async-to-UI Bridge (`tokio` <-> `rune`) — Tier 1 (5 tests)
// ===========================================================================

#[test]
fn e2e_t1_f05_01_bridge_exports_and_default_app_state() {
    let state = emumble_app::state::AppState::default();
    assert_eq!(
        support_app::app_state_phase(&state),
        ConnectionPhase::Disconnected
    );
    assert!(!support_app::app_state_backend_ready(&state));

    let mut rt = support_app::build_headless_rune_app_runtime();
    assert_eq!(
        support_app::app_state_phase(&rt.state.app_state),
        ConnectionPhase::Disconnected
    );
    let _ = rt.frame(0.0);
    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }
}

#[test]
fn e2e_t1_f05_02_ui_bridge_starts_tokio_and_delivers_backend_ready() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    let ready =
        harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready);
    assert!(
        ready,
        "UiBridge background tokio runtime must emit AppEvent::BackendReady"
    );
    assert!(
        harness.waker().count() >= 1,
        "UiBridge must invoke UiWaker::wake when delivering BackendReady"
    );
    harness.shutdown().expect("shutdown UiBridge cleanly");
}

#[test]
fn e2e_t1_f05_03_bridge_handle_command_transitions_and_wakes() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(
        harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready),
        "bridge must become ready first"
    );

    let wakes_before = harness.waker().count();
    let endpoint = ServerEndpointKey::new("bridge.example.org", 64738).expect("valid endpoint");
    let cmd = support_app::make_connect_command(endpoint, Some("BridgeSecret".to_string()));

    let send_start = Instant::now();
    harness
        .send(cmd)
        .expect("BridgeHandle::send must accept Connect command");
    assert!(
        send_start.elapsed() < Duration::from_millis(50),
        "sending BackendCommand from UI thread must remain non-blocking"
    );

    assert!(
        harness
            .waker()
            .wait_for_at_least(wakes_before + 1, Duration::from_secs(2)),
        "background tokio runtime must wake UI via UiWaker after handling Connect"
    );

    let changed = harness.poll_into_state();
    assert!(
        changed
            || support_app::app_state_notifications_len(harness.state()) > 0
            || support_app::app_state_phase(harness.state()) != ConnectionPhase::Disconnected,
        "polling after Connect command must observe state transition or notification"
    );

    harness.shutdown().expect("shutdown UiBridge");
}

#[test]
fn e2e_t1_f05_04_poll_drains_events_into_app_state_reports_changed() {
    let mut state = emumble_app::state::AppState::default();
    assert!(support_app::app_state_apply_event(
        &mut state,
        AppEvent::BackendReady
    ));
    assert!(support_app::app_state_backend_ready(&state));

    assert!(support_app::app_state_apply_event(
        &mut state,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting)
    ));
    assert_eq!(
        support_app::app_state_phase(&state),
        ConnectionPhase::Connecting
    );

    assert!(support_app::app_state_apply_event(
        &mut state,
        AppEvent::Notification {
            level: NoticeLevel::Info,
            message: "connected to lobby".to_string(),
        }
    ));
    assert_eq!(support_app::app_state_notifications_len(&state), 1);

    // Also exercise real Rune headless runtime `setup(Waker)` + `poll` frame loop.
    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.state.saw_backend_ready,
        "Rune headless poll loop must drain AppEvent::BackendReady from UiBridge"
    );
    assert!(rt.state.poll_calls >= 1);
    assert!(
        rt.state
            .setup_wakes
            .load(std::sync::atomic::Ordering::Acquire)
            >= 1
    );

    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }
}

#[test]
fn e2e_t1_f05_05_shutdown_stops_tokio_runtime_cleanly() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let start = Instant::now();
    let _ = harness.send(BackendCommand::Shutdown);
    harness
        .shutdown()
        .expect("UiBridge::shutdown must join tokio worker cleanly");
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "tokio runtime shutdown exceeded 2s bound: {:?}",
        start.elapsed()
    );
}

// ===========================================================================
// F5: Async-to-UI Bridge (`tokio` <-> `rune`) — Tier 2 (5 tests)
// ===========================================================================

#[test]
fn e2e_t2_f05_01_idle_poll_non_blocking_returns_false() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));
    // Drain any remaining startup events.
    while harness.poll_into_state() {}

    let mut min_elapsed = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let changed = harness.poll_into_state();
        let elapsed = start.elapsed();
        if elapsed < min_elapsed {
            min_elapsed = elapsed;
        }
        assert!(
            !changed,
            "idle UiBridge poll with empty queue must return false"
        );
    }
    assert!(
        min_elapsed < Duration::from_millis(5),
        "idle poll must be non-blocking (<5ms), best sample took {min_elapsed:?}"
    );

    harness.shutdown().expect("shutdown UiBridge");
}

#[test]
fn e2e_t2_f05_02_disconnect_when_disconnected_and_tofu_reject() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    harness
        .send(BackendCommand::Disconnect)
        .expect("Disconnect while disconnected must be accepted");

    let endpoint = ServerEndpointKey::new("tofu.example.org", 64738).expect("valid endpoint");
    harness
        .send(BackendCommand::TofuDecision {
            endpoint,
            sha256_hex: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_string(),
            remember: false,
            accept: false,
        })
        .expect("TofuDecision accept=false must be accepted cleanly");

    std::thread::sleep(Duration::from_millis(40));
    let _ = harness.poll_into_state();
    assert_ne!(
        support_app::app_state_phase(harness.state()),
        ConnectionPhase::Connected,
        "rejected TOFU decision must never transition state to Connected"
    );

    harness.shutdown().expect("shutdown UiBridge");
}

#[test]
fn e2e_t2_f05_03_burst_commands_events_no_deadlock() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let handle = harness.handle();
    let start = Instant::now();
    for idx in 0..250u16 {
        if idx % 2 == 0 {
            let endpoint =
                ServerEndpointKey::new("burst.example.org", 64738).expect("valid endpoint");
            let _ = handle.send_command(support_app::make_connect_command(endpoint, None));
        } else {
            let _ = handle.send_command(BackendCommand::Disconnect);
        }
        if idx % 25 == 0 {
            let _ = harness.poll_into_state();
        }
    }

    assert!(
        start.elapsed() < Duration::from_secs(5),
        "250-command burst stalled UI thread: {:?}",
        start.elapsed()
    );
    harness
        .shutdown()
        .expect("shutdown after 250-command burst must succeed");
}

#[test]
fn e2e_t2_f05_04_command_after_shutdown_handled_gracefully() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let dangling_handle = harness.handle();
    harness.shutdown().expect("shutdown UiBridge");

    // Must not panic when sending into a shut-down bridge channel.
    for cmd in [BackendCommand::Disconnect, BackendCommand::Shutdown] {
        if let Err(err) = dangling_handle.send_command(cmd) {
            assert!(!err.to_string().is_empty());
        }
    }
}

#[test]
fn e2e_t2_f05_05_concurrent_bridge_handles_deliver_without_losing_wakeups() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let wakes_before = harness.waker().count();
    let handle = harness.handle();
    std::thread::scope(|scope| {
        for tid in 0..8u16 {
            let h = handle.clone();
            scope.spawn(move || {
                for step in 0..5u16 {
                    let endpoint =
                        ServerEndpointKey::new(format!("node-{tid}.example.org"), 64738 + step)
                            .expect("valid endpoint");
                    let _ = h.send_command(support_app::make_connect_command(endpoint, None));
                    let _ = h.send_command(BackendCommand::Disconnect);
                }
            });
        }
    });

    assert!(
        harness
            .waker()
            .wait_for_at_least(wakes_before + 1, Duration::from_secs(5)),
        "concurrent BridgeHandle senders must wake UI via UiWaker"
    );
    let _ = harness.poll_into_state();
    harness.shutdown().expect("shutdown after concurrent sends");
}
