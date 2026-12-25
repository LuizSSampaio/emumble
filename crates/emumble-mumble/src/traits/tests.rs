//! Unit tests for Mumble DTOs, request validation, and stub client basics.

mod events;

use std::sync::atomic::{AtomicUsize, Ordering};

use emumble_core::error::EmumbleError;
use emumble_core::events::{ConnectionPhase, UiWaker};
use emumble_core::ids::{IdentityId, ServerEndpointKey};

use super::{MumbleClient, MumbleConnectRequest, MumbleError, StubMumbleClient};

struct CountingWaker(AtomicUsize);

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn sample_endpoint() -> ServerEndpointKey {
    ServerEndpointKey::new("mumble.example.com", 64738).expect("valid endpoint")
}

fn assert_send_sync<T: Send + Sync + ?Sized>() {}

#[test]
fn stub_starts_disconnected() {
    let client = StubMumbleClient::new();
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert_eq!(StubMumbleClient::default().state(), client.state());
    assert_send_sync::<StubMumbleClient>();
    assert_send_sync::<dyn MumbleClient>();
}

#[tokio::test]
async fn stub_disconnect_returns_protocol_error() {
    let client = StubMumbleClient::new();
    let err = client
        .disconnect()
        .await
        .expect_err("stub disconnect must return Err");
    assert!(matches!(err, EmumbleError::Protocol(_)));
}

#[test]
fn connect_request_debug_redacts_password_and_tokens() {
    let req = MumbleConnectRequest {
        endpoint: sample_endpoint(),
        username: "alice".to_owned(),
        password: Some("super-secret-password".to_owned()),
        access_tokens: vec!["secret-acl-token".to_owned()],
        identity_id: Some(IdentityId::parse("id-1").expect("valid identity id")),
    };

    let dbg = format!("{req:?}");
    assert!(!dbg.contains("super-secret-password"), "dbg={dbg}");
    assert!(!dbg.contains("secret-acl-token"), "dbg={dbg}");
    assert!(dbg.contains("[REDACTED]"), "dbg={dbg}");
    assert!(dbg.contains("access_token_count: 1"), "dbg={dbg}");

    let no_pw = MumbleConnectRequest::new(sample_endpoint(), "bob");
    let dbg_none = format!("{no_pw:?}");
    assert!(!dbg_none.contains("[REDACTED]"), "dbg={dbg_none}");
    assert!(dbg_none.contains("access_token_count: 0"), "dbg={dbg_none}");
}

#[test]
fn connect_request_validation_rejects_empty_and_control_username() {
    for bad_name in ["", "   ", "alice\n", "a\0b"] {
        let req = MumbleConnectRequest::new(sample_endpoint(), bad_name);
        assert!(
            matches!(req.validate(), Err(MumbleError::InvalidRequest(_))),
            "bad_name={bad_name:?}"
        );
    }

    let valid = MumbleConnectRequest::new(sample_endpoint(), "alice")
        .with_password("  spaced secret  ")
        .with_access_tokens(vec!["t1".to_owned()])
        .with_identity(IdentityId::parse("id-2").unwrap());
    valid.validate().expect("valid request");
}

#[tokio::test]
async fn stub_ping_server_returns_protocol_error() {
    let client = StubMumbleClient::new();
    let err = client
        .ping_server(sample_endpoint())
        .await
        .expect_err("stub ping_server must return Err");
    assert!(matches!(err, EmumbleError::Protocol(_)));
}
