use std::path::{Path, PathBuf};

use super::super::{
    IdentityFormat, IdentityImportRequest, IdentityMaterial, compute_fingerprints,
    managed_relative_path, validate_identity_relative_path,
};
use crate::error::EmumbleError;
use crate::ids::IdentityId;

#[test]
fn identity_format_serde_and_extensions() {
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
