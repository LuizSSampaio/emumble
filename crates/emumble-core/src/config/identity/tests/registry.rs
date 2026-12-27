use std::path::{Path, PathBuf};

use super::super::{
    ClientIdentityMeta, IdentitiesFile, IdentitiesStore, IdentityFormat, compute_fingerprints,
};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;
use crate::ids::IdentityId;

#[test]
fn identities_store_serde_duplicates_crud_and_resolve_path() {
    let mut store = IdentitiesStore::new();
    let id1 = IdentityId::parse("id-one").expect("id1");
    let id2 = IdentityId::parse("id-two").expect("id2");
    let (sha1, sha256) = compute_fingerprints(b"key-one");

    let meta1 = ClientIdentityMeta {
        id: id1.clone(),
        label: "Primary".to_owned(),
        common_name: Some("CN=Alice".to_owned()),
        sha1_hex: sha1.to_ascii_uppercase(),
        sha256_hex: sha256.to_ascii_uppercase(),
        format: IdentityFormat::Pem,
        relative_path: PathBuf::from("id-one.pem"),
        created_at_unix: 100,
        has_passphrase: false,
    };
    store.add(meta1).expect("add normalized meta1");
    assert_eq!(store.get(&id1).expect("get id1").sha1_hex, sha1);
    assert_eq!(store.get(&id1).expect("get id1").sha256_hex, sha256);

    // Duplicate id rejected.
    let dup_id = ClientIdentityMeta {
        id: id1.clone(),
        label: "Dup".to_owned(),
        common_name: None,
        sha1_hex: sha1.clone(),
        sha256_hex: sha256.clone(),
        format: IdentityFormat::Pkcs12,
        relative_path: PathBuf::from("different.p12"),
        created_at_unix: 101,
        has_passphrase: false,
    };
    assert!(matches!(
        store.add(dup_id),
        Err(EmumbleError::Validation(_))
    ));

    // Case-insensitive duplicate relative_path rejected.
    let dup_path = ClientIdentityMeta {
        id: id2.clone(),
        label: "Collision".to_owned(),
        common_name: None,
        sha1_hex: sha1.clone(),
        sha256_hex: sha256.clone(),
        format: IdentityFormat::Pem,
        relative_path: PathBuf::from("ID-ONE.PEM"),
        created_at_unix: 102,
        has_passphrase: false,
    };
    assert!(matches!(
        store.add(dup_path),
        Err(EmumbleError::Validation(_))
    ));
    assert_eq!(store.len(), 1);

    let meta2 = ClientIdentityMeta {
        id: id2.clone(),
        label: "Backup".to_owned(),
        common_name: None,
        sha1_hex: sha1.clone(),
        sha256_hex: sha256.clone(),
        format: IdentityFormat::Pkcs12,
        relative_path: PathBuf::from("id-two.p12"),
        created_at_unix: 103,
        has_passphrase: true,
    };
    store.add(meta2).expect("add meta2");

    // TOML & JSON round-trip and ordering.
    let toml_text = store
        .to_toml_string(Path::new("identities.toml"))
        .expect("serialize identities");
    let ver_idx = toml_text
        .find("schema_version = 1")
        .expect("schema_version");
    let id_idx = toml_text.find("[[identities]]").expect("identities table");
    assert!(ver_idx < id_idx, "toml_text=\n{toml_text}");

    let loaded = IdentitiesStore::from_toml_str(&toml_text, Path::new("identities.toml"))
        .expect("deserialize identities");
    assert!(!loaded.migrated);
    assert_eq!(loaded.value, store);

    let json_text = serde_json::to_string(&store).expect("json serialize");
    let json_decoded: IdentitiesFile = serde_json::from_str(&json_text).expect("json decode");
    assert_eq!(json_decoded, store);

    // Empty round-trip & v0 migration & future version rejection.
    let empty = IdentitiesStore::new();
    let empty_toml = empty
        .to_toml_string(Path::new("identities.toml"))
        .expect("empty toml");
    let empty_loaded = IdentitiesStore::from_toml_str(&empty_toml, Path::new("identities.toml"))
        .expect("empty load");
    assert!(empty_loaded.value.is_empty());

    let v0 = format!(
        "[[identities]]\nid = \"old-id\"\nlabel = \"Old\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"old-id.pem\"\ncreated_at_unix = 1\nextra_future = true\n"
    );
    let migrated =
        IdentitiesStore::from_toml_str(&v0, Path::new("identities.toml")).expect("v0 migrates");
    assert!(migrated.migrated);
    assert_eq!(migrated.source_version, 0);
    assert_eq!(migrated.value.schema_version, CURRENT_SCHEMA_VERSION);

    assert!(matches!(
        IdentitiesStore::from_toml_str("schema_version = 2\n", Path::new("identities.toml")),
        Err(EmumbleError::UnsupportedSchemaVersion {
            found: 2,
            max_supported: CURRENT_SCHEMA_VERSION
        })
    ));

    // Duplicate id and case-insensitive path rejected on deserialization too.
    let dup_toml = format!(
        "schema_version = 1\n[[identities]]\nid = \"a\"\nlabel = \"A\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"Cert.pem\"\ncreated_at_unix = 1\n[[identities]]\nid = \"b\"\nlabel = \"B\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"cert.pem\"\ncreated_at_unix = 2\n"
    );
    assert!(IdentitiesStore::from_toml_str(&dup_toml, Path::new("identities.toml")).is_err());

    // update_label, resolve_path, and remove.
    store
        .update_label(&id1, "  Renamed  ")
        .expect("update_label");
    assert_eq!(store.get(&id1).expect("id1").label, "Renamed");
    assert!(store.update_label(&id1, "   ").is_err());
    assert!(store.update_label(&id1, "bad\nlabel").is_err());
    let missing = IdentityId::parse("missing").expect("missing");
    assert!(matches!(
        store.update_label(&missing, "X"),
        Err(EmumbleError::NotFound(_))
    ));

    let certs_dir = Path::new("/tmp/emumble-certs");
    assert_eq!(
        store.resolve_path(certs_dir, &id1).expect("resolve_path"),
        certs_dir.join("id-one.pem")
    );
    assert!(matches!(
        store.resolve_path(certs_dir, &missing),
        Err(EmumbleError::NotFound(_))
    ));

    // Mutating relative_path directly to an escape is caught by validate() and resolve_path().
    store.identities[0].relative_path = PathBuf::from("../escape.pem");
    assert!(store.validate().is_err());
    assert!(store.resolve_path(certs_dir, &id1).is_err());

    let removed = store.remove(&id1).expect("remove id1");
    assert_eq!(removed.id, id1);
    assert_eq!(store.list().len(), 1);
    assert!(store.remove(&id1).is_none());
}

#[test]
fn identities_store_json_rejects_explicit_null_schema_version() {
    assert!(serde_json::from_str::<IdentitiesStore>(r#"{"schema_version":null}"#).is_err());
    assert!(serde_json::from_str::<IdentitiesStore>(r#"{"schema_version":2}"#).is_err());

    let v0 = serde_json::from_str::<IdentitiesStore>(r#"{"schema_version":0}"#)
        .expect("explicit v0 JSON should migrate");
    assert_eq!(v0.schema_version, CURRENT_SCHEMA_VERSION);
}
