use serde_json::json;

use crate::protocol::{
    DEFAULT_SALT, InboundSignalMessage, OutboundSignalMessage, PasswordMode, PeerPayload,
    PeerRoute, TurnServerCandidate, classify_inbound_value, decode_peer_payload, decrypt_message,
    encode_peer_payload, encrypt_with_iv, fallback_turn_servers, generate_hash, hash_room,
    hash_stream_id, key_for, parse_inbound_signal, sanitize_password, select_turn_servers,
    should_discover_turn, stream_hash_suffix,
};
use crate::traits::VdoIceServer;

#[test]
fn vectors_generate_hash() {
    for (input, len, expected) in [
        ("someEncryptionKey123vdo.ninja", 6, "808d64"),
        ("someEncryptionKey123vdo.ninja", 16, "808d646f7eb92052"),
        (
            "someEncryptionKey123vdo.ninja",
            0,
            "808d646f7eb92052344e1e668e340c852f8d675754acfae11d8cc49233c36eba",
        ),
        ("", 6, "e3b0c4"),
        ("p%20w%25%26%C3%A9vdo.ninja", 6, "6b7450"),
        (
            "myroomsomeEncryptionKey123vdo.ninja",
            16,
            "2f1a0139acdd5bdc",
        ),
        ("日本語テスト", 8, "4b09dffa"),
        ("abc", 3, "ba"),
        ("abc", 1, ""),
    ] {
        assert_eq!(generate_hash(input, len), expected);
    }
}

#[test]
fn vectors_stream_and_room_hash() {
    for (raw_pw, salt, sid, suffix, expected) in [
        (
            "someEncryptionKey123",
            "vdo.ninja",
            "mystream",
            "808d64",
            "mystream808d64",
        ),
        (
            "someEncryptionKey123",
            "vdo.ninja",
            "cam_1",
            "808d64",
            "cam_1808d64",
        ),
        (
            "hunter2",
            "vdo.ninja",
            "mystream",
            "1c2bdc",
            "mystream1c2bdc",
        ),
        (
            "p w%&é",
            "vdo.ninja",
            "mystream",
            "6b7450",
            "mystream6b7450",
        ),
        (
            "someEncryptionKey123",
            "example.com",
            "mystream",
            "b59479",
            "mystreamb59479",
        ),
        (
            "pässwörd",
            "rtc.ninja",
            "mystream",
            "982488",
            "mystream982488",
        ),
        ("pässwörd", "rtc.ninja", "a", "982488", "a982488"),
    ] {
        let san = sanitize_password(raw_pw);
        assert_eq!(stream_hash_suffix(&san, salt), suffix);
        assert_eq!(hash_stream_id(sid, &san, salt), expected);
    }

    for (raw_pw, salt, room, expected) in [
        (
            "someEncryptionKey123",
            "vdo.ninja",
            "myroom",
            "2f1a0139acdd5bdc",
        ),
        (
            "someEncryptionKey123",
            "vdo.ninja",
            "Room_42",
            "118a9c297d6c9f56",
        ),
        ("hunter2", "vdo.ninja", "myroom", "449451cf53baed1c"),
        ("hunter2", "vdo.ninja", "Room_42", "b6c7ee9f852e664a"),
        ("p w%&é", "vdo.ninja", "myroom", "bc1fb650bd6f77de"),
        ("p w%&é", "vdo.ninja", "Room_42", "47d8499de8d04673"),
        (
            "someEncryptionKey123",
            "example.com",
            "myroom",
            "80eaf23a380de1c4",
        ),
        (
            "someEncryptionKey123",
            "example.com",
            "Room_42",
            "559dc34ac874e90c",
        ),
        ("pässwörd", "rtc.ninja", "myroom", "a3418feb6b92fe1e"),
        ("pässwörd", "rtc.ninja", "Room_42", "94896de805fe2399"),
    ] {
        assert_eq!(hash_room(room, &sanitize_password(raw_pw), salt), expected);
    }
}

