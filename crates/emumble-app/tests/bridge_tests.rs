use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use emumble_app::bridge::{
    BackendHandler, BridgeConfig, BridgeError, BridgeHandle, CoordinatorControl,
    DefaultBackendHandler, EventEmitter, UiBridge,
};
use emumble_app::logging::{
    LOG_FILE_NAME, LoggingStatus, REDACTED, Redacted, build_env_filter, build_subscriber,
    init_logging, redact_opt, redact_pem, redact_secret, redact_url, start_file_writer, try_init,
};
use emumble_app::state::{AppState, MAX_NOTIFICATIONS, PendingTofuChallenge};
use emumble_core::{
    AppEvent, BackendCommand, ConnectionPhase, IdentityId, NoopUiWaker, NoticeLevel,
    ServerEndpointKey, ServerId, TrustedServerCertSummary, UiWaker,
};
use tracing_subscriber::fmt::MakeWriter;

const TEST_WAIT_TIMEOUT: Duration = Duration::from_secs(3);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{pid}-{nanos}-{seq}"));
        fs::create_dir_all(&path).expect("create isolated test temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Default)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl SharedBuffer {
    fn contents(&self) -> String {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&guard).into_owned()
    }
}

struct SharedBufferWriter(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuffer {
    type Writer = SharedBufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        SharedBufferWriter(Arc::clone(&self.0))
    }
}

struct CountingWaker {
    count: AtomicUsize,
    notify: Mutex<usize>,
    cvar: Condvar,
}

impl CountingWaker {
    fn new() -> Self {
        Self {
            count: AtomicUsize::new(0),
            notify: Mutex::new(0),
            cvar: Condvar::new(),
        }
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    fn wait_for_at_least(&self, target: usize, timeout: Duration) -> bool {
        let guard = self.notify.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = self
            .cvar
            .wait_timeout_while(guard, timeout, |val| *val < target)
            .unwrap_or_else(|e| e.into_inner());
        *guard >= target
    }
}

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.count.fetch_add(1, Ordering::Release);
        let mut guard = self.notify.lock().unwrap_or_else(|e| e.into_inner());
        *guard += 1;
        self.cvar.notify_all();
    }
}

fn sample_endpoint() -> ServerEndpointKey {
    ServerEndpointKey::new("Voice.Example.COM", 64738).expect("valid endpoint")
}

fn sample_cert(sha256_hex: &str) -> TrustedServerCertSummary {
    TrustedServerCertSummary {
        sha256_hex: sha256_hex.to_owned(),
        sha1_hex: Some("aabbccdd".to_owned()),
        subject: Some("CN=voice.example.com".to_owned()),
        issuer: Some("CN=voice.example.com".to_owned()),
        valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
        valid_until: Some("2027-01-01T00:00:00Z".to_owned()),
    }
}

fn wait_for_raw_events(
    handle: &BridgeHandle,
    min_count: usize,
    timeout: Duration,
) -> Vec<AppEvent> {
    let deadline = Instant::now() + timeout;
    let mut collected = Vec::new();
    while collected.len() < min_count && Instant::now() < deadline {
        let batch = handle.drain_raw();
        if batch.is_empty() {
            thread::sleep(Duration::from_millis(5));
        } else {
            collected.extend(batch);
        }
    }
    collected
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    pred()
}

