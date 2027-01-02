use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{IdentityId, ServerEndpointKey, ServerId, UserKey, UserOverrideKey};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct IdWrapper<T> {
    id: T,
}

#[test]
fn server_id_and_identity_id_validation_and_serde() {
    let srv = ServerId::parse("A_B-123").expect("valid ServerId");
    assert_eq!(srv.as_str(), "A_B-123");
    assert_eq!(AsRef::<str>::as_ref(&srv), "A_B-123");
    assert_eq!(srv.to_string(), "A_B-123");
    assert_eq!("A_B-123".parse::<ServerId>().expect("FromStr"), srv);
    assert_eq!(
        ServerId::try_from("abc").expect("TryFrom &str").as_str(),
        "abc"
    );
    assert_eq!(
        ServerId::try_from("abc".to_owned())
            .expect("TryFrom String")
            .into_inner(),
        "abc"
    );
    assert_eq!(String::from(srv.clone()), "A_B-123");

    let id = IdentityId::parse("A_B-123").expect("valid IdentityId");
    assert_eq!(id.as_str(), "A_B-123");
    assert_eq!(AsRef::<str>::as_ref(&id), "A_B-123");
    assert_eq!(id.to_string(), "A_B-123");
    assert_eq!("A_B-123".parse::<IdentityId>().expect("FromStr"), id);
    assert_eq!(
        IdentityId::try_from("abc").expect("TryFrom &str").as_str(),
        "abc"
    );
    assert_eq!(
        IdentityId::try_from("abc".to_owned())
            .expect("TryFrom String")
            .into_inner(),
        "abc"
    );
    assert_eq!(String::from(id.clone()), "A_B-123");

    let srv_v4 = ServerId::new_v4();
    let id_v4 = IdentityId::new_v4();
    assert_eq!(
        srv_v4
            .to_string()
            .parse::<ServerId>()
            .expect("uuid ServerId"),
        srv_v4
    );
    assert_eq!(
        id_v4
            .to_string()
            .parse::<IdentityId>()
            .expect("uuid IdentityId"),
        id_v4
    );

    let srv_json = serde_json::to_string(&srv_v4).expect("serialize ServerId json");
    assert_eq!(
        serde_json::from_str::<ServerId>(&srv_json).expect("deserialize ServerId json"),
        srv_v4
    );
    let id_json = serde_json::to_string(&id_v4).expect("serialize IdentityId json");
    assert_eq!(
        serde_json::from_str::<IdentityId>(&id_json).expect("deserialize IdentityId json"),
        id_v4
    );

    let srv_toml = toml::to_string(&IdWrapper { id: srv_v4.clone() }).expect("toml ServerId");
    assert_eq!(
        toml::from_str::<IdWrapper<ServerId>>(&srv_toml)
            .expect("deserialize ServerId toml")
            .id,
        srv_v4
    );
    let id_toml = toml::to_string(&IdWrapper { id: id_v4.clone() }).expect("toml IdentityId");
    assert_eq!(
        toml::from_str::<IdWrapper<IdentityId>>(&id_toml)
            .expect("deserialize IdentityId toml")
            .id,
        id_v4
    );

    let invalid = [
        "",
        ".",
        "..",
        "../cert",
        "a/b",
        "a\\b",
        "id with space",
        " id",
        "id\0",
        "id.pem",
        "café",
    ];

    for raw in invalid {
        assert!(
            ServerId::new(raw).is_err(),
            "ServerId::new accepted {raw:?}"
        );
        assert!(
            ServerId::parse(raw).is_err(),
            "ServerId::parse accepted {raw:?}"
        );
        assert!(
            raw.parse::<ServerId>().is_err(),
            "ServerId FromStr accepted {raw:?}"
        );
        assert!(
            ServerId::try_from(raw).is_err(),
            "ServerId TryFrom<&str> accepted {raw:?}"
        );
        assert!(
            ServerId::try_from(raw.to_owned()).is_err(),
            "ServerId TryFrom<String> accepted {raw:?}"
        );

        assert!(
            IdentityId::new(raw).is_err(),
            "IdentityId::new accepted {raw:?}"
        );
        assert!(
            IdentityId::parse(raw).is_err(),
            "IdentityId::parse accepted {raw:?}"
        );
        assert!(
            raw.parse::<IdentityId>().is_err(),
            "IdentityId FromStr accepted {raw:?}"
        );
        assert!(
            IdentityId::try_from(raw).is_err(),
            "IdentityId TryFrom<&str> accepted {raw:?}"
        );
        assert!(
            IdentityId::try_from(raw.to_owned()).is_err(),
            "IdentityId TryFrom<String> accepted {raw:?}"
        );

        let json_payload = serde_json::to_string(raw).expect("json string");
        assert!(
            serde_json::from_str::<ServerId>(&json_payload).is_err(),
            "JSON ServerId accepted {raw:?}"
        );
        assert!(
            serde_json::from_str::<IdentityId>(&json_payload).is_err(),
            "JSON IdentityId accepted {raw:?}"
        );

        let toml_payload = format!("id = {json_payload}\n");
        assert!(
            toml::from_str::<IdWrapper<ServerId>>(&toml_payload).is_err(),
            "TOML ServerId accepted {raw:?}"
        );
        assert!(
            toml::from_str::<IdWrapper<IdentityId>>(&toml_payload).is_err(),
            "TOML IdentityId accepted {raw:?}"
        );
    }

    let btree: BTreeSet<ServerId> = [
        ServerId::parse("b").expect("b"),
        ServerId::parse("a").expect("a"),
        ServerId::parse("a").expect("a dup"),
    ]
    .into_iter()
    .collect();
    assert_eq!(btree.len(), 2);

    let hash_set: HashSet<IdentityId> = [
        IdentityId::parse("x").expect("x"),
        IdentityId::parse("x").expect("x dup"),
        IdentityId::parse("y").expect("y"),
    ]
    .into_iter()
    .collect();
    assert_eq!(hash_set.len(), 2);
}

