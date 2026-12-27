use std::sync::Arc;

use emumble_app::bridge::{
    BackendHandler, BridgeConfig, DefaultBackendHandler, EventEmitter, UiBridge,
};
use emumble_app::logging::{
    REDACTED, Redacted, build_env_filter, build_subscriber, redact_opt, redact_pem, redact_secret,
    redact_url,
};
use emumble_core::{BackendCommand, IdentityId, NoopUiWaker, ServerId};

use crate::helpers::{SharedBuffer, TEST_WAIT_TIMEOUT, sample_endpoint, wait_for_raw_events};

#[test]
fn logging_redacts_secrets_and_urls_and_pem() {
    let secret = "super-secret-password-999";
    assert_eq!(redact_secret(secret), REDACTED);
    assert_eq!(redact_opt(Some(secret)), Some(REDACTED));
    assert_eq!(redact_opt(None), None);

    let wrapped = Redacted::new(secret.to_owned());
    assert_eq!(format!("{wrapped:?}"), REDACTED);
    assert_eq!(format!("{wrapped}"), REDACTED);
    assert_eq!(wrapped.expose(), secret);
    assert_eq!(wrapped.into_inner(), secret);

    let url = "wss://alice:p@ssword@[::1]:8443/room?Token=abc123&room=lobby#API_KEY=xyz789&view=1";
    let redacted_url = redact_url(url);
    assert!(!redacted_url.contains("alice"), "url={redacted_url}");
    assert!(!redacted_url.contains("p@ssword"), "url={redacted_url}");
    assert!(!redacted_url.contains("abc123"), "url={redacted_url}");
    assert!(!redacted_url.contains("xyz789"), "url={redacted_url}");
    assert!(
        redacted_url.contains("[::1]:8443/room"),
        "url={redacted_url}"
    );
    assert!(redacted_url.contains("room=lobby"), "url={redacted_url}");
    assert!(redacted_url.contains("view=1"), "url={redacted_url}");
    assert!(redacted_url.contains(REDACTED), "url={redacted_url}");

    let pem_closed =
        "prefix\n-----BEGIN PRIVATE KEY-----\nMIISECRETKEYDATA\n-----END PRIVATE KEY-----\nsuffix";
    let pem_closed_out = redact_pem(pem_closed);
    assert!(pem_closed_out.contains("prefix"));
    assert!(pem_closed_out.contains("suffix"));
    assert!(!pem_closed_out.contains("MIISECRETKEYDATA"));

    let pem_open = "before -----BEGIN CERTIFICATE-----\nUNCLOSEDSECRET";
    let pem_open_out = redact_pem(pem_open);
    assert!(pem_open_out.contains("before "));
    assert!(!pem_open_out.contains("UNCLOSEDSECRET"));

    // Verify DefaultBackendHandler logging and emitted events never leak passwords.
    let (filter, _) = build_env_filter(Some("debug"));
    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);
    let mut direct_handler = DefaultBackendHandler::default();
    let (emitter, mut event_rx) = EventEmitter::channel(8, Arc::new(NoopUiWaker));
    let cmd = BackendCommand::Connect {
        bookmark_id: Some(ServerId::parse("srv-1").expect("valid server id")),
        endpoint: sample_endpoint(),
        username: "alice".to_owned(),
        password: Some(secret.to_owned()),
        identity_id: Some(IdentityId::parse("id-1").expect("valid identity id")),
    };
    let captured_direct = buf.clone();
    tracing::subscriber::with_default(subscriber, || {
        direct_handler.handle_command(cmd.clone(), &emitter);
    });
    let out = captured_direct.contents();
    assert!(
        out.contains(REDACTED),
        "expected [REDACTED] in handler logs: {out}"
    );
    assert!(
        out.contains("has_password=true"),
        "expected has_password=true in handler logs: {out}"
    );
    assert!(
        !out.contains(secret),
        "password leaked into handler logs: {out}"
    );
    while let Ok(event) = event_rx.try_recv() {
        let rendered = format!("{event:?}");
        assert!(
            !rendered.contains(secret),
            "direct event leaked password: {rendered}"
        );
    }

    // Exercise DefaultBackendHandler through the live bridge and verify notices omit secret.
    let bridge = UiBridge::start_with_handler(
        Arc::new(NoopUiWaker),
        BridgeConfig::default(),
        DefaultBackendHandler::default(),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let _ = wait_for_raw_events(&handle, 1, TEST_WAIT_TIMEOUT);
    handle.send_command(cmd).expect("send connect");
    let events = wait_for_raw_events(&handle, 3, TEST_WAIT_TIMEOUT);
    for event in &events {
        let rendered = format!("{event:?}");
        assert!(
            !rendered.contains(secret),
            "event leaked password: {rendered}"
        );
    }
}

#[test]
fn redaction_handles_semicolon_queries_fragments_and_multiple_pem_blocks() {
    let url =
        "https://example.org:8443/path?room=studio;PASSWORD=abc;view=1#section?auth=xyz&ok=true";
    let redacted = redact_url(url);
    assert!(redacted.contains("room=studio"), "url={redacted}");
    assert!(redacted.contains("view=1"), "url={redacted}");
    assert!(redacted.contains("PASSWORD=[REDACTED]"), "url={redacted}");
    assert!(
        redacted.contains("#section?auth=[REDACTED]&ok=true"),
        "url={redacted}"
    );
    assert!(!redacted.contains("abc"), "url={redacted}");
    assert!(!redacted.contains("xyz"), "url={redacted}");

    let relative = redact_url("/relative/path?token=topsecret&user=bob");
    assert_eq!(relative, "/relative/path?token=[REDACTED]&user=bob");
    assert_eq!(
        redact_url("https://example.org/?email=a@b"),
        "https://example.org/?email=a@b"
    );

    let pem = "x-----BEGIN PRIVATE KEY-----\nONE\n-----END PRIVATE KEY----- y\n-----BEGIN CERTIFICATE-----\nTWO\n-----END CERTIFICATE----- z -----BEGIN OPENSSH PRIVATE KEY-----\nTAIL";
    let out = redact_pem(pem);
    assert!(out.contains('x') && out.contains("y") && out.contains('z'));
    assert!(!out.contains("ONE"));
    assert!(!out.contains("TWO"));
    assert!(!out.contains("TAIL"));
    assert_eq!(out.matches("[REDACTED PEM BLOCK]").count(), 3);
}