// --- F4: Structured Logging Tests ---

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
fn logging_redacts_secrets_and_urls_and_pem() {
    let secret = "super-secret-password-999";
    assert_eq!(redact_secret(secret), REDACTED);
    assert_eq!(redact_opt(Some(secret)), Some(REDACTED));
    assert_eq!(redact_opt(None), None);

    let wrapped = Redacted::new(secret.to_owned());
    assert_eq!(format!("{wrapped:?}"), REDACTED);
    assert_eq!(format!("{wrapped}"), REDACTED);
    assert_eq!(wrapped.expose(), secret);
    assert_eq!(wrapped.into_inner(), secret);

    let url = "wss://alice:p@ssword@[::1]:8443/room?Token=abc123&room=lobby#API_KEY=xyz789&view=1";
    let redacted_url = redact_url(url);
    assert!(!redacted_url.contains("alice"), "url={redacted_url}");
    assert!(!redacted_url.contains("p@ssword"), "url={redacted_url}");
    assert!(!redacted_url.contains("abc123"), "url={redacted_url}");
    assert!(!redacted_url.contains("xyz789"), "url={redacted_url}");
    assert!(
        redacted_url.contains("[::1]:8443/room"),
        "url={redacted_url}"
    );
    assert!(redacted_url.contains("room=lobby"), "url={redacted_url}");
    assert!(redacted_url.contains("view=1"), "url={redacted_url}");
    assert!(redacted_url.contains(REDACTED), "url={redacted_url}");

    let pem_closed =
        "prefix\n-----BEGIN PRIVATE KEY-----\nMIISECRETKEYDATA\n-----END PRIVATE KEY-----\nsuffix";
    let pem_closed_out = redact_pem(pem_closed);
    assert!(pem_closed_out.contains("prefix"));
    assert!(pem_closed_out.contains("suffix"));
    assert!(!pem_closed_out.contains("MIISECRETKEYDATA"));

    let pem_open = "before -----BEGIN CERTIFICATE-----\nUNCLOSEDSECRET";
    let pem_open_out = redact_pem(pem_open);
    assert!(pem_open_out.contains("before "));
    assert!(!pem_open_out.contains("UNCLOSEDSECRET"));

    // Verify DefaultBackendHandler logging and emitted events never leak passwords.
    let (filter, _) = build_env_filter(Some("debug"));
    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);
    let mut direct_handler = DefaultBackendHandler::default();
    let (emitter, mut event_rx) = EventEmitter::channel(8, Arc::new(NoopUiWaker));
    let cmd = BackendCommand::Connect {
        bookmark_id: Some(ServerId::parse("srv-1").expect("valid server id")),
        endpoint: sample_endpoint(),
        username: "alice".to_owned(),
        password: Some(secret.to_owned()),
        identity_id: Some(IdentityId::parse("id-1").expect("valid identity id")),
    };
    let captured_direct = buf.clone();
    tracing::subscriber::with_default(subscriber, || {
        direct_handler.handle_command(cmd.clone(), &emitter);
    });
    let out = captured_direct.contents();
    assert!(
        out.contains(REDACTED),
        "expected [REDACTED] in handler logs: {out}"
    );
    assert!(
        out.contains("has_password=true"),
        "expected has_password=true in handler logs: {out}"
    );
    assert!(
        !out.contains(secret),
        "password leaked into handler logs: {out}"
    );
    while let Ok(event) = event_rx.try_recv() {
        let rendered = format!("{event:?}");
        assert!(
            !rendered.contains(secret),
            "direct event leaked password: {rendered}"
        );
    }

    // Exercise DefaultBackendHandler through the live bridge and verify notices omit secret.
    let bridge = UiBridge::start_with_handler(
        Arc::new(NoopUiWaker),
        BridgeConfig::default(),
        DefaultBackendHandler::default(),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let _ = wait_for_raw_events(&handle, 1, TEST_WAIT_TIMEOUT);
    handle.send_command(cmd).expect("send connect");
    let events = wait_for_raw_events(&handle, 3, TEST_WAIT_TIMEOUT);
    for event in &events {
        let rendered = format!("{event:?}");
        assert!(
            !rendered.contains(secret),
            "event leaked password: {rendered}"
        );
    }
}

#[test]
fn rustls_aws_lc_rs_provider_install_is_idempotent() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
}

// --- F5: AppState & Bridge Tests ---

#[test]
fn app_state_defaults_and_view_helpers() {
    fn assert_bounds<T: Clone + std::fmt::Debug + Default + PartialEq + Eq + 'static>() {}
    assert_bounds::<AppState>();

    let mut state = AppState::default();
    assert_eq!(state.connection_phase, ConnectionPhase::Disconnected);
    assert!(!state.is_connected());
    assert!(state.pending_tofu.is_none());
    assert!(state.notifications.is_empty());
    assert!(!state.backend_ready);

    let expected_labels = [
        (ConnectionPhase::Disconnected, "Disconnected"),
        (ConnectionPhase::Connecting, "Connecting"),
        (
            ConnectionPhase::TofuPromptRequired,
            "Certificate verification required",
        ),
        (ConnectionPhase::Connected, "Connected"),
        (ConnectionPhase::Reconnecting, "Reconnecting"),
        (ConnectionPhase::Disconnecting, "Disconnecting"),
    ];
    for (phase, label) in expected_labels {
        state.connection_phase = phase;
        assert_eq!(state.status_label(), label);
        assert_eq!(state.is_connected(), phase == ConnectionPhase::Connected);
    }

    // Smoke-build element tree without invoking GPU or windowing.
    state.backend_ready = true;
    state.pending_tofu = Some(PendingTofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("abcdef0123456789"),
        previous_sha256: Some("0011223344556677".to_owned()),
    });
    state.push_notification(NoticeLevel::Warning, "test notice".to_owned());
    let _el = emumble_app::state::render(&state);
}

