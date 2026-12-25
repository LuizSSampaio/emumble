use emumble_core::events::RichTextBlockKind;
use emumble_mumble::html::{parse_sanitized_to_blocks, sanitize_and_parse, sanitize_mumble_html};
use emumble_mumble::session::ServerStateMirror;
use mumble_client_protocol::proto;

#[test]
fn adversarial_xss_and_huge_unclosed_html_payloads() {
    let payloads = [
        r#"<SCRIPT>alert('xss')</SCRIPT>"#,
        r#"<img src=x onerror=alert(1)>"#,
        r#"<svg onload="alert(1)"><circle/></svg>"#,
        r#"<body onload=alert(1)>hi</body>"#,
        r#"<iframe srcdoc="<script>alert(1)</script>"></iframe>"#,
        r#"<a href="JaVaScRiPt:alert(1)">click</a>"#,
        r#"<a href="&#x6a;&#x61;vascript:alert(1)">entity-js</a>"#,
        r#"<a href="	javascript:alert(1)">tab-js</a>"#,
        r#"<a href="data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==">data</a>"#,
        r#"<a href="vbscript:msgbox(1)">vb</a>"#,
        r#"<a data-href="https://evil.test">data-href</a>"#,
        r#"<p><<script>alert(1)//<</script></p>"#,
        &"<p><b><i><u><span><a href=\"https://a.test\">".repeat(500),
        &"x".repeat(128 * 1024),
        "",
    ];

    for payload in payloads {
        let (clean, blocks) = sanitize_and_parse(payload, true);
        let lower = clean.to_ascii_lowercase();
        assert!(!lower.contains("<script"), "script leaked in: {clean}");
        assert!(!lower.contains("<iframe"), "iframe leaked in: {clean}");
        assert!(!lower.contains("<img"), "img leaked in: {clean}");
        assert!(!lower.contains("<svg"), "svg leaked in: {clean}");
        assert!(!lower.contains("onerror"), "onerror leaked in: {clean}");
        assert!(!lower.contains("onload"), "onload leaked in: {clean}");
        assert!(!lower.contains("javascript:"), "js url leaked in: {clean}");
        assert!(!lower.contains("vbscript:"), "vbs url leaked in: {clean}");
        assert!(!lower.contains("data:"), "data url leaked in: {clean}");

        for b in &blocks {
            for s in &b.spans {
                if let Some(href) = &s.link_href {
                    let h = href.to_ascii_lowercase();
                    assert!(
                        h.starts_with("http://")
                            || h.starts_with("https://")
                            || h.starts_with("mumble://"),
                        "unsafe link_href leaked: {href}"
                    );
                }
            }
        }
    }

    // Direct call to parse_sanitized_to_blocks must reject data-href / obfuscated schemes too
    let direct = parse_sanitized_to_blocks(
        r#"<a data-href="https://evil.test">bad</a><a href="&#x6a;avascript:alert(1)">js</a>"#,
    );
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].kind, RichTextBlockKind::Paragraph);
    for span in &direct[0].spans {
        assert_ne!(
            span.link_href.as_deref(),
            Some("https://evil.test"),
            "data-href attribute must not be parsed as href"
        );
        assert!(
            span.link_href
                .as_deref()
                .is_none_or(|u| !u.to_ascii_lowercase().contains("javascript:"))
        );
    }

    // Plain-text mode escapes everything cleanly
    let plain = sanitize_mumble_html("<script>alert(1)</script> & \"x\"", false);
    assert!(!plain.contains('<'));
    assert!(plain.contains("&lt;script&gt;"));
}

#[test]
fn state_mirror_server_sync_before_and_after_server_config_and_cleanups() {
    let mut mirror = ServerStateMirror::new();
    mirror.apply_server_sync(&proto::ServerSync {
        session: Some(9),
        max_bandwidth: Some(64_000),
        welcome_text: Some("<b>Welcome</b>".to_owned()),
        permissions: Some(0x0f),
    });
    // ServerConfig arrives AFTER ServerSync with allow_html=true and a different welcome_text
    let cfg = mirror.apply_server_config(proto::ServerConfig {
        max_bandwidth: Some(96_000),
        allow_html: Some(true),
        message_length: Some(500),
        image_message_length: Some(2000),
        max_users: Some(32),
        recording_allowed: Some(true),
        welcome_text: Some("<i>Ignored</i>".to_owned()),
    });
    assert_eq!(cfg.welcome_text_html.as_deref(), Some("<b>Welcome</b>"));
    assert_eq!(cfg.max_bandwidth, Some(96_000));
    assert_eq!(mirror.permissions_for(0), Some(0x0f));

    // ChannelRemove removes channel and its cached permissions
    mirror.apply_channel_state(proto::ChannelState {
        channel_id: Some(7),
        parent: Some(0),
        name: Some("Room".to_owned()),
        ..Default::default()
    });
    mirror.apply_permission_query(&proto::PermissionQuery {
        channel_id: Some(7),
        permissions: Some(0x77),
        flush: Some(false),
    });
    assert_eq!(mirror.permissions_for(7), Some(0x77));
    assert!(mirror.apply_channel_remove(7));
    assert_eq!(mirror.permissions_for(7), None);

    // UserRemove queues session for jitter cleanup
    mirror.apply_user_state(proto::UserState {
        session: Some(55),
        name: Some("guest".to_owned()),
        channel_id: Some(0),
        ..Default::default()
    });
    assert!(mirror.apply_user_remove(55).is_some());
    assert_eq!(mirror.drain_removed_sessions(), vec![55]);
    assert!(mirror.drain_removed_sessions().is_empty());
}