#[test]
fn server_endpoint_key_normalization_ipv6_validation_and_serde() {
    let domain = ServerEndpointKey::new("  Mumble.Example.COM  ", 64738).expect("valid domain");
    assert_eq!(domain.host(), "mumble.example.com");
    assert_eq!(domain.port(), 64738);
    assert_eq!(AsRef::<str>::as_ref(&domain), "mumble.example.com");
    assert_eq!(domain.to_string(), "mumble.example.com:64738");
    assert_eq!(
        "mumble.example.com:64738"
            .parse::<ServerEndpointKey>()
            .expect("FromStr domain"),
        domain
    );

    let v6_bracketed = ServerEndpointKey::new("[2001:0DB8:0:0::1]", 64738).expect("bracketed ipv6");
    let v6_unbracketed = ServerEndpointKey::new("2001:db8::1", 64738).expect("unbracketed ipv6");
    assert_eq!(v6_bracketed.host(), "2001:db8::1");
    assert_eq!(v6_bracketed, v6_unbracketed);
    assert_eq!(v6_bracketed.to_string(), "[2001:db8::1]:64738");
    assert_eq!(
        "[2001:0DB8::1]:64738"
            .parse::<ServerEndpointKey>()
            .expect("FromStr ipv6"),
        v6_bracketed
    );

    let lo_a = ServerEndpointKey::new("[::1]", 64738).expect("bracketed ::1");
    let lo_b = ServerEndpointKey::new("::1", 64738).expect("unbracketed ::1");
    assert_eq!(lo_a, lo_b);
    assert_eq!(lo_a.cmp(&lo_b), std::cmp::Ordering::Equal);
    assert_eq!(lo_a.to_string(), "[::1]:64738");
    let mut set = HashSet::new();
    set.insert(lo_a);
    assert!(!set.insert(lo_b));

    assert_eq!(
        ServerEndpointKey::try_from(("Example.ORG".to_owned(), 64738))
            .expect("TryFrom String tuple")
            .host,
        "example.org"
    );
    assert_eq!(
        ServerEndpointKey::try_from(("127.0.0.1", 64738))
            .expect("TryFrom &str tuple")
            .to_string(),
        "127.0.0.1:64738"
    );

    let json = serde_json::to_string(&v6_bracketed).expect("json serialize");
    assert_eq!(
        serde_json::from_str::<ServerEndpointKey>(&json).expect("json deserialize"),
        v6_bracketed
    );
    let normalized_from_json: ServerEndpointKey =
        serde_json::from_str(r#"{"host":"  HOST.Example.COM ","port":64738}"#)
            .expect("json normalization");
    assert_eq!(normalized_from_json.host, "host.example.com");

    let toml_text = toml::to_string(&domain).expect("toml serialize");
    assert_eq!(
        toml::from_str::<ServerEndpointKey>(&toml_text).expect("toml deserialize"),
        domain
    );
    let normalized_from_toml: ServerEndpointKey =
        toml::from_str("host = \"[2001:0DB8::1]\"\nport = 64738\n")
            .expect("toml ipv6 normalization");
    assert_eq!(normalized_from_toml, v6_bracketed);

    assert!(ServerEndpointKey::new("example.com", 0).is_err());
    assert!(
        serde_json::from_str::<ServerEndpointKey>(r#"{"host":"example.com","port":0}"#).is_err()
    );
    assert!(toml::from_str::<ServerEndpointKey>("host = \"example.com\"\nport = 0\n").is_err());

    let invalid_hosts = [
        "",
        "   ",
        "bad host.com",
        "host\t.com",
        "host\0",
        "host/path",
        "host\\path",
        "example.com:64738",
        "[::1",
        "::1]",
        "[not-ipv6]",
        "[]",
        "mid[bracket]",
        ".",
        "..",
        "a..b",
        ".example.com",
        "example.com.",
    ];
    for bad_host in invalid_hosts {
        assert!(
            ServerEndpointKey::new(bad_host, 64738).is_err(),
            "ServerEndpointKey::new accepted {bad_host:?}"
        );
        let json_bad = serde_json::json!({ "host": bad_host, "port": 64738 }).to_string();
        assert!(
            serde_json::from_str::<ServerEndpointKey>(&json_bad).is_err(),
            "JSON ServerEndpointKey accepted {bad_host:?}"
        );
        let host_toml = serde_json::to_string(bad_host).expect("escaped string");
        let toml_bad = format!("host = {host_toml}\nport = 64738\n");
        assert!(
            toml::from_str::<ServerEndpointKey>(&toml_bad).is_err(),
            "TOML ServerEndpointKey accepted {bad_host:?}"
        );
    }

    let invalid_from_str = [
        "",
        "example.com",
        "::1:64738",
        " example.com:64738",
        "example.com:64738 ",
        "example.com:0",
        "example.com:",
        "example.com:+64738",
        "example.com:abc",
        "example.com:99999",
        "[example.com]:64738",
        "[::1:64738",
    ];
    for bad in invalid_from_str {
        assert!(
            bad.parse::<ServerEndpointKey>().is_err(),
            "FromStr ServerEndpointKey accepted {bad:?}"
        );
    }
}

#[test]
fn user_key_validation_normalization_and_serde() {
    let upper = UserKey::cert_hash("AABBCCDD00112233").expect("valid hex");
    let lower = UserKey::cert_hash("aabbccdd00112233").expect("valid lowercase hex");
    assert_eq!(upper, lower);
    assert!(upper.is_cert_hash());
    assert_eq!(upper.as_str(), "aabbccdd00112233");
    assert_eq!(AsRef::<str>::as_ref(&upper), "aabbccdd00112233");
    assert_eq!(upper.to_string(), "cert:aabbccdd00112233");
    assert_eq!(
        "cert:AABBCCDD00112233"
            .parse::<UserKey>()
            .expect("FromStr cert"),
        upper
    );

    let cert_json = serde_json::to_string(&upper).expect("json serialize cert");
    assert_eq!(
        cert_json,
        r#"{"kind":"cert_hash","value":"aabbccdd00112233"}"#
    );
    assert_eq!(
        serde_json::from_str::<UserKey>(r#"{"kind":"cert_hash","value":"AABBCCDD00112233"}"#)
            .expect("json normalize cert"),
        upper
    );
    let cert_toml = toml::to_string(&upper).expect("toml serialize cert");
    assert_eq!(
        toml::from_str::<UserKey>(&cert_toml).expect("toml deserialize cert"),
        upper
    );

    let bad_hashes = ["", "abc", "zzzz", "aa:bb", "aa bb", "dead\nbeef"];
    for bad in bad_hashes {
        assert!(
            UserKey::cert_hash(bad).is_err(),
            "cert_hash accepted {bad:?}"
        );
        assert!(
            format!("cert:{bad}").parse::<UserKey>().is_err(),
            "FromStr accepted cert:{bad:?}"
        );
        let json_bad = serde_json::json!({ "kind": "cert_hash", "value": bad }).to_string();
        assert!(
            serde_json::from_str::<UserKey>(&json_bad).is_err(),
            "JSON UserKey cert_hash accepted {bad:?}"
        );
        let val_toml = serde_json::to_string(bad).expect("escaped");
        let toml_bad = format!("kind = \"cert_hash\"\nvalue = {val_toml}\n");
        assert!(
            toml::from_str::<UserKey>(&toml_bad).is_err(),
            "TOML UserKey cert_hash accepted {bad:?}"
        );
    }

    let name = UserKey::name("  Alice Bob  ").expect("valid name");
    assert!(!name.is_cert_hash());
    assert_eq!(name.as_str(), "Alice Bob");
    assert_eq!(name.to_string(), "name:Alice Bob");
    assert_eq!(
        "name:  Alice Bob  "
            .parse::<UserKey>()
            .expect("FromStr name"),
        name
    );

    let name_json = serde_json::to_string(&name).expect("json serialize name");
    assert_eq!(
        serde_json::from_str::<UserKey>(&name_json).expect("json deserialize name"),
        name
    );
    let name_toml = toml::to_string(&name).expect("toml serialize name");
    assert_eq!(
        toml::from_str::<UserKey>(&name_toml).expect("toml deserialize name"),
        name
    );

    let bad_names = ["", "   ", "bad\0name", "line\nbreak"];
    for bad in bad_names {
        assert!(
            UserKey::name(bad).is_err(),
            "UserKey::name accepted {bad:?}"
        );
        let json_bad = serde_json::json!({ "kind": "name", "value": bad }).to_string();
        assert!(
            serde_json::from_str::<UserKey>(&json_bad).is_err(),
            "JSON UserKey name accepted {bad:?}"
        );
        let val_toml = serde_json::to_string(bad).expect("escaped");
        let toml_bad = format!("kind = \"name\"\nvalue = {val_toml}\n");
        assert!(
            toml::from_str::<UserKey>(&toml_bad).is_err(),
            "TOML UserKey name accepted {bad:?}"
        );
    }

    assert!("Alice".parse::<UserKey>().is_err());
    assert!("deadbeef".parse::<UserKey>().is_err());
}

#[test]
fn user_override_key_composite_invariants_and_serde() {
    let k1 = UserOverrideKey::new(
        ServerId::parse("srv-1").expect("srv-1"),
        UserKey::cert_hash("AABB").expect("AABB"),
    );
    assert_eq!(AsRef::<ServerId>::as_ref(&k1).as_str(), "srv-1");
    assert_eq!(k1.to_string(), "srv-1:cert:aabb");
    assert_eq!(
        k1.to_string()
            .parse::<UserOverrideKey>()
            .expect("FromStr cert override"),
        k1
    );

    let k2 = UserOverrideKey::new(
        ServerId::parse("srv-2").expect("srv-2"),
        UserKey::name("Bob:1").expect("Bob:1"),
    );
    assert_eq!(k2.to_string(), "srv-2:name:Bob:1");
    assert_eq!(
        "srv-2:name:Bob:1"
            .parse::<UserOverrideKey>()
            .expect("FromStr name with colon"),
        k2
    );

    let mut btree = BTreeMap::new();
    btree.insert(k1.clone(), 1.5_f32);
    btree.insert(k2.clone(), 0.5_f32);
    assert_eq!(btree.get(&k1), Some(&1.5_f32));

    let mut hmap = HashMap::new();
    hmap.insert(k1.clone(), true);
    hmap.insert(k2.clone(), false);
    assert_eq!(hmap.get(&k2), Some(&false));

    for key in [&k1, &k2] {
        let json = serde_json::to_string(key).expect("json serialize override key");
        assert_eq!(
            serde_json::from_str::<UserOverrideKey>(&json).expect("json deserialize override key"),
            *key
        );
        let toml_text = toml::to_string(key).expect("toml serialize override key");
        assert_eq!(
            toml::from_str::<UserOverrideKey>(&toml_text).expect("toml deserialize override key"),
            *key
        );
    }

    let tampered_json_srv = r#"{"server_id":"../bad","user":{"kind":"cert_hash","value":"aabb"}}"#;
    assert!(serde_json::from_str::<UserOverrideKey>(tampered_json_srv).is_err());

    let tampered_json_hash = r#"{"server_id":"srv-1","user":{"kind":"cert_hash","value":"xyz"}}"#;
    assert!(serde_json::from_str::<UserOverrideKey>(tampered_json_hash).is_err());

    let tampered_toml_srv =
        "server_id = \"../bad\"\n\n[user]\nkind = \"name\"\nvalue = \"Alice\"\n";
    assert!(toml::from_str::<UserOverrideKey>(tampered_toml_srv).is_err());

    let tampered_toml_hash =
        "server_id = \"srv-1\"\n\n[user]\nkind = \"cert_hash\"\nvalue = \"xyz\"\n";
    assert!(toml::from_str::<UserOverrideKey>(tampered_toml_hash).is_err());

    assert!("srv-1".parse::<UserOverrideKey>().is_err());
    assert!("../bad:cert:aabb".parse::<UserOverrideKey>().is_err());
    assert!("srv-1:cert:xyz".parse::<UserOverrideKey>().is_err());
}
