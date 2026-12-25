use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{ConfigTofuStore, LiveServices, init_tls_provider};
use emumble_app::state::{self, AppState};
use emumble_core::{
    AppEvent, BackendCommand, ChatTarget, ConfigStore, ConnectionPhase, MumbleChannel,
    MumbleServerConfig, MumbleServerSnapshot, MumbleUser, RichTextBlock, RichTextBlockKind,
    RichTextSpan, RichTextStyle, SanitizedTextMessage, ServerEndpointKey, ServerPingSummary,
    TrustedServerCertSummary, VoiceLinkMetrics, VoiceTransportKind,
};
use emumble_mumble::{LiveMumbleConfig, TofuLookup, TofuTrustStore};

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn config_tofu_store_persists_and_detects_mismatch() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-live-tofu");
    let paths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(
        ConfigStore::open(paths.clone()).expect("open config store"),
    ));
    let tofu = ConfigTofuStore::new(Arc::clone(&store));
    let endpoint = ServerEndpointKey::new("tofu.example.org", 64738).expect("valid endpoint");
    let sha_a = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let sha_b = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    assert_eq!(
        tofu.lookup(&endpoint, sha_a).expect("lookup unknown"),
        TofuLookup::Unknown
    );
    let cert = TrustedServerCertSummary {
        sha256_hex: sha_a.to_owned(),
        sha1_hex: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
        subject: Some("CN=tofu.example.org".to_owned()),
        issuer: Some("CN=tofu.example.org".to_owned()),
        valid_from: None,
        valid_until: None,
    };
    tofu.trust_or_replace(&endpoint, &cert)
        .expect("trust_or_replace");
    assert_eq!(
        tofu.lookup(&endpoint, sha_a).expect("lookup matched"),
        TofuLookup::Matched
    );
    assert_eq!(
        tofu.lookup(&endpoint, sha_b).expect("lookup mismatch"),
        TofuLookup::Mismatch {
            expected_sha256: sha_a.to_owned(),
        }
    );

    let reopened = Arc::new(Mutex::new(ConfigStore::open(paths).expect("reopen store")));
    let reopened_tofu = ConfigTofuStore::new(reopened);
    assert_eq!(
        reopened_tofu
            .lookup(&endpoint, sha_a)
            .expect("persisted match"),
        TofuLookup::Matched
    );
}

#[test]
fn live_bridge_udp_ping_and_phase2_state_apply_render() {
    let _ = init_tls_provider();
    let sock = UdpSocket::bind("127.0.0.1:0").expect("bind UDP test server");
    let port = sock.local_addr().expect("local addr").port();
    sock.set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set read timeout");
    let server_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 256];
        for _ in 0..4 {
            let Ok((len, peer)) = sock.recv_from(&mut buf) else {
                break;
            };
            if len == 12 && buf[0..4] == [0, 0, 0, 0] {
                let mut reply = [0u8; 24];
                reply[0..4].copy_from_slice(&0x0001_0500u32.to_be_bytes());
                reply[4..12].copy_from_slice(&buf[4..12]);
                reply[12..16].copy_from_slice(&7u32.to_be_bytes());
                reply[16..20].copy_from_slice(&64u32.to_be_bytes());
                reply[20..24].copy_from_slice(&72000u32.to_be_bytes());
                let _ = sock.send_to(&reply, peer);
                break;
            }
        }
    });

    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::in_memory(waker.clone(), LiveMumbleConfig::default())
        .expect("in-memory LiveServices");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("start UiBridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    let endpoint = ServerEndpointKey::new("127.0.0.1", port).expect("valid endpoint");
    handle
        .send_command(BackendCommand::PingServer {
            endpoint: endpoint.clone(),
        })
        .expect("send PingServer");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.ping_results.contains_key(&endpoint)
    }));
    let ping = &ui.ping_results[&endpoint];
    assert_eq!(ping.users, 7);
    assert_eq!(ping.max_users, 64);
    assert_eq!(ping.allowed_bandwidth, 72000);
    let _ = server_thread.join();

    // TOFU challenge + SAN details + clearing
    let sha = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    assert!(ui.apply_event(AppEvent::TofuChallenge {
        endpoint: endpoint.clone(),
        cert: TrustedServerCertSummary {
            sha256_hex: sha.to_owned(),
            sha1_hex: None,
            subject: Some("CN=mumble.local".to_owned()),
            issuer: Some("CN=mumble.local".to_owned()),
            valid_from: None,
            valid_until: None,
        },
        previous_sha256: None,
    }));
    assert!(ui.apply_event(AppEvent::TofuCertDetails {
        endpoint: endpoint.clone(),
        sha256_hex: sha.to_owned(),
        san: vec!["DNS:mumble.local".to_owned(), "IP:127.0.0.1".to_owned()],
    }));
    assert_eq!(
        ui.pending_tofu_san,
        vec!["DNS:mumble.local", "IP:127.0.0.1"]
    );
    let _ = state::render(&ui);

    // Connected snapshot, sanitized chat, and voice state
    assert!(ui.apply_event(AppEvent::ConnectionStateChanged(ConnectionPhase::Connected)));
    assert!(ui.pending_tofu_san.is_empty());
    assert!(ui.apply_event(AppEvent::ServerSynced(MumbleServerSnapshot {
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
            session: 1,
            user_id: Some(10),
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
            cert_hash: None,
        }],
        permissions: vec![(0, 0x1)],
    })));
    assert!(
        ui.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(1),
            target: ChatTarget {
                channels: vec![0],
                ..Default::default()
            },
            html: "<p>hello</p>".to_owned(),
            spans: vec![RichTextBlock {
                kind: RichTextBlockKind::Paragraph,
                spans: vec![RichTextSpan {
                    text: "hello".to_owned(),
                    style: RichTextStyle::default(),
                    link_href: None,
                }],
            }],
        }))
    );
    assert!(ui.apply_event(AppEvent::VoiceTransportChanged(VoiceTransportKind::Udp)));
    assert!(ui.apply_event(AppEvent::SpeakerVoiceState {
        session: 1,
        speaking: true,
    }));
    assert!(ui.apply_event(AppEvent::VoiceLinkMetrics(VoiceLinkMetrics {
        transport: VoiceTransportKind::Udp,
        rtt_ms: Some(12),
        packets_good: 10,
        packets_late: 0,
        packets_lost: 0,
        resync_count: 0,
    })));
    let _ = state::render(&ui);

    // Disconnect clears session fields while keeping ping cache
    assert!(ui.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(ui.channels.is_empty());
    assert!(ui.users.is_empty());
    assert!(ui.chat_messages.is_empty());
    assert!(ui.ping_results.contains_key(&endpoint));
    assert_ne!(
        ServerPingSummary {
            version: "1.5.0".to_owned(),
            users: 0,
            max_users: 0,
            allowed_bandwidth: 0,
            rtt_ms: 0,
        },
        ui.ping_results[&endpoint]
    );

    bridge.shutdown();
}
