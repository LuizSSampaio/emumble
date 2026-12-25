use std::collections::{BTreeMap, HashMap};

use super::super::{ServerId, UserKey, UserOverrideKey};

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

    // Tampered JSON & TOML rejection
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
