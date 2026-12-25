mod support_app;

use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, BackendCommand, ConnectionPhase, NoticeLevel};
use emumble_core::ids::{IdentityId, ServerEndpointKey, ServerId, UserKey};
use rustls::{ClientConfig, RootCertStore};
use sha2::Digest;
use tempfile::TempDir;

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

#[test]
fn e2e_t3_06_tracing_redacts_server_bookmark_secrets() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let secret_pw = "BookmarkPw_T306!";
    let secret_tok_a = "AccessTok_T306_Alpha";
    let secret_tok_b = "AccessTok_T306_Beta";

    let bookmark = support_app::new_bookmark(
        "Redaction Guild",
        "voice.redacted.example",
        64738,
        "bob",
        Some(secret_pw),
        vec![secret_tok_a.to_string(), secret_tok_b.to_string()],
        None,
    );
    support_app::store_add_bookmark(&mut store, bookmark).expect("save bookmark");
    drop(store);

    let reloaded_store = support_app::open_store(paths).expect("reopen store");
    let loaded = support_app::store_bookmarks(&reloaded_store);
    assert_eq!(loaded.len(), 1);

    let dbg = format!("{:?}", loaded[0]);
    assert!(!dbg.contains(secret_pw));
    assert!(!dbg.contains(secret_tok_a));
    assert!(!dbg.contains(secret_tok_b));

    let ((), logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(bookmark = ?loaded[0], "loaded persisted bookmark");
    });
    assert!(logs.contains("Redaction Guild"));
    assert!(logs.contains("voice.redacted.example"));
    assert!(!logs.contains(secret_pw));
    assert!(!logs.contains(secret_tok_a));
    assert!(!logs.contains(secret_tok_b));
}

#[test]
fn e2e_t3_07_tracing_logs_identity_hashes_without_key_secrets() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let id = IdentityId::parse("team_cert_t307").expect("valid IdentityId");
    let secret_key_marker = "SecretKeyBody_T307_PrivateMaterial";
    let pem_bytes = format!(
        "-----BEGIN CERTIFICATE-----\nMIIB_PUBLIC_CERT\n-----END CERTIFICATE-----\n\
         -----BEGIN PRIVATE KEY-----\n{secret_key_marker}\n-----END PRIVATE KEY-----\n"
    )
    .into_bytes();

    let sha1: String = sha1::Sha1::digest(&pem_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sha256: String = sha2::Sha256::digest(&pem_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let meta = support_app::store_create_managed_identity(
        &mut store,
        id,
        "Team Identity",
        "pem",
        &pem_bytes,
    )
    .expect("create managed identity");
    drop(store);

    let reloaded = support_app::open_store(paths).expect("reopen store");
    let metas = support_app::store_list_identities(&reloaded);
    assert_eq!(metas.len(), 1);

    let meta_dbg = format!("{:?}", metas[0]);
    assert!(!meta_dbg.contains(secret_key_marker));
    assert!(
        meta_dbg.to_ascii_lowercase().contains(&sha1)
            || meta_dbg.to_ascii_lowercase().contains(&sha256)
    );

    let ((), logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(identity = ?meta, reloaded_list = ?metas, "client identity active");
    });
    let lower_logs = logs.to_ascii_lowercase();
    assert!(
        lower_logs.contains(&sha1) || lower_logs.contains(&sha256),
        "tracing output should include identity fingerprint hashes: {logs}"
    );
    assert!(
        !logs.contains(secret_key_marker),
        "tracing output must never expose private key material"
    );
}

#[test]
fn e2e_t3_10_mumble_aws_lc_rs_isolated_from_siblings() {
    let provider = support_app::mumble_aws_lc_rs_provider();
    let cfg = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs supports TLS 1.2 & 1.3")
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth();
    assert!(!cfg.crypto_provider().cipher_suites.is_empty());

    let mumble_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-mumble"));
    let mumble_deps = support_app::direct_dependency_names(&mumble_manifest);
    assert!(mumble_deps.iter().any(|d| d == "rustls"));
    assert!(!mumble_deps.iter().any(|d| d == "ring"));

    for isolated_crate in [
        "emumble-core",
        "emumble-audio",
        "emumble-media",
        "emumble-vdo",
    ] {
        let manifest =
            support_app::parse_toml_file(&support_app::crate_manifest_path(isolated_crate));
        let deps = support_app::direct_dependency_names(&manifest);
        for forbidden in [
            "rustls",
            "tokio-rustls",
            "aws-lc-rs",
            "ring",
            "emumble-mumble",
        ] {
            assert!(
                !deps.iter().any(|d| d == forbidden),
                "{isolated_crate} must remain decoupled from {forbidden}, found: {deps:?}"
            );
        }
    }

    let active_pkgs = support_app::active_workspace_dependency_names();
    assert!(active_pkgs.iter().any(|p| p == "aws-lc-rs"));
    assert!(
        !active_pkgs.iter().any(|p| p == "ring"),
        "workspace active dependency graph must not depend on ring across any target"
    );
}
