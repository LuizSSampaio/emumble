mod support_core;

use std::collections::{HashMap, HashSet};
use std::error::Error as StdError;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;

use emumble_core::{
    AppEvent, BackendCommand, ConnectionPhase, EmumbleError, NoticeLevel, ServerEndpointKey,
    ServerId, UiWaker, UserOverrideKey,
};
use support_core::{
    CountingWaker, make_backend_connect, make_tofu_challenge, parse_identity_id, parse_server_id,
    user_key_cert_hash, user_key_name, user_override_key,
};

fn assert_error_bounds<T: StdError + Send + Sync + 'static>() {}

#[test]
fn e2e_t1_f02_01_error_variants_and_source() {
    assert_error_bounds::<EmumbleError>();

    let io_err = EmumbleError::StorageIo {
        path: PathBuf::from("/var/tmp/emumble/config.toml"),
        source: io::Error::new(io::ErrorKind::PermissionDenied, "permission denied"),
    };
    assert!(
        io_err.source().is_some(),
        "StorageIo must preserve underlying io::Error source"
    );
    let io_msg = io_err.to_string();
    assert!(!io_msg.is_empty());
    assert!(io_msg.contains("config.toml"));

    let variants = vec![
        EmumbleError::PathResolution("missing HOME".to_owned()),
        io_err,
        EmumbleError::ConfigParse {
            path: PathBuf::from("/tmp/broken.toml"),
            message: "unexpected token".to_owned(),
        },
        EmumbleError::UnsupportedSchemaVersion {
            found: 99,
            max_supported: 1,
        },
        EmumbleError::Validation("empty host".to_owned()),
        EmumbleError::NotFound("server missing".to_owned()),
        EmumbleError::Protocol("tls handshake failed".to_owned()),
        EmumbleError::Audio("device disconnected".to_owned()),
        EmumbleError::Media("encoder unavailable".to_owned()),
        EmumbleError::Vdo("signaling unreachable".to_owned()),
    ];

    assert_eq!(variants.len(), 10);
    for err in variants {
        let rendered = err.to_string();
        assert!(
            !rendered.trim().is_empty(),
            "Display output must be non-empty for {err:?}"
        );
    }
}

#[test]
fn e2e_t1_f02_02_server_id_round_trip() {
    let mut seen = HashSet::new();
    for _ in 0..32 {
        let id = ServerId::new_v4();
        assert!(!id.as_str().trim().is_empty());
        assert!(seen.insert(id.clone()), "ServerId::new_v4 must be unique");

        let parsed = parse_server_id(id.as_str()).expect("round-trip ServerId::parse");
        assert_eq!(parsed, id);
        assert_eq!(parsed.as_str(), id.as_str());
    }

    let mut map = HashMap::new();
    let sample = ServerId::new_v4();
    map.insert(sample.clone(), "primary-guild");
    let lookup = parse_server_id(sample.as_str()).expect("parse for lookup");
    assert_eq!(map.get(&lookup), Some(&"primary-guild"));
}

#[test]
fn e2e_t1_f02_03_identity_id_valid() {
    let valid = ["workstation_01-main", "alpha", "A_B-99", "0"];
    let mut set = HashSet::new();
    for raw in valid {
        let id = parse_identity_id(raw).unwrap_or_else(|e| {
            panic!("expected valid IdentityId for {raw:?}, got {e:?}");
        });
        assert_eq!(id.as_str(), raw);
        assert!(set.insert(id.clone()));

        let reparsed = parse_identity_id(id.as_str()).expect("reparse valid IdentityId");
        assert_eq!(reparsed, id);
    }
}

