use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::ids::{IdentityId, ServerEndpointKey, ServerId};

#[test]
fn backend_command_debug_redacts_password() {
    let cmd = BackendCommand::Connect {
        bookmark_id: Some(ServerId::parse("srv-1").expect("valid server id")),
        endpoint: ServerEndpointKey::new("mumble.example.com", 64738).expect("valid endpoint"),
        username: "alice".to_owned(),
        password: Some("hunter2-secret-pw".to_owned()),
        identity_id: Some(IdentityId::parse("id-1").expect("valid identity id")),
    };

    let formatted = format!("{cmd:?}");
    assert!(
        !formatted.contains("hunter2-secret-pw"),
        "debug output leaked password: {formatted}"
    );
    assert!(
        formatted.contains("[REDACTED]"),
        "debug output missing [REDACTED]: {formatted}"
    );
    assert!(formatted.contains("alice"), "formatted={formatted}");

    let no_pw = BackendCommand::Connect {
        bookmark_id: None,
        endpoint: ServerEndpointKey::new("mumble.example.com", 64738).expect("valid endpoint"),
        username: "bob".to_owned(),
        password: None,
        identity_id: None,
    };
    let no_pw_fmt = format!("{no_pw:?}");
    assert!(no_pw_fmt.contains("None"), "no_pw_fmt={no_pw_fmt}");
    assert!(!no_pw_fmt.contains("[REDACTED]"), "no_pw_fmt={no_pw_fmt}");

    assert_eq!(format!("{:?}", BackendCommand::Disconnect), "Disconnect");
    assert_eq!(format!("{:?}", BackendCommand::Shutdown), "Shutdown");
    let tofu_fmt = format!(
        "{:?}",
        BackendCommand::TofuDecision {
            endpoint: ServerEndpointKey::new("::1", 64738).expect("valid endpoint"),
            sha256_hex: "deadbeef".to_owned(),
            remember: true,
            accept: true,
        }
    );
    assert!(tofu_fmt.contains("TofuDecision"), "tofu_fmt={tofu_fmt}");
}

#[test]
fn events_and_commands_round_trip_serde() {
    let endpoint = ServerEndpointKey::new("Mumble.Example.COM", 64738).expect("valid endpoint");
    let commands = [
        BackendCommand::Connect {
            bookmark_id: Some(ServerId::new_v4()),
            endpoint: endpoint.clone(),
            username: "alice".to_owned(),
            password: Some("pw".to_owned()),
            identity_id: Some(IdentityId::new_v4()),
        },
        BackendCommand::Disconnect,
        BackendCommand::TofuDecision {
            endpoint: endpoint.clone(),
            sha256_hex: "0123456789abcdef".to_owned(),
            remember: true,
            accept: false,
        },
        BackendCommand::Shutdown,
        BackendCommand::CheckForUpdates { auto_install: true },
        BackendCommand::InstallUpdate,
    ];

    for cmd in commands {
        let json = serde_json::to_string(&cmd).expect("serialize BackendCommand");
        let decoded: BackendCommand =
            serde_json::from_str(&json).expect("deserialize BackendCommand");
        assert_eq!(decoded, cmd);
    }

    let events = [
        AppEvent::BackendReady,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting),
        AppEvent::ConnectionStateChanged(ConnectionPhase::TofuPromptRequired),
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connected),
        AppEvent::ConnectionStateChanged(ConnectionPhase::Reconnecting),
        AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnecting),
        AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected),
        AppEvent::TofuChallenge {
            endpoint,
            cert: TrustedServerCertSummary {
                sha256_hex: "aabbcc".to_owned(),
                sha1_hex: Some("112233".to_owned()),
                subject: Some("CN=example".to_owned()),
                issuer: Some("CN=example".to_owned()),
                valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
                valid_until: Some("2027-01-01T00:00:00Z".to_owned()),
            },
            previous_sha256: Some("001122".to_owned()),
        },
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            message: "cert changed".to_owned(),
        },
        AppEvent::UpdateStatusChanged(UpdateStatusDto {
            phase: UpdatePhaseDto::Available,
            current_version: "0.1.0".to_owned(),
            latest_version: Some("0.2.0".to_owned()),
            release_url: Some(
                "https://github.com/LuizSSampaio/emumble/releases/tag/v0.2.0".to_owned(),
            ),
            asset_name: Some("emumble-linux-x64".to_owned()),
            message: Some("Update available".to_owned()),
        }),
    ];

    for event in events {
        let json = serde_json::to_string(&event).expect("serialize AppEvent");
        let decoded: AppEvent = serde_json::from_str(&json).expect("deserialize AppEvent");
        assert_eq!(decoded, event);
    }
}

#[test]
fn ui_waker_trait_object_and_arc() {
    struct CountingWaker {
        calls: AtomicUsize,
    }

    impl UiWaker for CountingWaker {
        fn wake(&self) {
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn assert_waker_bounds<T: UiWaker + Send + Sync + 'static>() {}
    assert_waker_bounds::<NoopUiWaker>();
    assert_waker_bounds::<Arc<dyn UiWaker>>();
    assert_waker_bounds::<Arc<CountingWaker>>();

    let noop = NoopUiWaker;
    noop.wake();

    let concrete = Arc::new(CountingWaker {
        calls: AtomicUsize::new(0),
    });
    let trait_obj: Arc<dyn UiWaker> = concrete.clone();
    trait_obj.wake();
    concrete.wake();

    assert_eq!(concrete.calls.load(Ordering::SeqCst), 2);
}
