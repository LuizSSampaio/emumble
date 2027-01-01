use super::*;

#[test]
fn defaults_presets_roundtrip_and_redaction() {
    let def = VdoSettings::default();
    assert_eq!(def.signaling_url, "wss://wss.vdo.ninja");
    assert!(def.stun_servers.is_empty());
    assert!(def.turn_servers.is_empty());
    assert_eq!(def.default_preset, VdoPreset::P720_30);
    assert_eq!(def.custom_bitrate_kbps, None);
    assert_eq!(def.preferred_encoder, VdoEncoderPreference::Auto);
    assert!(!def.include_system_audio);
    assert!(def.auto_pause_preview_in_background);
    def.validate().expect("default vdo settings valid");

    let full = VdoSettings {
        signaling_url: "wss://relay.example.org/ws".to_owned(),
        preferred_encoder: VdoEncoderPreference::Nvenc,
        include_system_audio: true,
        auto_pause_preview_in_background: false,
        custom_bitrate_kbps: Some(6_000),
        stun_servers: vec!["stun:stun.example.org:3478".to_owned()],
        default_preset: VdoPreset::Custom { bitrate_kbps: 4500 },
        turn_servers: vec![
            TurnServerConfig::new(
                "turns:turn.example.org:5349?transport=tcp",
                Some("alice".to_owned()),
                Some("super-secret-turn-cred".to_owned()),
            )
            .expect("turn"),
        ],
    };

    let debug = format!("{full:?}");
    assert!(!debug.contains("super-secret-turn-cred"), "debug={debug}");
    assert!(debug.contains("Some(\"[REDACTED]\")"), "debug={debug}");
    assert!(debug.contains("alice"), "debug={debug}");

    let empty_cred = TurnServerConfig {
        url: "turn:turn.example.org:3478".to_owned(),
        username: None,
        credential: Some(String::new()),
    };
    assert!(format!("{empty_cred:?}").contains("Some(\"[REDACTED]\")"));

    let no_cred = TurnServerConfig {
        url: "turn:turn.example.org:3478".to_owned(),
        username: None,
        credential: None,
    };
    assert!(!format!("{no_cred:?}").contains("[REDACTED]"));

    let toml_text = toml::to_string_pretty(&full).expect("toml ser");
    let decoded_toml: VdoSettings = toml::from_str(&toml_text).expect("toml de");
    assert_eq!(decoded_toml, full);

    let json_text = serde_json::to_string(&full).expect("json ser");
    let decoded_json: VdoSettings = serde_json::from_str(&json_text).expect("json de");
    assert_eq!(decoded_json, full);

    for preset in [
        VdoPreset::P720_30,
        VdoPreset::P720_60,
        VdoPreset::P1080_30,
        VdoPreset::P1080_60,
        VdoPreset::Source,
        VdoPreset::Custom { bitrate_kbps: 2500 },
    ] {
        let s = VdoSettings {
            default_preset: preset,
            ..VdoSettings::default()
        };
        let t = toml::to_string_pretty(&s).expect("preset toml");
        assert_eq!(toml::from_str::<VdoSettings>(&t).expect("preset de"), s);
    }

    // Partial TOML fills defaults and ignores unknown fields.
    let partial: VdoSettings =
        toml::from_str("include_system_audio = true\nfuture_flag = 1\n").expect("partial");
    assert_eq!(partial.signaling_url, DEFAULT_VDO_SIGNALING_URL);
    assert!(partial.include_system_audio);
    assert!(partial.auto_pause_preview_in_background);
}

#[test]
fn validates_urls_and_bitrate_bounds() {
    for ok_ws in [
        "wss://wss.vdo.ninja",
        "ws://127.0.0.1:8080/signal",
        "WSS://SIGNAL.EXAMPLE.ORG",
    ] {
        let s = VdoSettings {
            signaling_url: ok_ws.to_owned(),
            ..VdoSettings::default()
        };
        assert!(s.validate().is_ok(), "expected ok for {ok_ws:?}");
    }

    for bad_ws in [
        "",
        "   ",
        "https://wss.vdo.ninja",
        "http://localhost:8080",
        "ftp://example.org",
        "wss://",
        "wss:///path",
        "wss://:443",
        "wss://host with space",
        "wss://host\n",
        " wss://wss.vdo.ninja",
    ] {
        let s = VdoSettings {
            signaling_url: bad_ws.to_owned(),
            ..VdoSettings::default()
        };
        assert!(s.validate().is_err(), "expected error for {bad_ws:?}");
    }

    for bad_stun in [
        "",
        "http://stun.example.org",
        "stun:",
        "stun::3478",
        "stun:host space",
    ] {
        let s = VdoSettings {
            stun_servers: vec![bad_stun.to_owned()],
            ..VdoSettings::default()
        };
        assert!(
            s.validate().is_err(),
            "expected stun error for {bad_stun:?}"
        );
    }

    for bad_turn in [
        "",
        "stun:example.org:3478",
        "turn:",
        "turns:?transport=tcp",
        "turn:host\0",
    ] {
        assert!(
            TurnServerConfig::new(bad_turn, None, None).is_err(),
            "expected turn error for {bad_turn:?}"
        );
    }

    let mut bad_bitrate = VdoSettings {
        default_preset: VdoPreset::Custom { bitrate_kbps: 0 },
        ..VdoSettings::default()
    };
    assert!(bad_bitrate.validate().is_err());
    bad_bitrate.default_preset = VdoPreset::P720_30;
    bad_bitrate.custom_bitrate_kbps = Some(MAX_CUSTOM_BITRATE_KBPS + 1);
    assert!(bad_bitrate.validate().is_err());
}

#[test]
fn signaling_url_validation_rejects_userinfo_malformed_hosts_and_ports() {
    for ok in [
        "ws://localhost:8080",
        "wss://[::1]:443",
        "WSS://Signal.Example.ORG:8443/ws?x=1",
    ] {
        let settings = VdoSettings {
            signaling_url: ok.to_owned(),
            ..VdoSettings::default()
        };
        settings
            .validate()
            .unwrap_or_else(|err| panic!("expected valid signaling URL {ok:?}: {err}"));
    }

    for bad in [
        "wss://user:pass@signal.example.org",
        "wss://user@signal.example.org",
        "wss://signal.example.org:99999",
        "wss://signal.example.org:0",
        "wss://signal.example.org:abc",
        "wss://2001:db8::1",
        "wss://[::1",
        "wss://[::1]suffix",
        "wss://[1.2.3.4]:443",
        "wss://bad_host.example.org",
        "wss://.example.org",
        "wss://example.org.",
        "wss://example..org",
        "wss://[::1]:",
    ] {
        let settings = VdoSettings {
            signaling_url: bad.to_owned(),
            ..VdoSettings::default()
        };
        assert!(
            settings.validate().is_err(),
            "expected invalid signaling URL {bad:?} to be rejected"
        );
    }
}
