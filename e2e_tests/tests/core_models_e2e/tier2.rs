use std::collections::HashSet;

use emumble_core::{EmumbleError, ServerEndpointKey};

use crate::support_core::{parse_identity_id, parse_server_id, user_key_cert_hash, user_key_name};

#[test]
fn e2e_t2_f02_01_server_id_rejects_invalid() {
    let invalid = [
        "",
        "   ",
        ".",
        "..",
        "../evil",
        "a/b",
        "a\\b",
        "id\0bad",
        "has space",
    ];
    for raw in invalid {
        let res = parse_server_id(raw);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "ServerId::parse({raw:?}) must return Err(Validation), got {res:?}"
        );
    }
}

#[test]
fn e2e_t2_f02_02_identity_id_rejects_invalid() {
    let invalid = [
        "",
        ".",
        "..",
        "../etc",
        "a/b",
        "a\\b",
        "id with spaces",
        "id.pem",
        "id\0null",
        "café",
    ];
    for raw in invalid {
        let res = parse_identity_id(raw);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "IdentityId::parse({raw:?}) must return Err(Validation), got {res:?}"
        );
    }
}

#[test]
fn e2e_t2_f02_03_endpoint_rejects_invalid() {
    let invalid = [
        ("", 64738),
        ("   ", 64738),
        ("example.com", 0),
        ("host/path", 64738),
        ("host\\path", 64738),
        ("bad host.org", 64738),
        ("host\0.org", 64738),
        ("example.com:64738", 64738),
        (".", 64738),
        ("..", 64738),
    ];
    for (host, port) in invalid {
        let res = ServerEndpointKey::new(host, port);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "ServerEndpointKey::new({host:?}, {port}) must return Err(Validation), got {res:?}"
        );
    }
}

#[test]
fn e2e_t2_f02_04_endpoint_normalization_eq_hash() {
    let a = ServerEndpointKey::new("EXAMPLE.COM", 64738).expect("upper host");
    let b = ServerEndpointKey::new("  example.com ", 64738).expect("trimmed lower host");
    assert_eq!(a, b);

    let mut set = HashSet::new();
    set.insert(a);
    assert!(set.contains(&b));
}

#[test]
fn e2e_t2_f02_05_user_key_cert_hash_vs_name() {
    let upper = user_key_cert_hash("AABBCCDD00112233").expect("upper hex");
    let lower = user_key_cert_hash("aabbccdd00112233").expect("lower hex");
    assert_eq!(upper, lower);

    let mut set = HashSet::new();
    set.insert(upper);
    assert!(set.contains(&lower));

    let same_chars_name = user_key_name("aabbccdd00112233").expect("name");
    assert_ne!(lower, same_chars_name);
    assert!(!set.contains(&same_chars_name));

    for bad_hex in ["", "abc", "zzzz", "aa:bb", "aa bb"] {
        let res = user_key_cert_hash(bad_hex);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "UserKey::cert_hash({bad_hex:?}) must fail validation, got {res:?}"
        );
    }

    for bad_name in ["", "   ", "bad\0name"] {
        let res = user_key_name(bad_name);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "UserKey::name({bad_name:?}) must fail validation, got {res:?}"
        );
    }
}