#[test]
fn app_state_apply_event_deduplication() {
    let mut state = AppState::default();

    assert!(state.apply_event(AppEvent::BackendReady));
    assert!(!state.apply_event(AppEvent::BackendReady));

    assert!(!state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));
    assert!(!state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));

    let challenge_event = AppEvent::TofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("aabbccdd"),
        previous_sha256: None,
    };
    assert!(state.apply_event(challenge_event.clone()));
    assert_eq!(state.connection_phase, ConnectionPhase::TofuPromptRequired);
    assert!(state.pending_tofu.is_some());
    assert!(!state.apply_event(challenge_event));

    let changed_challenge = AppEvent::TofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("11223344"),
        previous_sha256: Some("aabbccdd".to_owned()),
    };
    assert!(state.apply_event(changed_challenge));

    // Leaving TofuPromptRequired clears pending_tofu.
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(state.pending_tofu.is_none());

    // Stale pending_tofu cleared even on same-phase transition away from TofuPromptRequired.
    state.pending_tofu = Some(PendingTofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("deadbeef"),
        previous_sha256: None,
    });
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(state.pending_tofu.is_none());

    // TofuPromptRequired without a challenge sets phase cleanly.
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::TofuPromptRequired
    )));
    assert_eq!(state.connection_phase, ConnectionPhase::TofuPromptRequired);
    assert!(state.pending_tofu.is_none());
}

#[test]
fn app_state_notifications_bounded_fifo_and_equality() {
    let mut state = AppState::default();
    let total = MAX_NOTIFICATIONS + 25;
    for i in 0..total {
        let changed = state.apply_event(AppEvent::Notification {
            level: NoticeLevel::Info,
            message: format!("msg-{i}"),
        });
        assert!(changed);
    }

    assert_eq!(state.notifications.len(), MAX_NOTIFICATIONS);
    assert_eq!(state.notifications.first().unwrap().1, "msg-25");
    assert_eq!(
        state.notifications.last().unwrap().1,
        format!("msg-{}", total - 1)
    );

    let mut cloned = state.clone();
    assert_eq!(state, cloned);
    cloned.notifications[0].1 = "different".to_owned();
    assert_ne!(state, cloned);

    // Identical notifications at capacity remain bounded and still return true.
    let mut same = AppState::default();
    for _ in 0..MAX_NOTIFICATIONS + 5 {
        assert!(same.apply_event(AppEvent::Notification {
            level: NoticeLevel::Info,
            message: "repeat".to_owned(),
        }));
    }
    assert_eq!(same.notifications.len(), MAX_NOTIFICATIONS);
}

#[test]
fn bridge_emits_backend_ready_and_wakes_ui() {
    let waker = Arc::new(CountingWaker::new());
    let bridge = UiBridge::start(waker.clone()).expect("start bridge");
    assert!(waker.wait_for_at_least(1, TEST_WAIT_TIMEOUT));

    let mut state = AppState::default();
    assert!(bridge.handle().drain_events(&mut state));
    assert!(state.backend_ready);
    assert!(!bridge.handle().drain_events(&mut state));
}

