use std::sync::Arc;

use emumble_app::services::vdo_audio::VdoAudioBridge;
use emumble_app::services::vdo_lifecycle::{VdoChannelLifecycle, VdoChannelLifecycleArgs};
use emumble_app::services::vdo_media_bridge::{VdoDecodedFrameStore, VdoMediaBridge};
use emumble_audio::{LiveAudioEngine, MockAudioHal};
use emumble_core::NoopUiWaker;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::events::{
    ChatTarget, MumbleServerConfig, SanitizedTextMessage, VdoChannelSwitchPolicy,
    VdoPublishStartDto,
};
use emumble_media::{LiveMediaPipeline, MockLoopbackHal, MockScreenCaptureHal};
use emumble_mumble::html::sanitize_and_parse;
use emumble_mumble::{
    InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, NoopClientIdentityProvider,
};
use emumble_vdo::discovery::AnnouncementInput;
use emumble_vdo::discovery::markup::{format_announcement, parse_vdo_messages};
use emumble_vdo::protocol::sanitize::PasswordMode;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator, VdoSignalingConfig};

use super::fixtures::make_snapshot;

#[test]
fn regression_html_mode_announcement_within_180_byte_limit() {
    let tricky_200 = format!(
        "& <script>alert(1)</script> \"quotes\" 'apos' ; = % 日本語 {}",
        "x".repeat(160)
    );
    let input = AnnouncementInput {
        stream_id: "tricky_sid",
        room_id: Some("room_1"),
        label: &tricky_200,
        quality_summary: "1080p60",
        has_audio: true,
        password_mode: &PasswordMode::Default,
        include_password_in_invite: false,
    };

    // 300-byte HTML mode succeeds and survives real ammonia sanitizer
    let html_cfg_300 = MumbleServerConfig {
        allow_html: true,
        message_length: Some(300),
        ..MumbleServerConfig::default()
    };
    let html_out = format_announcement(&input, &html_cfg_300).expect("html 300 fits");
    assert!(html_out.len() <= 300);
    let (sanitized_html, spans) = sanitize_and_parse(&html_out, true);
    let parsed_html = parse_vdo_messages(&SanitizedTextMessage {
        actor_session: Some(2),
        target: ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        html: sanitized_html,
        spans,
    });
    assert_eq!(parsed_html.len(), 1);

    // 180-byte limit is larger than the minimal URL (~118 bytes), yet HTML mode fails
    // because render_text_message duplicates the full URL in both href and anchor text.
    let html_cfg_180 = MumbleServerConfig {
        allow_html: true,
        message_length: Some(180),
        ..MumbleServerConfig::default()
    };
    let res_180 = format_announcement(&input, &html_cfg_180);
    assert!(
        res_180.is_ok(),
        "allow_html=true failed at message_length=180 despite minimal URL < 180: {res_180:?}"
    );
}

#[test]
fn regression_rapid_start_stop_screen_share_race() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (server, server_url) = rt.block_on(async {
        let srv = SignalServer::bind("127.0.0.1:0").await.unwrap();
        let url = srv.url();
        (srv, url)
    });

    rt.block_on(async {
        let waker: Arc<dyn emumble_core::UiWaker> = Arc::new(NoopUiWaker);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mumble = Arc::new(
            LiveMumbleClient::new(
                Arc::new(InMemoryTofuStore::new()),
                Arc::new(NoopClientIdentityProvider),
                tx.clone(),
                Arc::clone(&waker),
                LiveMumbleConfig::default(),
            )
            .unwrap(),
        );
        let live_vdo = Arc::new(LiveVdoCoordinator::with_waker(Arc::clone(&waker)));
        let cap = Arc::new(MockScreenCaptureHal::new());
        let lb = Arc::new(MockLoopbackHal::new());
        let live_media = Arc::new(LiveMediaPipeline::with_hals(cap, lb));
        let frames = Arc::new(VdoDecodedFrameStore::new());
        let vdo_media = Arc::new(VdoMediaBridge::new(
            Arc::clone(&live_media),
            Arc::clone(&live_vdo),
            frames,
            tx.clone(),
            Arc::clone(&waker),
        ));
        let audio_engine = Arc::new(LiveAudioEngine::with_hal(Arc::new(MockAudioHal::new())));
        let vdo_audio = Arc::new(VdoAudioBridge::new(audio_engine, Arc::clone(&live_vdo)));
        let lc = Arc::new(VdoChannelLifecycle::new(VdoChannelLifecycleArgs {
            mumble,
            live_vdo: Arc::clone(&live_vdo),
            live_media,
            vdo_media,
            vdo_audio,
            config_store: None,
            event_tx: tx,
            waker,
        }));
        lc.set_vdo_signaling_override(Some(VdoSignalingConfig {
            signaling_url: server_url,
            ice_servers: Vec::new(),
            connect_timeout_ms: 5_000,
        }));
        lc.on_server_snapshot(&make_snapshot(1, 10));

        let dto = VdoPublishStartDto {
            source_id: "mock-monitor-0".to_owned(),
            label: "Race Share".to_owned(),
            channel_id: Some(10),
            preset: VdoPreset::P720_30,
            encoder: VdoEncoderPreference::Software,
            codec: None,
            include_system_audio: false,
            password: None,
            no_password: false,
            include_password_in_invite: false,
            channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
        };

        // Reserve the generation synchronously before spawning so the stop below is
        // deterministically ordered after the submitted start even if the worker thread
        // polls the stop task first.
        let start_gen = lc.reserve_share_generation();
        let lc1 = Arc::clone(&lc);
        let h_start =
            tokio::spawn(async move { lc1.start_screen_share_with_gen(dto, start_gen).await });
        tokio::task::yield_now().await;
        let lc2 = Arc::clone(&lc);
        let h_stop = tokio::spawn(async move { lc2.stop_screen_share().await });

        let (r1, r2) = tokio::join!(h_start, h_stop);
        r1.unwrap().unwrap();
        r2.unwrap().unwrap();

        assert!(
            lc.active_channel_streams().is_empty(),
            "stopped screen share was resurrected by concurrent start_screen_share!"
        );
        let _ = live_vdo.disconnect().await;
    });

    rt.block_on(server.shutdown());
}
