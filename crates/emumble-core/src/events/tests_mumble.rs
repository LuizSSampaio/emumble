use super::*;
use crate::ids::{IdentityId, ServerEndpointKey};

#[test]
fn phase2_commands_redact_secrets_in_debug() {
    let import_cmd = BackendCommand::ImportClientIdentity {
        label: "Imported".to_owned(),
        format: IdentityFormatDto::Pkcs12,
        bytes: b"SECRET_PKCS12_BYTES".to_vec(),
        passphrase: Some("super-secret-p12-pass".to_owned()),
    };
    let import_dbg = format!("{import_cmd:?}");
    assert!(!import_dbg.contains("SECRET_PKCS12_BYTES"));
    assert!(!import_dbg.contains("super-secret-p12-pass"));
    assert!(import_dbg.contains("[REDACTED]"));

    let gen_cmd = BackendCommand::GenerateClientIdentity {
        label: "Generated".to_owned(),
        common_name: "alice".to_owned(),
        algorithm: ClientCertAlgorithmDto::EcdsaP256,
        passphrase: Some("gen-secret-pass".to_owned()),
    };
    let gen_dbg = format!("{gen_cmd:?}");
    assert!(!gen_dbg.contains("gen-secret-pass"));
    assert!(gen_dbg.contains("[REDACTED]"));

    let export_cmd = BackendCommand::ExportClientIdentity {
        id: IdentityId::parse("id-1").expect("id"),
        format: IdentityFormatDto::Pem,
        passphrase: Some("export-secret-pass".to_owned()),
    };
    let export_dbg = format!("{export_cmd:?}");
    assert!(!export_dbg.contains("export-secret-pass"));
    assert!(export_dbg.contains("[REDACTED]"));

    let unlock_cmd = BackendCommand::UnlockClientIdentity {
        id: IdentityId::parse("id-1").expect("id"),
        passphrase: "unlock-secret-pass".to_owned(),
    };
    let unlock_dbg = format!("{unlock_cmd:?}");
    assert!(!unlock_dbg.contains("unlock-secret-pass"));
    assert!(unlock_dbg.contains("[REDACTED]"));

    let tokens_cmd = BackendCommand::SetAccessTokens {
        tokens: vec!["secret-acl-token".to_owned()],
    };
    let tokens_dbg = format!("{tokens_cmd:?}");
    assert!(!tokens_dbg.contains("secret-acl-token"));
    assert!(tokens_dbg.contains("[REDACTED]"));

    let exported_evt = AppEvent::ClientIdentityExported {
        id: IdentityId::parse("id-1").expect("id"),
        format: IdentityFormatDto::Pkcs12,
        bytes: b"SECRET_EXPORTED_KEY".to_vec(),
    };
    let exported_dbg = format!("{exported_evt:?}");
    assert!(!exported_dbg.contains("SECRET_EXPORTED_KEY"));
    assert!(exported_dbg.contains("[REDACTED]"));
}

#[test]
fn phase2_events_and_commands_roundtrip_serde() {
    let ep = ServerEndpointKey::new("voice.example.org", 64738).expect("ep");
    let cmds = [
        BackendCommand::PingServer {
            endpoint: ep.clone(),
        },
        BackendCommand::JoinChannel { channel_id: 2 },
        BackendCommand::SetSelfMute(true),
        BackendCommand::SetSelfDeaf(false),
        BackendCommand::SendTextMessage {
            target: ChatTarget {
                sessions: vec![1],
                channels: vec![0],
                trees: vec![],
            },
            html: "<p>hi</p>".to_owned(),
        },
        BackendCommand::AdminUser {
            session: 5,
            action: AdminUserAction::MoveToChannel(3),
        },
        BackendCommand::ConfigureVoiceTarget {
            target_id: 1,
            sessions: vec![4],
            channels: vec![VoiceTargetChannelSpec {
                channel_id: 2,
                children: true,
                links: false,
                group: Some("raid".to_owned()),
            }],
        },
        BackendCommand::SetActiveVoiceTarget(1),
        BackendCommand::SetVoiceJitterTargetMs(40),
        BackendCommand::UnlockClientIdentity {
            id: IdentityId::parse("id-1").expect("id"),
            passphrase: "unlock-pass".to_owned(),
        },
    ];
    for cmd in cmds {
        let json = serde_json::to_string(&cmd).expect("ser cmd");
        let back: BackendCommand = serde_json::from_str(&json).expect("de cmd");
        assert_eq!(back, cmd);
    }

    let evts = [
        AppEvent::TofuCertDetails {
            endpoint: ep.clone(),
            sha256_hex: "aa".repeat(32),
            san: vec!["DNS:voice.example.org".to_owned()],
        },
        AppEvent::ServerPingSucceeded {
            endpoint: ep,
            summary: ServerPingSummary {
                version: "1.5.634".to_owned(),
                users: 3,
                max_users: 50,
                allowed_bandwidth: 72_000,
                rtt_ms: 14,
            },
        },
        AppEvent::UserListReceived(vec![MumbleRegisteredUser {
            user_id: 1,
            name: "alice".to_owned(),
            last_seen: None,
            last_channel: Some(0),
        }]),
        AppEvent::BanListReceived(vec![MumbleBanEntry {
            address_cidr: "192.0.2.0".to_owned(),
            mask_bits: 24,
            name: Some("spammer".to_owned()),
            hash: None,
            reason: Some("spam".to_owned()),
            start: None,
            duration_secs: Some(3600),
        }]),
        AppEvent::ClientIdentitiesUpdated(vec![ClientIdentitySummary {
            id: IdentityId::parse("id-1").expect("id"),
            label: "Main".to_owned(),
            common_name: Some("alice".to_owned()),
            sha1_hex: "11".repeat(20),
            sha256_hex: "22".repeat(32),
            format: IdentityFormatDto::Pem,
            has_passphrase: false,
        }]),
        AppEvent::VoiceTransportChanged(VoiceTransportKind::Udp),
        AppEvent::SpeakerVoiceState {
            session: 7,
            speaking: true,
        },
        AppEvent::VoiceLinkMetrics(VoiceLinkMetrics {
            transport: VoiceTransportKind::TcpTunnel,
            rtt_ms: Some(25),
            packets_good: 100,
            packets_late: 1,
            packets_lost: 0,
            resync_count: 1,
        }),
    ];
    for ev in evts {
        let json = serde_json::to_string(&ev).expect("ser ev");
        let back: AppEvent = serde_json::from_str(&json).expect("de ev");
        assert_eq!(back, ev);
    }
}