#[test]
fn bridge_connect_disconnect_tofu_lifecycle_honest_phase1() {
    let bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
    let handle = bridge.handle();

    let mut all_events = wait_for_raw_events(&handle, 1, TEST_WAIT_TIMEOUT);
    assert!(all_events.contains(&AppEvent::BackendReady));

    // Invalid endpoint (mutated public field bypassing ServerEndpointKey::new).
    let mut invalid_endpoint = sample_endpoint();
    invalid_endpoint.port = 0;
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: invalid_endpoint,
            username: "alice".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("send invalid connect");

    // Invalid username.
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: sample_endpoint(),
            username: "   ".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("send blank username connect");

    // Valid connect with secret password.
    let secret = "connect-secret-value-42";
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: Some(ServerId::new_v4()),
            endpoint: sample_endpoint(),
            username: "alice".to_owned(),
            password: Some(secret.to_owned()),
            identity_id: None,
        })
        .expect("send valid connect");

    // Disconnect while already disconnected.
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("send disconnect");

    // Invalid TOFU hex.
    handle
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "xyz".to_owned(),
            remember: true,
            accept: true,
        })
        .expect("send invalid tofu decision");

    // Valid TOFU accept & reject.
    handle
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "aabbccdd".to_owned(),
            remember: true,
            accept: true,
        })
        .expect("send accept tofu");
    handle
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "aabbccdd".to_owned(),
            remember: false,
            accept: false,
        })
        .expect("send reject tofu");

    // Shutdown command closes bridge.
    handle
        .send_command(BackendCommand::Shutdown)
        .expect("send shutdown");
    assert_eq!(
        handle.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );

    all_events.extend(wait_for_raw_events(&handle, 11, TEST_WAIT_TIMEOUT));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || handle.is_closed()));

    for event in &all_events {
        assert_ne!(
            *event,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Connected),
            "Phase 1 must never emit ConnectionPhase::Connected"
        );
        let debug = format!("{event:?}");
        assert!(!debug.contains(secret), "event leaked password: {debug}");
    }
    assert!(all_events.contains(&AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));
    assert!(all_events.contains(&AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(all_events.iter().any(|ev| matches!(
        ev,
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            message
        } if message.contains("Phase 1")
    )));
}

#[test]
fn bridge_custom_handler_tofu_challenge_and_waker_counts() {
    struct TofuTestHandler;

    impl BackendHandler for TofuTestHandler {
        fn handle_command(
            &mut self,
            cmd: BackendCommand,
            events: &EventEmitter,
        ) -> CoordinatorControl {
            match cmd {
                BackendCommand::Connect { endpoint, .. } => {
                    events.emit(AppEvent::TofuChallenge {
                        endpoint,
                        cert: sample_cert("deadbeef"),
                        previous_sha256: Some("00112233".to_owned()),
                    });
                    CoordinatorControl::Continue
                }
                BackendCommand::TofuDecision { .. } => {
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnected,
                    ));
                    CoordinatorControl::Continue
                }
                BackendCommand::Shutdown => CoordinatorControl::Stop,
                BackendCommand::Disconnect => CoordinatorControl::Continue,
            }
        }
    }

    // 1. set_waker wakes immediately when events are already queued.
    let initial_waker = Arc::new(CountingWaker::new());
    let bridge = UiBridge::start_with_handler(
        initial_waker.clone(),
        BridgeConfig::default(),
        TofuTestHandler,
    )
    .expect("start custom bridge");
    assert!(initial_waker.wait_for_at_least(1, TEST_WAIT_TIMEOUT));

    let late_waker = Arc::new(CountingWaker::new());
    bridge.set_waker(late_waker.clone());
    assert!(
        late_waker.count() >= 1,
        "set_waker should wake when BackendReady is pending"
    );

    // 2. Re-entrant drain_events inside wake() must never deadlock.
    struct ReentrantWaker {
        handle: OnceLock<BridgeHandle>,
        state: Mutex<AppState>,
        wakes: AtomicUsize,
    }

    impl UiWaker for ReentrantWaker {
        fn wake(&self) {
            self.wakes.fetch_add(1, Ordering::Release);
            if let Some(handle) = self.handle.get() {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let _ = handle.drain_events(&mut state);
            }
        }
    }

    let reentrant = Arc::new(ReentrantWaker {
        handle: OnceLock::new(),
        state: Mutex::new(AppState::default()),
        wakes: AtomicUsize::new(0),
    });
    let _ = reentrant.handle.set(bridge.handle());
    bridge.set_waker(reentrant.clone());

    bridge
        .handle()
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: sample_endpoint(),
            username: "alice".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("send connect");

    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let state = reentrant.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connection_phase == ConnectionPhase::TofuPromptRequired
            && state.pending_tofu.is_some()
            && state.backend_ready
    }));

    bridge
        .handle()
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "deadbeef".to_owned(),
            remember: true,
            accept: false,
        })
        .expect("send tofu decision");

    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let state = reentrant.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connection_phase == ConnectionPhase::Disconnected && state.pending_tofu.is_none()
    }));
}