#[test]
fn e2e_t1_f02_04_endpoint_and_user_keys() {
    let ep = ServerEndpointKey::new("  Voice.MUMBLE.org ", 64738).expect("valid endpoint");
    assert_eq!(ep.host, "voice.mumble.org");
    assert_eq!(ep.port, 64738);

    let srv = ServerId::new_v4();
    let cert_user = user_key_cert_hash("deadbeef01234567").expect("valid cert hash");
    let name_user = user_key_name("deadbeef01234567").expect("valid name");
    assert_ne!(
        cert_user, name_user,
        "UserKey::CertHash and UserKey::Name must remain distinct"
    );

    let key_cert = user_override_key(srv.clone(), cert_user.clone());
    let key_name = user_override_key(srv, name_user);
    assert_ne!(key_cert, key_name);

    let mut overrides: HashMap<UserOverrideKey, f32> = HashMap::new();
    overrides.insert(key_cert.clone(), 1.25);
    overrides.insert(key_name.clone(), 0.5);

    assert_eq!(overrides.get(&key_cert), Some(&1.25));
    assert_eq!(overrides.get(&key_name), Some(&0.5));
}

#[test]
fn e2e_t1_f02_05_ui_waker_and_events() {
    let counter = Arc::new(CountingWaker::new());
    let waker: Arc<dyn UiWaker> = Arc::clone(&counter) as Arc<dyn UiWaker>;

    let thread_waker = Arc::clone(&waker);
    let handle = thread::spawn(move || {
        thread_waker.wake();
        thread_waker.wake();
    });
    handle.join().expect("waker thread join");
    assert_eq!(counter.count(), 2);

    let phases = [
        ConnectionPhase::Disconnected,
        ConnectionPhase::Connecting,
        ConnectionPhase::TofuPromptRequired,
        ConnectionPhase::Connected,
        ConnectionPhase::Reconnecting,
        ConnectionPhase::Disconnecting,
    ];
    assert_eq!(phases.len(), 6);

    let notices = [NoticeLevel::Info, NoticeLevel::Warning, NoticeLevel::Error];
    assert_eq!(notices.len(), 3);

    let ep = ServerEndpointKey::new("mumble.example.org", 64738).expect("valid endpoint");
    let connect_cmd = make_backend_connect(
        Some(ServerId::new_v4()),
        ep.clone(),
        "alice",
        Some("super-secret-pw"),
        Some(parse_identity_id("main-cert").expect("id")),
    );
    let cmd_dbg = format!("{connect_cmd:?}");
    assert!(
        !cmd_dbg.contains("super-secret-pw"),
        "BackendCommand::Connect Debug must redact password"
    );

    let cmds = vec![
        connect_cmd,
        BackendCommand::Disconnect,
        BackendCommand::TofuDecision {
            endpoint: ep.clone(),
            sha256_hex: "aa".repeat(32),
            remember: true,
            accept: true,
        },
        BackendCommand::Shutdown,
    ];

    let events = vec![
        AppEvent::BackendReady,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting),
        make_tofu_challenge(ep.clone(), &"bb".repeat(32), Some(&"aa".repeat(32))),
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            message: "retrying connection".to_owned(),
        },
    ];

    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (evt_tx, evt_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        for cmd in cmds {
            cmd_tx
                .send(cmd)
                .expect("send BackendCommand across threads");
        }
        for evt in events {
            evt_tx.send(evt).expect("send AppEvent across threads");
        }
    });
    worker.join().expect("event channel thread");

    let recv_cmds: Vec<BackendCommand> = cmd_rx.try_iter().collect();
    assert_eq!(recv_cmds.len(), 4);
    assert!(matches!(recv_cmds[0], BackendCommand::Connect { .. }));
    assert!(matches!(recv_cmds[1], BackendCommand::Disconnect));
    assert!(matches!(recv_cmds[2], BackendCommand::TofuDecision { .. }));
    assert!(matches!(recv_cmds[3], BackendCommand::Shutdown));

    let recv_evts: Vec<AppEvent> = evt_rx.try_iter().collect();
    assert_eq!(recv_evts.len(), 4);
    assert!(matches!(recv_evts[0], AppEvent::BackendReady));
    assert!(matches!(
        recv_evts[1],
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting)
    ));
    assert!(matches!(
        &recv_evts[2],
        AppEvent::TofuChallenge {
            endpoint,
            previous_sha256: Some(_),
            ..
        } if endpoint == &ep
    ));
    assert!(matches!(
        &recv_evts[3],
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            ..
        }
    ));
}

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
