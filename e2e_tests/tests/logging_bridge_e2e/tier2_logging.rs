use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_core::ids::ServerEndpointKey;
use tempfile::TempDir;

use crate::support_app;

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
