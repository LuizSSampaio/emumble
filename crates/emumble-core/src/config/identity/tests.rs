use std::path::{Path, PathBuf};

use super::{
    ClientIdentityMeta, IdentitiesStore, IdentityFormat, IdentityImportRequest, IdentityMaterial,
    compute_fingerprints, managed_relative_path, validate_identity_relative_path,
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
    let json_decoded: IdentitiesStore = serde_json::from_str(&json_text).expect("json decode");
    assert_eq!(json_decoded, store);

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
    assert_eq!(migrated.value.schema_version(), CURRENT_SCHEMA_VERSION);

    assert!(matches!(
        IdentitiesStore::from_toml_str("schema_version = 2\n", Path::new("identities.toml")),
        Err(EmumbleError::UnsupportedSchemaVersion {
            found: 2,
            max_supported: CURRENT_SCHEMA_VERSION
        })
    ));

    let dup_toml = format!(
        "schema_version = 1\n[[identities]]\nid = \"a\"\nlabel = \"A\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"Cert.pem\"\ncreated_at_unix = 1\n[[identities]]\nid = \"b\"\nlabel = \"B\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"cert.pem\"\ncreated_at_unix = 2\n"
    );
    assert!(IdentitiesStore::from_toml_str(&dup_toml, Path::new("identities.toml")).is_err());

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
    assert_eq!(v0.schema_version(), CURRENT_SCHEMA_VERSION);
}

#[test]
fn identity_format_and_managed_relative_path() {
    assert_eq!(IdentityFormat::Pem.extension(), "pem");
    assert_eq!(IdentityFormat::Pkcs12.extension(), "p12");
    assert_eq!(
        serde_json::to_string(&IdentityFormat::Pem).expect("ser pem"),
        "\"pem\""
    );
    assert_eq!(
        serde_json::to_string(&IdentityFormat::Pkcs12).expect("ser pkcs12"),
        "\"pkcs12\""
    );
    assert_eq!(
        serde_json::from_str::<IdentityFormat>("\"pem\"").expect("de pem"),
        IdentityFormat::Pem
    );
    assert_eq!(
        serde_json::from_str::<IdentityFormat>("\"pkcs12\"").expect("de pkcs12"),
        IdentityFormat::Pkcs12
    );

    let id = IdentityId::parse("main-cert").expect("id");
    assert_eq!(
        managed_relative_path(&id, IdentityFormat::Pem),
        PathBuf::from("main-cert.pem")
    );
    assert_eq!(
        managed_relative_path(&id, IdentityFormat::Pkcs12),
        PathBuf::from("main-cert.p12")
    );
}

#[test]
fn compute_fingerprints_matches_nist_vectors_and_tuple_order() {
    let (empty_sha1, empty_sha256) = compute_fingerprints(b"");
    assert_eq!(empty_sha1, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(
        empty_sha256,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );

    let (abc_sha1, abc_sha256) = compute_fingerprints(b"abc");
    assert_eq!(abc_sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        abc_sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn validate_identity_relative_path_blocks_unix_and_windows_escapes() {
    for valid in [
        "desktop-main.pem",
        "hardware-1.p12",
        "nested/cert.pem",
        "console.pem",
        "null.pem",
        "com10.pem",
        "lpt0.p12",
    ] {
        assert_eq!(
            validate_identity_relative_path(Path::new(valid)).expect("valid path"),
            PathBuf::from(valid),
            "valid={valid:?}"
        );
    }

    let blocked = [
        "../",
        "../evil.pem",
        "/etc/passwd",
        "//server/share/cert.pem",
        "a/../../b",
        "a/../b",
        r"C:\evil.pem",
        "C:/evil.pem",
        "C:evil.pem",
        r"..\evil.pem",
        r"a\..\b.pem",
        r"\etc\passwd",
        r"\\server\share\cert.pem",
        "",
        ".",
        "./cert.pem",
        "a//b.pem",
        "dir/",
        "cert\0.pem",
        "cert\n.pem",
        "cert.pem:ads",
        ".. /evil.pem",
        ".. .",
        "id-one.pem.",
        "id-one.pem ",
        "nested /cert.pem",
        "nested./cert.pem",
        "CON",
        "con.pem",
        "PRN.p12",
        "aux",
        "NUL.foo.pem",
        "COM1",
        "com9.pem",
        "LPT1.p12",
        "lpt9",
        "dir/nul.pem",
        "dir/CON.tar.pem",
    ];

    for bad in blocked {
        assert!(
            validate_identity_relative_path(Path::new(bad)).is_err(),
            "expected rejection for {bad:?}"
        );
    }
}

#[test]
fn material_and_import_request_redact_debug_and_build_metadata() {
    assert!(matches!(
        IdentityMaterial::new(Vec::new(), None),
        Err(EmumbleError::Validation(_))
    ));

    let secret_bytes = b"BEGIN-SUPER-SECRET-PRIVATE-KEY".to_vec();
    let secret_pass = "hunter2-passphrase".to_owned();
    let material = IdentityMaterial::new(secret_bytes.clone(), Some(secret_pass.clone()))
        .expect("valid material");
    assert_eq!(material.as_bytes(), secret_bytes.as_slice());
    assert_eq!(material.len(), secret_bytes.len());
    assert!(!material.is_empty());
    assert_eq!(material.passphrase(), Some(secret_pass.as_str()));
    assert!(material.has_passphrase());

    let req = IdentityImportRequest {
        id: IdentityId::parse("desktop-1").expect("id"),
        label: "  Desktop Identity  ".to_owned(),
        common_name: Some("alice".to_owned()),
        format: IdentityFormat::Pkcs12,
        material: material.clone(),
        created_at_unix: 1_700_000_000,
    };

    for rendered in [format!("{material:?}"), format!("{req:?}")] {
        assert!(!rendered.contains("SUPER-SECRET-PRIVATE-KEY"));
        assert!(!rendered.contains("hunter2-passphrase"));
        assert!(rendered.contains("[REDACTED]"));
    }

    let meta = req.to_metadata().expect("to_metadata");
    let (exp_sha1, exp_sha256) = compute_fingerprints(&secret_bytes);
    assert_eq!(meta.label, "Desktop Identity");
    assert_eq!(meta.common_name.as_deref(), Some("alice"));
    assert_eq!(meta.sha1_hex, exp_sha1);
    assert_eq!(meta.sha256_hex, exp_sha256);
    assert_eq!(meta.format, IdentityFormat::Pkcs12);
    assert_eq!(meta.relative_path, PathBuf::from("desktop-1.p12"));
    assert_eq!(meta.created_at_unix, 1_700_000_000);
    assert!(meta.has_passphrase);

    let no_pass = IdentityMaterial::new(b"cert".to_vec(), None).expect("no pass");
    assert!(!no_pass.has_passphrase());
    assert_eq!(no_pass.passphrase(), None);
    assert_eq!(no_pass.into_bytes(), b"cert".to_vec());
}