#[test]
fn bridge_drain_events_returns_false_on_empty_and_noop_events() {
    struct DuplicateHandler;

    impl BackendHandler for DuplicateHandler {
        fn handle_command(
            &mut self,
            cmd: BackendCommand,
            events: &EventEmitter,
        ) -> CoordinatorControl {
            if matches!(cmd, BackendCommand::Disconnect) {
                events.emit(AppEvent::BackendReady);
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
            }
            CoordinatorControl::Continue
        }
    }

    let waker = Arc::new(CountingWaker::new());
    let bridge =
        UiBridge::start_with_handler(waker.clone(), BridgeConfig::default(), DuplicateHandler)
            .expect("start bridge");
    assert!(waker.wait_for_at_least(1, TEST_WAIT_TIMEOUT));

    let mut state = AppState::default();
    assert!(bridge.handle().drain_events(&mut state));
    assert!(!bridge.handle().drain_events(&mut state));

    bridge
        .handle()
        .send_command(BackendCommand::Disconnect)
        .expect("send disconnect");
    assert!(waker.wait_for_at_least(3, TEST_WAIT_TIMEOUT));
    assert!(!bridge.handle().drain_events(&mut state));
}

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
fn bridge_closed_channel_and_post_shutdown_rejection() {
    struct StopImmediatelyHandler;

    impl BackendHandler for StopImmediatelyHandler {
        fn handle_command(
            &mut self,
            _cmd: BackendCommand,
            _events: &EventEmitter,
        ) -> CoordinatorControl {
            CoordinatorControl::Stop
        }
    }

    // Handler returning CoordinatorControl::Stop closes bridge.
    let stop_bridge = UiBridge::start_with_handler(
        Arc::new(NoopUiWaker),
        BridgeConfig::default(),
        StopImmediatelyHandler,
    )
    .expect("start stop bridge");
    let stop_handle = stop_bridge.handle();
    let _ = wait_for_raw_events(&stop_handle, 1, TEST_WAIT_TIMEOUT);
    stop_handle
        .send_command(BackendCommand::Disconnect)
        .expect("send stop trigger");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || stop_handle.is_closed()));
    assert_eq!(
        stop_handle.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );
    let mut state = AppState::default();
    let _ = stop_handle.drain_events(&mut state);
    assert!(!stop_handle.drain_events(&mut state));

    // Dropped UiBridge with retained BridgeHandle.
    let retained = {
        let bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
        bridge.handle()
    };
    assert!(retained.is_closed());
    assert_eq!(
        retained.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );
}

#[test]
fn bridge_double_shutdown_and_drop_are_idempotent() {
    let mut bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
    bridge.shutdown();
    bridge.shutdown();
    assert!(bridge.handle().is_closed());
    drop(bridge);

    let bare = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bare bridge");
    drop(bare);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current_thread runtime");
    rt.block_on(async {
        let inside = UiBridge::start(Arc::new(NoopUiWaker)).expect("start inside runtime");
        drop(inside);
    });
}

#[test]
fn bridge_invalid_config_rejected_without_panic() {
    let bad_configs = [
        BridgeConfig {
            command_capacity: 0,
            ..BridgeConfig::default()
        },
        BridgeConfig {
            event_capacity: 0,
            ..BridgeConfig::default()
        },
        BridgeConfig {
            worker_threads: Some(0),
            ..BridgeConfig::default()
        },
    ];

    for config in bad_configs {
        let err = match UiBridge::start_with_config(Arc::new(NoopUiWaker), config) {
            Ok(_) => panic!("expected invalid config to fail"),
            Err(err) => err,
        };
        assert!(
            matches!(err, BridgeError::RuntimeInit(_)),
            "unexpected err: {err:?}"
        );
    }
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
