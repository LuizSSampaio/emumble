use std::fs;
use std::sync::{Arc, Barrier};
use std::thread;

use emumble_app::logging::{
    LOG_FILE_NAME, LoggingStatus, build_env_filter, build_subscriber, init_logging,
    start_file_writer, try_init,
};

use crate::helpers::{SharedBuffer, TempDirGuard};

#[test]
fn logging_init_is_idempotent_and_thread_safe() {
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));
    let mut joins = Vec::with_capacity(threads);

    for _ in 0..threads {
        let barrier = Arc::clone(&barrier);
        joins.push(thread::spawn(move || {
            barrier.wait();
            let guard = init_logging(None);
            let status = guard.status();
            drop(guard);
            status
        }));
    }

    let statuses: Vec<LoggingStatus> = joins
        .into_iter()
        .map(|join| join.join().expect("init_logging thread should not panic"))
        .collect();
    let initialized_count = statuses
        .iter()
        .filter(|&&s| s == LoggingStatus::Initialized)
        .count();
    assert_eq!(initialized_count, 1);

    let temp = TempDirGuard::new("emumble-log-idempotent");
    let skipped_dir = temp.path().join("must-not-be-created");
    let second = init_logging(Some(&skipped_dir));
    assert_eq!(second.status(), LoggingStatus::AlreadyInitialized);
    assert!(second.file_path().is_none());
    assert!(!skipped_dir.exists());
    assert_eq!(try_init(), LoggingStatus::AlreadyInitialized);
}

#[test]
fn logging_build_env_filter_defaults_valid_and_trimmed() {
    for empty_spec in [None, Some(""), Some("   "), Some(", ,  ,")] {
        let (filter, warning) = build_env_filter(empty_spec);
        assert!(warning.is_none(), "unexpected warning for {empty_spec:?}");
        let rendered = filter.to_string();
        assert!(rendered.contains("info"), "filter={rendered}");
        assert!(rendered.contains("emumble=debug"), "filter={rendered}");
    }

    let (filter, warning) = build_env_filter(Some("  warn ,  emumble_app=trace , "));
    assert!(warning.is_none(), "unexpected warning: {warning:?}");
    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "other_crate", "hidden-info");
        tracing::warn!(target: "other_crate", "visible-warn");
        tracing::trace!(target: "emumble_app::test", "visible-trace");
    });

    let out = buf.contents();
    assert!(!out.contains("hidden-info"), "out={out}");
    assert!(out.contains("visible-warn"), "out={out}");
    assert!(out.contains("visible-trace"), "out={out}");
}

#[test]
fn logging_malformed_filter_falls_back_cleanly() {
    for bad in ["emumble=not_a_level", "=bad", "[unclosed", "!invalid"] {
        let (filter, warning) = build_env_filter(Some(bad));
        assert!(
            warning.is_some(),
            "expected warning for malformed spec {bad:?}"
        );

        let buf = SharedBuffer::default();
        let subscriber = build_subscriber(filter, buf.clone(), false, None);
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "emumble_app", "fallback-info-{bad}");
            tracing::debug!(target: "emumble_app", "fallback-debug-{bad}");
            tracing::trace!(target: "emumble_app", "fallback-trace-hidden");
        });

        let out = buf.contents();
        assert!(out.contains(&format!("fallback-info-{bad}")), "out={out}");
        assert!(out.contains(&format!("fallback-debug-{bad}")), "out={out}");
        assert!(!out.contains("fallback-trace-hidden"), "out={out}");
    }
}

#[test]
fn logging_structured_subscriber_emits_timestamp_level_target_and_filters() {
    let (filter, warning) = build_env_filter(None);
    assert!(warning.is_none());

    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "emumble_app::probe", "hello-structured");
        tracing::debug!(target: "emumble_core::probe", "core-debug-visible");
        tracing::debug!(target: "external_noise", "external-debug-hidden");
    });

    let out = buf.contents();
    assert!(
        !out.contains("\x1b["),
        "ANSI escapes must be disabled: {out}"
    );
    assert!(out.contains("INFO"), "missing level in {out}");
    assert!(out.contains("DEBUG"), "missing debug level in {out}");
    assert!(
        out.contains("emumble_app::probe"),
        "missing target in {out}"
    );
    assert!(out.contains("hello-structured"), "missing message in {out}");
    assert!(
        out.contains("core-debug-visible"),
        "missing core debug in {out}"
    );
    assert!(
        !out.contains("external-debug-hidden"),
        "external debug leaked: {out}"
    );

    let first_line = out.lines().next().expect("at least one log line");
    let ts = first_line
        .split_whitespace()
        .next()
        .expect("timestamp token");
    assert!(
        ts.contains('T') && ts.ends_with('Z'),
        "expected ISO-8601 UTC timestamp, got {ts:?}"
    );
}

#[test]
fn logging_creates_log_dir_appends_flushes_and_sets_0600_unix() {
    let temp = TempDirGuard::new("emumble-log-file");
    let logs_dir = temp.path().join("nested").join("logs");

    {
        let writer = start_file_writer(&logs_dir).expect("start first file writer");
        assert_eq!(writer.path(), logs_dir.join(LOG_FILE_NAME));
        let (filter, _) = build_env_filter(Some("debug"));
        let subscriber = build_subscriber(
            filter,
            SharedBuffer::default(),
            false,
            Some(writer.make_writer()),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "emumble_app::file", "first-log-marker");
        });
        writer.flush().expect("flush first writer");
        assert_eq!(writer.dropped_events(), 0);
    }

    {
        let writer = start_file_writer(&logs_dir).expect("start second file writer");
        let (filter, _) = build_env_filter(Some("debug"));
        let subscriber = build_subscriber(
            filter,
            SharedBuffer::default(),
            false,
            Some(writer.make_writer()),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(target: "emumble_app::file", "second-log-marker");
        });
        writer.flush().expect("flush second writer");
        assert_eq!(writer.dropped_events(), 0);
    }

    let log_file = logs_dir.join(LOG_FILE_NAME);
    let contents = fs::read_to_string(&log_file).expect("read emumble.log");
    assert!(contents.contains("first-log-marker"), "contents={contents}");
    assert!(
        contents.contains("second-log-marker"),
        "contents={contents}"
    );
    assert!(
        !contents.contains("\x1b["),
        "file log must not contain ANSI escapes: {contents}"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(&logs_dir)
            .expect("stat logs_dir")
            .permissions()
            .mode()
            & 0o777;
        let file_mode = fs::metadata(&log_file)
            .expect("stat emumble.log")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            dir_mode, 0o700,
            "expected 0o700 on logs_dir, got {dir_mode:o}"
        );
        assert_eq!(
            file_mode, 0o600,
            "expected 0o600 on emumble.log, got {file_mode:o}"
        );
    }
}

#[test]
fn logging_unwritable_dir_falls_back_without_panicking() {
    let temp = TempDirGuard::new("emumble-log-unwritable");
    let blocker = temp.path().join("not-a-dir");
    fs::write(&blocker, b"regular-file").expect("create regular file blocker");

    let child_logs = blocker.join("logs");
    assert!(start_file_writer(&child_logs).is_err());
    assert!(start_file_writer(&blocker).is_err());

    let (filter, _) = build_env_filter(None);
    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "emumble_app", "stderr-fallback-still-works");
    });
    assert!(buf.contents().contains("stderr-fallback-still-works"));
}

#[test]
fn rustls_aws_lc_rs_provider_install_is_idempotent() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
}
