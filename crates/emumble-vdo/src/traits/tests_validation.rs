//! Unit tests for `VdoRoomId`, `VdoSignalingConfig`, and `VdoIceServer` validation.

use std::collections::{BTreeSet, HashSet};

use emumble_core::error::EmumbleError;

use super::{
    DEFAULT_SIGNALING_URL, MAX_ROOM_ID_LEN, VdoError, VdoIceServer, VdoRoomId, VdoSignalingConfig,
};

#[test]
fn vdo_room_id_valid_boundaries_and_traits() {
    let max_id = "a".repeat(MAX_ROOM_ID_LEN);
    for raw in ["room-1", "A_Z-09", "x", max_id.as_str()] {
        let id = VdoRoomId::new(raw).expect("valid room id");
        assert_eq!(id.as_str(), raw);
        assert_eq!(id.as_ref(), raw);
        assert_eq!(id.to_string(), raw);
        assert_eq!(raw.parse::<VdoRoomId>().unwrap(), id);
        assert_eq!(VdoRoomId::try_from(raw).unwrap(), id);
        assert_eq!(VdoRoomId::try_from(raw.to_owned()).unwrap(), id);
        let owned: String = id.clone().into();
        assert_eq!(owned, raw);
        assert_eq!(id.into_inner(), raw);
    }

    let r1 = VdoRoomId::parse("Alpha").unwrap();
    let r2 = VdoRoomId::parse("alpha").unwrap();
    assert_ne!(r1, r2, "room IDs preserve ASCII case");

    let mut btree = BTreeSet::new();
    btree.insert(r1.clone());
    btree.insert(r2.clone());
    assert_eq!(btree.len(), 2);

    let mut hash = HashSet::new();
    hash.insert(r1);
    hash.insert(r2);
    assert_eq!(hash.len(), 2);
}

#[test]
fn vdo_room_id_rejects_invalid_and_oversized() {
    let too_long = "r".repeat(MAX_ROOM_ID_LEN + 1);
    for bad in [
        "",
        too_long.as_str(),
        " room",
        "room ",
        "a b",
        "a/b",
        "a\\b",
        "a?b",
        "a#b",
        "a&b",
        "a=b",
        "a%b",
        "a:b",
        ".",
        "..",
        "room.1",
        "room\0id",
        "room\nid",
        "café",
    ] {
        let err = VdoRoomId::parse(bad).expect_err("invalid room id must fail");
        assert!(
            matches!(err, VdoError::Validation(_)),
            "bad={bad:?}, err={err:?}"
        );
        let core_err: EmumbleError = err.into();
        assert!(matches!(core_err, EmumbleError::Vdo(_)));
    }
}

#[test]
fn vdo_signaling_config_and_ice_validation() {
    let default_cfg = VdoSignalingConfig::default();
    assert_eq!(default_cfg.signaling_url, DEFAULT_SIGNALING_URL);
    assert!(default_cfg.is_tls());
    default_cfg
        .validate()
        .expect("default signaling config valid");

    for valid_url in [
        "wss://wss.vdo.ninja",
        "WSS://example.com:8443/signaling",
        "ws://127.0.0.1:8080",
        "ws://[::1]:8443/ws",
    ] {
        let cfg = VdoSignalingConfig {
            signaling_url: valid_url.to_owned(),
            ice_servers: Vec::new(),
            connect_timeout_ms: 5_000,
        };
        cfg.validate()
            .unwrap_or_else(|e| panic!("url {valid_url} failed: {e}"));
        assert_eq!(
            cfg.is_tls(),
            valid_url.to_ascii_lowercase().starts_with("wss")
        );
    }

    for bad_url in [
        "",
        "http://example.com",
        "https://example.com",
        "wss://",
        "wss:///path",
        "wss://host:0",
        "wss://host:99999",
        "wss://host:+443",
        "wss://user:pass@example.com",
        "wss://[::1",
        "wss://::1:443",
        "wss://[not-ipv6]:443",
        "wss://.example.com",
        "wss://example.com.",
        "wss://example..com",
        "wss://bad host.com",
        "wss://bad!host.com",
        "wss://example.com\n",
    ] {
        let cfg = VdoSignalingConfig {
            signaling_url: bad_url.to_owned(),
            ice_servers: Vec::new(),
            connect_timeout_ms: 5_000,
        };
        assert!(cfg.validate().is_err(), "url {bad_url:?} should fail");
    }

    let zero_timeout = VdoSignalingConfig {
        connect_timeout_ms: 0,
        ..VdoSignalingConfig::default()
    };
    assert!(zero_timeout.validate().is_err());

    for valid_ice in [
        "stun:stun.l.google.com:19302",
        "STUNS:turn.example.com:5349",
        "turn:turn.example.com:3478?transport=udp",
        "turns:turn.example.com:5349?transport=tcp",
    ] {
        let ice = VdoIceServer {
            urls: vec![valid_ice.to_owned()],
            username: Some("user".to_owned()),
            credential: Some("pass with spaces".to_owned()),
        };
        ice.validate()
            .unwrap_or_else(|e| panic!("ice {valid_ice} failed: {e}"));
    }

    assert!(
        VdoIceServer {
            urls: Vec::new(),
            username: None,
            credential: None,
        }
        .validate()
        .is_err()
    );
    assert!(
        VdoIceServer {
            urls: vec!["http://not-ice.example.com".to_owned()],
            username: None,
            credential: None,
        }
        .validate()
        .is_err()
    );
    assert!(
        VdoIceServer {
            urls: vec!["stun:".to_owned()],
            username: None,
            credential: None,
        }
        .validate()
        .is_err()
    );
    assert!(
        VdoIceServer {
            urls: vec!["stun:stun.example.com:3478".to_owned()],
            username: Some("   ".to_owned()),
            credential: None,
        }
        .validate()
        .is_err()
    );
    assert!(
        VdoIceServer {
            urls: vec!["turn:turn.example.com:3478".to_owned()],
            username: Some("u".to_owned()),
            credential: Some(String::new()),
        }
        .validate()
        .is_err()
    );
    assert!(
        VdoIceServer {
            urls: vec!["turn:turn.example.com:3478".to_owned()],
            username: Some("u".to_owned()),
            credential: Some("bad\nsecret".to_owned()),
        }
        .validate()
        .is_err()
    );
}
