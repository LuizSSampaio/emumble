mod audio_live;
mod color_schemes_live;
mod helpers;
mod media_live;
mod mumble_live;
mod mumble_state_ping;
mod phase6_fixture;
mod phase6_live;
mod phase6_state;
mod settings_live;
mod update_live;
mod vdo_live;

use std::fs;
use std::sync::Arc;

use emumble_app::bridge::{
    BackendHandler, BridgeConfig, DefaultBackendHandler, EventEmitter, UiBridge,
};
use emumble_app::logging::{REDACTED, build_env_filter, build_subscriber};
use emumble_app::services::{Phase1Services, init_tls_provider, load_startup_config};
use emumble_app::state::{self, AppState};
use emumble_audio::AudioEngineState;
use emumble_core::{
    AppEvent, AppPaths, BackendCommand, ConnectionPhase, IdentityId, NoopUiWaker, NoticeLevel,
    ServerEndpointKey, ServerId, TargetPlatform,
};
use emumble_media::MediaPipelineState;
use emumble_mumble::MumbleConnectRequest;
use emumble_vdo::VdoSignalingState;

use helpers::{
    CountingWaker, SharedBuffer, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until,
};

#[test]
fn startup_config_loads_defaults_read_only_and_handles_path_error() {
    let temp = TempDirGuard::new("emumble-startup-defaults");
    let paths = isolated_paths(temp.path());
    let expected_config_dir = paths.config_dir.clone();

    let startup = load_startup_config(Ok(paths));
    assert_eq!(
        startup.paths.as_ref().map(|p| &p.config_dir),
        Some(&expected_config_dir)
    );
    let store = startup.store.expect("missing files should load defaults");
    assert!(startup.notices.is_empty());
    assert!(store.bookmarks().is_empty());
    assert!(store.trusted_certs().is_empty());
    assert!(store.identities().is_empty());
    assert!(!store.paths().config_file().exists());
    assert!(!store.paths().bookmarks_file().exists());

    let missing_env = AppPaths::resolve_for(TargetPlatform::Linux, |_| None);
    assert!(missing_env.is_err());
    let fallback = load_startup_config(missing_env);
    assert!(fallback.paths.is_none());
    assert!(fallback.store.is_none());
    assert_eq!(fallback.notices.len(), 1);
    assert_eq!(fallback.notices[0].0, NoticeLevel::Warning);
}

#[test]
fn startup_config_preserves_every_corrupt_file_without_overwriting() {
    let cases = [
        ("config.toml", "not valid toml = [[["),
        ("bookmarks.toml", "schema_version = 999\nbookmarks = []\n"),
        ("trusted_certs.toml", "{ broken = "),
        ("identities.toml", "schema_version = \"bad\""),
        ("user_overrides.toml", "schema_version = 42\n"),
    ];

    for (filename, corrupt_contents) in cases {
        let temp = TempDirGuard::new("emumble-startup-corrupt");
        let paths = isolated_paths(temp.path());
        let target = match filename {
            "config.toml" => paths.config_file(),
            "bookmarks.toml" => paths.bookmarks_file(),
            "trusted_certs.toml" => paths.trusted_certs_file(),
            "identities.toml" => paths.identities_file(),
            "user_overrides.toml" => paths.user_overrides_file(),
            other => panic!("unexpected filename {other}"),
        };
        fs::create_dir_all(target.parent().expect("parent dir")).expect("create parent dir");
        fs::write(&target, corrupt_contents).expect("write corrupt file");

        let startup = load_startup_config(Ok(paths));
        assert!(
            startup.store.is_none(),
            "corrupt {filename} must not silently succeed"
        );
        assert_eq!(startup.notices.len(), 1, "expected notice for {filename}");
        assert_eq!(startup.notices[0].0, NoticeLevel::Error);

        let after = fs::read_to_string(&target).expect("corrupt file must remain readable");
        assert_eq!(
            after, corrupt_contents,
            "corrupt {filename} must never be overwritten"
        );

        // Rendering the resulting error notification must remain pure and panic-free.
        let mut ui = AppState::default();
        for (level, message) in startup.notices {
            ui.push_notification(level, message);
        }
        let _ = state::render(&ui);
    }
}

