use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, BackendCommand, ConnectionPhase, NoticeLevel};
use emumble_core::ids::{ServerEndpointKey, ServerId, UserKey};
use tempfile::TempDir;

use crate::support_app;

#[test]
fn e2e_t3_02_workspace_separation_and_async_ui_bridge() {
    let core_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-core"));
    let core_deps = support_app::direct_dependency_names(&core_manifest);
    assert!(
        !core_deps
            .iter()
            .any(|d| d == "rune" || d.starts_with("rune-")),
        "emumble-core must have zero rune dependencies: {core_deps:?}"
    );

    let app_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-app"));
    let app_deps = support_app::direct_dependency_names(&app_manifest);
    assert!(app_deps.iter().any(|d| d == "emumble-core"));
    assert!(app_deps.iter().any(|d| d == "rune"));
    assert!(app_deps.iter().any(|d| d == "tokio"));

    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.state.saw_backend_ready,
        "headless Rune runtime must receive BackendReady via emumble-core UiWaker"
    );
    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }
}

#[test]
fn e2e_t3_03_core_events_drive_ui_bridge_transitions() {
    fn assert_send_static<T: Send + 'static>() {}
    assert_send_static::<BackendCommand>();
    assert_send_static::<AppEvent>();
    assert_send_static::<ConnectionPhase>();
    assert_send_static::<NoticeLevel>();
    assert_send_static::<emumble_app::bridge::BridgeHandle>();

    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let endpoint = ServerEndpointKey::new("pair-f2-f5.example.org", 64738).expect("valid endpoint");
    harness
        .send(support_app::make_connect_command(endpoint.clone(), None))
        .expect("send Connect");
    harness
        .send(BackendCommand::TofuDecision {
            endpoint: endpoint.clone(),
            sha256_hex: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_string(),
            remember: false,
            accept: false,
        })
        .expect("send TofuDecision");
    harness
        .send(BackendCommand::Disconnect)
        .expect("send Disconnect");

    let wakes_before = harness.waker().count();
    let _ = harness.wait_and_poll(wakes_before, Duration::from_secs(1));

    // Also verify AppState consumes every core AppEvent variant accurately.
    let cert_summary = support_app::make_tofu_summary(
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "CN=pair-f2-f5.example.org",
        "CN=TestCA",
    );
    assert!(support_app::app_state_apply_event(
        harness.state_mut(),
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting)
    ));
    assert!(support_app::app_state_apply_event(
        harness.state_mut(),
        AppEvent::TofuChallenge {
            endpoint,
            cert: cert_summary,
            previous_sha256: Some("aaaa".to_string()),
        }
    ));
    assert!(
        !support_app::app_state_apply_event(
            harness.state_mut(),
            AppEvent::ConnectionStateChanged(ConnectionPhase::TofuPromptRequired)
        ),
        "TofuChallenge already sets TofuPromptRequired; redundant state event must deduplicate"
    );
    assert_eq!(
        support_app::app_state_phase(harness.state()),
        ConnectionPhase::TofuPromptRequired
    );
    for level in support_app::sample_notice_levels() {
        assert!(support_app::app_state_apply_event(
            harness.state_mut(),
            AppEvent::Notification {
                level,
                message: format!("notice-{level:?}"),
            }
        ));
    }

    harness.shutdown().expect("shutdown bridge cleanly");
}

#[test]
fn e2e_t3_04_core_models_structured_tracing_no_leaks() {
    let secret_pw = "PairSecret_T304!";
    let endpoint = ServerEndpointKey::new("Traced.Example.ORG", 64738).expect("valid endpoint");
    let server_id = ServerId::new_v4();
    let override_key = support_app::make_user_override_key(
        server_id.clone(),
        UserKey::CertHash("AABBCCDDEEFF".to_string()),
    );
    let err_proto = EmumbleError::Protocol("unexpected handshake EOF".to_string());
    let err_val = EmumbleError::Validation("invalid port 0".to_string());
    let cmd = support_app::make_connect_command(endpoint.clone(), Some(secret_pw.to_string()));
    let event = AppEvent::Notification {
        level: NoticeLevel::Warning,
        message: "reconnecting soon".to_string(),
    };

    let ((), log_output) = support_app::with_captured_tracing("debug", || {
        tracing::error!(error = %err_proto, ?err_val, "protocol & validation errors");
        tracing::info!(
            ?endpoint,
            ?override_key,
            ?cmd,
            ?event,
            "core event telemetry"
        );
    });

    assert!(log_output.contains("traced.example.org"));
    assert!(log_output.contains("unexpected handshake EOF"));
    assert!(log_output.contains("reconnecting soon"));
    assert!(
        !log_output.contains(secret_pw),
        "structured tracing output must redact Connect password"
    );
}

#[test]
fn e2e_t3_05_logging_and_ui_bridge_non_blocking() {
    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("logs");
    let guard = support_app::init_logging_for_dir(&logs_dir).expect("init_logging succeeds");

    let (max_frame_dt, log_output) = support_app::with_captured_tracing("info", || {
        let mut rt = support_app::build_headless_rune_app_runtime();
        let mut max_dt = Duration::ZERO;

        let handle = rt
            .state
            .handle
            .clone()
            .expect("Rune setup initialized bridge");
        let endpoint =
            ServerEndpointKey::new("nonblocking.example.org", 64738).expect("valid endpoint");
        handle
            .send_command(support_app::make_connect_command(endpoint, None))
            .expect("send connect");

        for _ in 0..8 {
            let t0 = Instant::now();
            let _ = rt.frame(1.0 / 60.0);
            let elapsed = t0.elapsed();
            if elapsed > max_dt {
                max_dt = elapsed;
            }
            tracing::info!(elapsed_us = elapsed.as_micros(), "ui frame stepped");
            std::thread::sleep(Duration::from_millis(2));
        }

        if let Some(mut bridge) = rt.state.bridge.take() {
            bridge.shutdown();
        }
        max_dt
    });

    assert!(
        max_frame_dt < Duration::from_millis(100),
        "UI frame stepping with active tracing + UiBridge must not block: {max_frame_dt:?}"
    );
    assert!(log_output.contains("ui frame stepped"));
    drop(guard);
}
