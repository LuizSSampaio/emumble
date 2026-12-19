use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ids::{IdentityId, ServerEndpointKey, ServerId};

/// Thread-safe handle used by background async tasks to wake the UI event loop
/// whenever new [`AppEvent`] items are queued.
pub trait UiWaker: Send + Sync + 'static {
    fn wake(&self);
}

impl<T: UiWaker + ?Sized> UiWaker for Arc<T> {
    fn wake(&self) {
        (**self).wake();
    }
}

/// Headless no-op [`UiWaker`] for tests and non-GUI harnesses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoopUiWaker;

impl UiWaker for NoopUiWaker {
    fn wake(&self) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionPhase {
    #[default]
    Disconnected,
    Connecting,
    TofuPromptRequired,
    Connected,
    Reconnecting,
    Disconnecting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    #[default]
    Info,
    Warning,
    Error,
}

/// Lightweight TOFU certificate presentation DTO shared across protocol/UI boundaries
/// without coupling `emumble-core::events` to persistence storage internals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedServerCertSummary {
    pub sha256_hex: String,
    #[serde(default)]
    pub sha1_hex: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub issuer: Option<String>,
    #[serde(default)]
    pub valid_from: Option<String>,
    #[serde(default)]
    pub valid_until: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BackendCommand {
    Connect {
        bookmark_id: Option<ServerId>,
        endpoint: ServerEndpointKey,
        username: String,
        password: Option<String>,
        identity_id: Option<IdentityId>,
    },
    Disconnect,
    TofuDecision {
        endpoint: ServerEndpointKey,
        sha256_hex: String,
        remember: bool,
        accept: bool,
    },
    Shutdown,
}

impl fmt::Debug for BackendCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect {
                bookmark_id,
                endpoint,
                username,
                password,
                identity_id,
            } => {
                let redacted_password = password.as_ref().map(|_| "[REDACTED]");
                f.debug_struct("Connect")
                    .field("bookmark_id", bookmark_id)
                    .field("endpoint", endpoint)
                    .field("username", username)
                    .field("password", &redacted_password)
                    .field("identity_id", identity_id)
                    .finish()
            }
            Self::Disconnect => f.write_str("Disconnect"),
            Self::TofuDecision {
                endpoint,
                sha256_hex,
                remember,
                accept,
            } => f
                .debug_struct("TofuDecision")
                .field("endpoint", endpoint)
                .field("sha256_hex", sha256_hex)
                .field("remember", remember)
                .field("accept", accept)
                .finish(),
            Self::Shutdown => f.write_str("Shutdown"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AppEvent {
    BackendReady,
    ConnectionStateChanged(ConnectionPhase),
    TofuChallenge {
        endpoint: ServerEndpointKey,
        cert: TrustedServerCertSummary,
        previous_sha256: Option<String>,
    },
    Notification {
        level: NoticeLevel,
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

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
}
