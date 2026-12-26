use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_app::services::{MumbleAudioBridge, init_tls_provider};
use emumble_audio::{
    AudioEngine, INTERNAL_FRAME_SAMPLES_MONO, LiveAudioEngine, MockAudioHal, VoiceCaptureSink,
    VoicePlaybackSource,
};
use emumble_core::{
    AppEvent, ConfigStore, ConnectionPhase, MumbleChannel, MumbleServerConfig,
    MumbleServerSnapshot, MumbleUser, NoopUiWaker, ServerId, UserKey, UserOverrideKey,
};
use emumble_mumble::{
    InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider, TofuTrustStore,
};
use tokio::sync::mpsc;

use super::mock_mumble_tls::MockTlsMumbleServer;
use crate::helpers::{TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn audio_bridge_10ms_20ms_padding_is_last_and_user_resolution() {
    let temp = TempDirGuard::new("emumble-bridge-pcm");
    let mut store = ConfigStore::open(isolated_paths(temp.path())).expect("open store");
    let srv_id = ServerId::parse("srv-1").expect("srv id");
    let alice = UserKey::cert_hash("deadbeef").expect("alice key");
    store
        .set_user_override_values(
            UserOverrideKey::new(srv_id.clone(), alice.clone()),
            1.5,
            true,
        )
        .expect("set override");
    let store = Arc::new(Mutex::new(store));

    let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
    let mumble = Arc::new(
        LiveMumbleClient::new(
            Arc::new(InMemoryTofuStore::new()),
            Arc::new(NoopClientIdentityProvider),
            ev_tx,
            Arc::new(NoopUiWaker),
            LiveMumbleConfig::default(),
        )
        .expect("live mumble"),
    );

    let (tap_tx, mut tap_rx) = mpsc::unbounded_channel();
    mumble.voice_pipeline().set_outgoing_tap(Some(tap_tx));

    let bridge = Arc::new(MumbleAudioBridge::new(Arc::clone(&mumble), Some(store), 20));
    let engine = Arc::new(
        LiveAudioEngine::with_hal(Arc::new(MockAudioHal::new()))
            .with_playback_source(Arc::clone(&bridge) as _),
    );
    bridge.attach_engine(Arc::clone(&engine));
    bridge.set_active_bookmark_id(Some(srv_id));

    let pcm10 = vec![0.1_f32; INTERNAL_FRAME_SAMPLES_MONO];
    // 20 ms accumulation: 1st 10 ms buffered, 2nd emits packet.
    bridge.push_capture_frame(&pcm10, true).expect("1st 10ms");
    assert!(tap_rx.try_recv().is_err());

    bridge.push_capture_frame(&pcm10, true).expect("2nd 10ms");
    let pkt1 = tap_rx.try_recv().expect("20ms pkt1");
    assert_eq!(pkt1.frames, 2);
    assert!(!pkt1.is_last);

    // 3rd 10 ms buffered, then release pads trailing 10 ms + sends is_last terminator.
    bridge.push_capture_frame(&pcm10, true).expect("3rd 10ms");
    assert!(tap_rx.try_recv().is_err());
    bridge
        .push_capture_frame(&pcm10, false)
        .expect("release flush");
    let pkt2 = tap_rx.try_recv().expect("padded pkt2");
    assert_eq!(pkt2.frames, 2);
    assert!(!pkt2.is_last);
    let term = tap_rx.try_recv().expect("immediate is_last");
    assert!(term.is_last);

    // Switch to 10 ms mode.
    bridge.set_opus_frame_ms(10);
    let settings = emumble_core::config::AudioSettings {
        opus_frame_ms: 10,
        ..emumble_core::config::AudioSettings::default()
    };
    mumble.apply_audio_settings(&settings).expect("apply 10ms");
    bridge
        .push_capture_frame(&pcm10, true)
        .expect("10ms immediate");
    let pkt10 = tap_rx.try_recv().expect("10ms pkt");
    assert_eq!(pkt10.frames, 1);
    assert!(!pkt10.is_last);
    bridge.push_capture_frame(&pcm10, false).expect("10ms stop");
    let term10 = tap_rx.try_recv().expect("10ms is_last");
    assert!(term10.is_last);

    // Verify snapshot & user event synchronization.
    bridge.on_app_event(&AppEvent::ServerSynced(MumbleServerSnapshot {
        own_session: 1,
        config: MumbleServerConfig::default(),
        channels: vec![MumbleChannel {
            id: 0,
            parent_id: None,
            name: "Root".to_owned(),
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: false,
            position: 0,
            max_users: 0,
            is_enter_restricted: false,
            can_enter: true,
        }],
        users: vec![MumbleUser {
            session: 9,
            user_id: Some(2),
            name: "alice".to_owned(),
            channel_id: 0,
            self_mute: false,
            self_deaf: false,
            mute: false,
            deaf: false,
            suppress: false,
            priority_speaker: false,
            recording: false,
            comment_html: None,
            comment_spans: Vec::new(),
            cert_hash: Some("deadbeef".to_owned()),
        }],
        permissions: Vec::new(),
    }));
    let mut frames = Vec::new();
    bridge.pull_frames(&mut frames, Instant::now());
    assert!(frames.is_empty());
}

#[test]
fn audio_bridge_pull_frames_decodes_speaker_pcm_and_applies_bookmark_override() {
    let _ = init_tls_provider();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio rt");

    // Encode a valid 20 ms Opus payload using a temporary LiveVoicePipeline tap.
    let mut encoder_cfg = LiveMumbleConfig::default();
    encoder_cfg.audio_settings.opus_frame_ms = 20;
    let (tmp_tx, _tmp_rx) = mpsc::unbounded_channel();
    let encoder_client = LiveMumbleClient::new(
        Arc::new(InMemoryTofuStore::new()),
        Arc::new(NoopClientIdentityProvider),
        tmp_tx,
        Arc::new(NoopUiWaker),
        encoder_cfg,
    )
    .expect("encoder client");
    let (opus_tx, mut opus_rx) = mpsc::unbounded_channel();
    encoder_client
        .voice_pipeline()
        .set_outgoing_tap(Some(opus_tx));
    let tone: Vec<f32> = (0..(INTERNAL_FRAME_SAMPLES_MONO * 2))
        .map(|i| (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 48_000.0).sin() * 0.25)
        .collect();
    encoder_client
        .push_capture_pcm(&tone, true)
        .expect("encode tone");
    let opus_payload = opus_rx.try_recv().expect("encoded opus").payload.to_vec();

    let server = MockTlsMumbleServer::start("alice", Some(opus_payload));

    let temp = TempDirGuard::new("emumble-pull-frames");
    let mut store = ConfigStore::open(isolated_paths(temp.path())).expect("open store");
    let srv_id = ServerId::parse("srv-pull").expect("srv id");
    let alice = UserKey::cert_hash("deadbeef").expect("alice key");
    store
        .set_user_override_values(
            UserOverrideKey::new(srv_id.clone(), alice.clone()),
            1.5,
            true,
        )
        .expect("set override");
    let store = Arc::new(Mutex::new(store));

    let tofu = Arc::new(InMemoryTofuStore::new());
    tofu.trust_or_replace(&server.endpoint, &server.cert_summary)
        .expect("trust cert");

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let client = Arc::new(
        LiveMumbleClient::new(
            tofu,
            Arc::new(NoopClientIdentityProvider),
            ev_tx,
            Arc::new(NoopUiWaker),
            LiveMumbleConfig {
                jitter_target_ms: 0,
                ..LiveMumbleConfig::default()
            },
        )
        .expect("live mumble"),
    );

    let bridge = Arc::new(MumbleAudioBridge::new(Arc::clone(&client), Some(store), 20));
    let engine = Arc::new(
        LiveAudioEngine::with_hal(Arc::new(MockAudioHal::new()))
            .with_playback_source(Arc::clone(&bridge) as _),
    );
    bridge.attach_engine(Arc::clone(&engine));
    bridge.set_active_bookmark_id(Some(srv_id));

    rt.block_on(async {
        client
            .connect(MumbleConnectRequest::new(server.endpoint.clone(), "tester"))
            .await
            .expect("connect");
    });

    // Forward Mumble AppEvents into bridge until ServerSynced arrives.
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        while let Ok(ev) = ev_rx.try_recv() {
            bridge.on_app_event(&ev);
        }
        client.phase() == ConnectionPhase::Connected
            && client
                .server_snapshot()
                .is_some_and(|s| s.users.iter().any(|u| u.session == 42))
    }));

    // Pull decoded SpeakerAudioFrame from MumbleAudioBridge.
    let mut pulled = Vec::new();
    let pulled_ok = wait_until(TEST_WAIT_TIMEOUT, || {
        while let Ok(ev) = ev_rx.try_recv() {
            bridge.on_app_event(&ev);
        }
        pulled.clear();
        bridge.pull_frames(&mut pulled, Instant::now() + Duration::from_millis(40));
        !pulled.is_empty()
    });
    assert!(
        pulled_ok,
        "expected non-empty SpeakerAudioFrame from pull_frames"
    );
    assert_eq!(pulled[0].session_id, 42);
    assert_eq!(pulled[0].user, alice);
    assert!(!pulled[0].pcm_48khz.is_empty());

    // Bookmark override for alice (gain=1.5, muted=true) was applied on the engine.
    let mixer = engine.mixer_snapshot();
    assert!(
        mixer
            .channels
            .iter()
            .any(|c| c.user == alice && (c.gain - 1.5).abs() < 0.01 && c.muted),
        "expected bookmark override applied on engine: {mixer:?}"
    );

    rt.block_on(async {
        let _ = client.disconnect().await;
    });
}