#[test]
fn vectors_aes_encryption_and_decryption() {
    for (phrase, key_hex, iv_hex, pt, expected_ct) in [
        (
            "someEncryptionKey123vdo.ninja",
            "808d646f7eb92052344e1e668e340c852f8d675754acfae11d8cc49233c36eba",
            "000102030405060708090a0b0c0d0e0f",
            "{\"type\":\"offer\",\"sdp\":\"v=0\\r\\no=- 1 1 IN IP4 127.0.0.1\\r\\n\"}",
            "e6e3b01add0693c318f82913da88759f8af7530f13a13b75bbd90ff45a7aac3d63cb2df0712929eddb707cf0e2562318a84a437a6797aa0a571da2373ad2ecd2",
        ),
        (
            "hunter2vdo.ninja",
            "1c2bdc9c5e5fc3164c7ffdf61d322e78d8980e97690574c63f0914abf8701411",
            "ffeeddccbbaa99887766554433221100",
            "[{\"candidate\":\"candidate:1 1 UDP 2122252543 192.168.1.2 51234 typ host\",\"sdpMLineIndex\":0,\"sdpMid\":\"0\"}]",
            "e76dd295623654cc92b43a212f497f684ba215a6577b7285c05f084257525531fd5eb6de6555aa08c17bee4cce4684b325418e52659aa4625379cff10ef04fd53036b4a60b8fb1b893820f02ef295aa739d7a4c4a37bad7b8a46c13f02ea9c4905c978b17785d8037207b38df5d99375",
        ),
        (
            "p%20w%25%26%C3%A9vdo.ninja",
            "6b745012eac8fe98f6a29dbee1b1e35f58df2fbc03e2c1ad9e03498b8e304c72",
            "0123456789abcdef0123456789abcdef",
            "\"exactly16bytes!!\"",
            "7885806c346dfef62d2eb9eaab66684d882e596de5e8cc1fabd8b07f8a105596",
        ),
        (
            "someEncryptionKey123vdo.ninja",
            "808d646f7eb92052344e1e668e340c852f8d675754acfae11d8cc49233c36eba",
            "00000000000000000000000000000000",
            "",
            "65f2fd4872b9e760270565efc3955690",
        ),
        (
            "owned%20passwordé日本🔊",
            "10aefdfaaaa8bbdd33aaac00704c0ece9e20dc2917299e1ea6a77c4988824245",
            "01010101010101010101010101010101",
            "{\"label\":\"café ÿ\"}",
            "46c51040cc301671ba77203f7c6d408581566caae504a8c869ee080f6364719f",
        ),
    ] {
        assert_eq!(hex::encode(key_for(phrase)), key_hex);
        let iv: [u8; 16] = hex::decode(iv_hex).unwrap().try_into().unwrap();
        let (ct, out_iv) = encrypt_with_iv(pt, phrase, &iv).unwrap();
        assert_eq!(ct, expected_ct);
        assert_eq!(out_iv, iv_hex);
        assert_eq!(decrypt_message(&ct, &out_iv, phrase).unwrap(), pt);
    }
}

#[test]
fn turn_and_wire_roundtrip() {
    let cands = vec![
        TurnServerCandidate {
            urls: vec!["turn:far.example:3478".into()],
            username: None,
            credential: None,
            tz_offset_minutes: 600,
        },
        TurnServerCandidate {
            urls: vec!["turn:near1.example:3478".into()],
            username: None,
            credential: None,
            tz_offset_minutes: -60,
        },
        TurnServerCandidate {
            urls: vec!["turn:near2.example:3478".into()],
            username: None,
            credential: None,
            tz_offset_minutes: 60,
        },
        TurnServerCandidate {
            urls: vec!["turns:tls.example:443".into()],
            username: None,
            credential: None,
            tz_offset_minutes: 30,
        },
    ];
    assert_eq!(
        select_turn_servers(&cands, 0, false)[2].urls[0],
        "turns:tls.example:443"
    );
    assert!(!fallback_turn_servers().is_empty());

    let custom = [VdoIceServer {
        urls: vec!["stun:127.0.0.1:3478".into()],
        username: None,
        credential: None,
    }];
    assert!(!should_discover_turn(&custom, true, "wss://wss.vdo.ninja"));
    assert!(!should_discover_turn(&[], false, "wss://wss.vdo.ninja"));
    assert!(!should_discover_turn(&[], true, "ws://127.0.0.1:9000"));
    assert!(!should_discover_turn(&[], true, "ws://localhost:9000"));
    assert!(!should_discover_turn(&[], true, "ws://[::1]:9000"));
    assert!(should_discover_turn(&[], true, "wss://wss.vdo.ninja"));

    let mode = PasswordMode::Custom("hunter2".into());
    let sdp = json!({"type": "offer", "sdp": "v=0"});
    let (wire_val, iv) = encode_peer_payload(&sdp, &mode, DEFAULT_SALT).unwrap();
    let msg = OutboundSignalMessage::Description {
        route: PeerRoute {
            peer_uuid: "peer-1".into(),
            stream_id: Some("cam1c2bdc".into()),
            session: Some("s1".into()),
        },
        payload: PeerPayload {
            data: wire_val,
            vector: iv,
            kind: Some("offer".into()),
        },
    };
    match parse_inbound_signal(&msg.to_json_string().unwrap()).unwrap() {
        InboundSignalMessage::Description { route, payload } => {
            assert_eq!(route.peer_uuid, "peer-1");
            assert_eq!(
                decode_peer_payload(
                    &payload.data,
                    payload.vector.as_deref(),
                    &mode,
                    DEFAULT_SALT
                )
                .unwrap(),
                sdp
            );
        }
        other => panic!("unexpected parsed message: {other:?}"),
    }
    assert!(matches!(
        classify_inbound_value(json!({"request": "offerSDP", "UUID": "u1"})),
        InboundSignalMessage::OfferSdp { .. }
    ));
}
