use std::path::Path;

use super::*;
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;
use crate::ids::{ServerId, UserKey, UserOverrideKey};

#[test]
fn override_validation_clamping_and_defaults() {
    let def = UserLocalOverride::default();
    assert_eq!(def.volume, 1.0);
    assert!(!def.muted);
    assert!(def.is_default());
    assert_eq!(def.as_tuple(), (1.0, false));

    assert!(UserLocalOverride::new(0.0, true).is_ok());
    assert!(UserLocalOverride::new(2.0, false).is_ok());

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 2.01] {
        assert!(UserLocalOverride::new(bad, false).is_err());
    }
    assert!(UserLocalOverride::new_clamped(f32::NAN, false).is_err());
    assert!(UserLocalOverride::new_clamped(f32::INFINITY, false).is_err());
    assert_eq!(
        UserLocalOverride::new_clamped(-1.0, true)
            .expect("clamp low")
            .as_tuple(),
        (0.0, true)
    );
    assert_eq!(
        UserLocalOverride::new_clamped(4.5, false)
            .expect("clamp high")
            .as_tuple(),
        (2.0, false)
    );

    let partial: UserLocalOverride = toml::from_str("muted = true\n").expect("partial");
    assert_eq!(partial.as_tuple(), (1.0, true));

    assert!(toml::from_str::<UserLocalOverride>("volume = nan\n").is_err());
    assert!(toml::from_str::<UserLocalOverride>("volume = inf\n").is_err());
    assert!(toml::from_str::<UserLocalOverride>("volume = 3.0\n").is_err());
}

#[test]
fn store_crud_canonicalization_roundtrip_duplicates_and_migration() {
    let mut store = UserOverridesStore::new();
    assert!(store.is_empty());

    let srv = ServerId::parse("srv-1").expect("srv");
    let k_cert = UserOverrideKey::new(srv.clone(), UserKey::cert_hash("AABBCCDD").expect("h"));
    let k_cert_raw = UserOverrideKey {
        server_id: srv.clone(),
        user: UserKey::CertHash("aabbccdd".to_owned()),
    };
    let k_name = UserOverrideKey::new(srv.clone(), UserKey::name("Alice:Mod").expect("name key"));
    let k_name_raw = UserOverrideKey {
        server_id: srv,
        user: UserKey::Name("  Alice:Mod  ".to_owned()),
    };

    assert_eq!(store.effective(&k_cert), (1.0, false));
    assert_eq!(store.get(&k_cert), None);

    store
        .set_values(k_cert_raw, 1.5, true)
        .expect("set cert override");
    assert_eq!(store.len(), 1);
    assert_eq!(store.effective(&k_cert), (1.5, true));

    store
        .set(k_name_raw, UserLocalOverride::new(0.25, false).expect("ok"))
        .expect("set name override");
    assert_eq!(store.effective(&k_name), (0.25, false));

    // Reject NaN without mutating existing entry.
    assert!(store.set_values(k_cert.clone(), f32::NAN, false).is_err());
    assert_eq!(store.effective(&k_cert), (1.5, true));

    // TOML round-trip preserves schema_version ordering and values.
    let toml_text = store
        .to_toml_string(Path::new("user_overrides.toml"))
        .expect("serialize");
    let ver_idx = toml_text
        .find("schema_version = 1")
        .expect("schema_version");
    let entry_idx = toml_text.find("[entries.").expect("entries");
    assert!(ver_idx < entry_idx, "toml_text=\n{toml_text}");

    let decoded = UserOverridesStore::from_toml_str(&toml_text, Path::new("user_overrides.toml"))
        .expect("roundtrip");
    assert!(!decoded.migrated);
    assert_eq!(decoded.value, store);

    // JSON round-trip.
    let json_text = serde_json::to_string(&store).expect("json ser");
    let decoded_json: UserOverridesStore = serde_json::from_str(&json_text).expect("json de");
    assert_eq!(decoded_json, store);

    // Exact and normalized duplicates rejected.
    let dup_toml = "schema_version = 1\n[entries.\"srv-1:cert:AABB\"]\nvolume = 1.0\n[entries.\"srv-1:cert:aabb\"]\nvolume = 0.5\n";
    assert!(UserOverridesStore::from_toml_str(dup_toml, Path::new("user_overrides.toml")).is_err());
    let dup_name_toml = "schema_version = 1\n[entries.\"srv-1:name: Alice \"]\nvolume = 1.0\n[entries.\"srv-1:name:Alice\"]\nvolume = 0.5\n";
    assert!(
        UserOverridesStore::from_toml_str(dup_name_toml, Path::new("user_overrides.toml")).is_err()
    );
    let dup_json_exact = r#"{"schema_version":1,"entries":{"srv-1:cert:aabb":{"volume":1.0},"srv-1:cert:aabb":{"volume":0.5}}}"#;
    assert!(serde_json::from_str::<UserOverridesStore>(dup_json_exact).is_err());

    // Explicit null schema_version rejected in direct JSON.
    assert!(serde_json::from_str::<UserOverridesStore>(r#"{"schema_version":null}"#).is_err());

    // v0 migration + future version error.
    let v0 = "[entries.\"srv-1:name:Bob\"]\nvolume = 0.5\nmuted = true\nextra = 1\n";
    let migrated = UserOverridesStore::from_toml_str(v0, Path::new("user_overrides.toml"))
        .expect("v0 migrates");
    assert!(migrated.migrated);
    assert_eq!(migrated.source_version, 0);
    assert_eq!(migrated.value.schema_version(), CURRENT_SCHEMA_VERSION);

    assert!(matches!(
        UserOverridesStore::from_toml_str("schema_version = 2\n", Path::new("user_overrides.toml")),
        Err(EmumbleError::UnsupportedSchemaVersion {
            found: 2,
            max_supported: CURRENT_SCHEMA_VERSION
        })
    ));

    // Reset restores effective default.
    let removed = store.reset(&k_cert).expect("reset");
    assert_eq!(removed.as_tuple(), (1.5, true));
    assert_eq!(store.get(&k_cert), None);
    assert_eq!(store.effective(&k_cert), (1.0, false));
    assert!(store.remove(&k_cert).is_none());
}