#[test]
fn tls_provider_and_phase1_services_are_honest_and_redacted() {
    assert!(init_tls_provider().is_none());
    assert!(init_tls_provider().is_none());
    assert!(emumble_mumble::CryptoProvider::get_default().is_some());

    let waker = Arc::new(CountingWaker::default());
    let services = Phase1Services::with_waker(waker.clone());
    assert_eq!(services.mumble.phase(), ConnectionPhase::Disconnected);
    assert_eq!(services.audio.engine_state(), AudioEngineState::Stopped);
    assert_eq!(services.media.pipeline_state(), MediaPipelineState::Idle);
    assert_eq!(
        services.vdo.signaling_state(),
        VdoSignalingState::Disconnected
    );
    assert!(
        services
            .audio
            .list_devices(emumble_audio::AudioDirection::Input)
            .expect("stub audio list_devices succeeds empty")
            .is_empty()
    );
    assert!(
        services.audio.set_self_muted(true).is_err(),
        "stub audio must not fake mute success"
    );
    assert!(
        services
            .media
            .list_sources()
            .expect("stub media list_sources succeeds empty")
            .is_empty()
    );
    assert!(
        services.media.start_capture("display-0").is_err(),
        "stub media must not fake capture success"
    );
    assert!(services.vdo.active_streams().is_empty());
    assert!(services.vdo.metrics("stream-1").is_none());

    let dbg = format!("{services:?}");
    assert!(dbg.contains("Phase1Services"), "dbg={dbg}");
    assert!(dbg.contains("Disconnected"), "dbg={dbg}");
    services.log_summary();

    // Validate DefaultBackendHandler holds wired services and redacts secrets.
    let mut handler = DefaultBackendHandler::with_services(services);
    assert_eq!(
        handler.services().mumble.phase(),
        ConnectionPhase::Disconnected
    );

    let secret = "integration-top-secret-password";
    let endpoint = ServerEndpointKey::new("Voice.Example.COM", 64738).expect("valid endpoint");
    let req_dbg = format!(
        "{:?}",
        MumbleConnectRequest::new(endpoint.clone(), "alice").with_password(secret)
    );
    assert!(!req_dbg.contains(secret));
    assert!(req_dbg.contains(REDACTED));

    let (filter, _) = build_env_filter(Some("debug"));
    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);
    let (emitter, mut event_rx) = EventEmitter::channel(8, Arc::new(NoopUiWaker));
    let cmd = BackendCommand::Connect {
        bookmark_id: Some(ServerId::parse("srv-int").expect("valid server id")),
        endpoint,
        username: "alice".to_owned(),
        password: Some(secret.to_owned()),
        identity_id: Some(IdentityId::parse("id-int").expect("valid identity id")),
    };

    tracing::subscriber::with_default(subscriber, || {
        handler.handle_command(cmd, &emitter);
    });

    let logs = buf.contents();
    assert!(logs.contains(REDACTED), "logs={logs}");
    assert!(logs.contains("has_password=true"), "logs={logs}");
    assert!(!logs.contains(secret), "secret leaked into logs: {logs}");

    let mut events = Vec::new();
    while let Ok(ev) = event_rx.try_recv() {
        let ev_dbg = format!("{ev:?}");
        assert!(
            !ev_dbg.contains(secret),
            "secret leaked into event: {ev_dbg}"
        );
        assert_ne!(
            ev,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Connected)
        );
        events.push(ev);
    }
    assert!(events.contains(&AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));
    assert!(events.contains(&AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
}

#[test]
fn startup_flow_with_ui_bridge_and_render_is_non_blocking_and_clean() {
    let temp = TempDirGuard::new("emumble-startup-bridge");
    let paths = isolated_paths(temp.path());
    let startup = load_startup_config(Ok(paths));
    let mut ui = AppState::default();
    for (level, message) in startup.notices {
        ui.push_notification(level, message);
    }
    if let Some((level, message)) = init_tls_provider() {
        ui.push_notification(level, message);
    }
    assert!(startup.store.is_some());

    let initial_waker = Arc::new(CountingWaker::default());
    let services = Phase1Services::with_waker(initial_waker.clone());
    let mut bridge =
        UiBridge::start_with_services(initial_waker.clone(), BridgeConfig::default(), services)
            .expect("start bridge with Phase1Services");
    let handle = bridge.handle();

    assert!(wait_until(TEST_WAIT_TIMEOUT, || initial_waker.count() >= 1));
    assert!(handle.drain_events(&mut ui));
    assert!(ui.backend_ready);
    assert!(!ui.is_connected());

    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: ServerEndpointKey::new("mumble.example.org", 64738).expect("valid endpoint"),
            username: "tester".to_owned(),
            password: Some("do-not-leak".to_owned()),
            identity_id: None,
        })
        .expect("send connect");

    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        !ui.notifications.is_empty()
    }));
    assert!(!ui.is_connected());
    assert_eq!(ui.connection_phase, ConnectionPhase::Disconnected);
    assert!(
        ui.notifications
            .iter()
            .all(|(_, msg)| !msg.contains("do-not-leak"))
    );

    let _ = state::render(&ui);
    bridge.shutdown();
    assert!(handle.is_closed());
}
