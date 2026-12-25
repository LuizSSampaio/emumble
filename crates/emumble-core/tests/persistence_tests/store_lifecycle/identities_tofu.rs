#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;

use emumble_core::config::{
    ClientIdentityMeta, IdentityFormat, IdentityImportRequest, IdentityMaterial, TofuLookup,
    TrustedServerCert, compute_fingerprints, normalize_sha1_hex, normalize_sha256_hex,
};
use emumble_core::{ConfigStore, IdentityId, ServerEndpointKey};

#[cfg(unix)]
use crate::helpers::unix_mode;
use crate::helpers::{SHA1_A, SHA256_A, SHA256_B, colon_upper};

pub(super) fn exercise_tofu_and_identities(
    store: &mut ConfigStore,
    #[cfg(unix)] outside_dir: &Path,
) -> (IdentityId, IdentityId, Vec<u8>, PathBuf) {
    // F13: TOFU normalization, boundary NBSP rejection, mismatch non-overwrite, replace.
    assert!(normalize_sha256_hex(&format!("\u{00A0}{SHA256_A}")).is_err());
    assert!(normalize_sha256_hex(&format!("{SHA256_A}\u{00A0}")).is_err());
    assert!(normalize_sha1_hex(&format!("\u{00A0}{SHA1_A}")).is_err());

    let ep = ServerEndpointKey::new("Voice.Example.ORG", 64738).expect("ep");
    assert_eq!(
        store.verify_trusted_cert(&ep, SHA256_A).expect("unknown"),
        TofuLookup::Unknown
    );
    let cert_a = TrustedServerCert::new(
        &colon_upper(SHA256_A),
        Some(SHA1_A),
        Some("CN=voice.example.org".to_owned()),
        Some("CN=Self".to_owned()),
        Some("2026-01-01T00:00:00Z".to_owned()),
        Some("2027-01-01T00:00:00Z".to_owned()),
        1_700_000_000,
    )
    .expect("cert a");
    store
        .trust_server_cert(ep.clone(), cert_a.clone())
        .expect("trust a");

    // Verify matching advances last_seen_unix while preserving first_seen_unix.
    match store
        .verify_trusted_cert(&ep, &colon_upper(SHA256_A))
        .expect("matched")
    {
        TofuLookup::Matched(updated) => {
            assert_eq!(updated.first_seen_unix, 1_700_000_000);
            assert!(updated.last_seen_unix >= 1_700_000_000);
        }
        other => panic!("expected Matched, got {other:?}"),
    }

    // Mismatch never auto-overwrites.
    let cert_b =
        TrustedServerCert::new(SHA256_B, None, None, None, None, None, 1_800_000_000).expect("b");
    assert!(matches!(
        store.verify_trusted_cert(&ep, SHA256_B).expect("mismatch"),
        TofuLookup::Mismatch { ref actual_sha256, .. } if actual_sha256 == SHA256_B
    ));
    assert!(store.trust_server_cert(ep.clone(), cert_b.clone()).is_err());
    assert_eq!(
        store.trusted_cert(&ep).expect("still a").sha256_hex,
        SHA256_A
    );

    // Explicit replace updates trusted cert.
    let old = store
        .replace_trusted_cert(ep.clone(), cert_b)
        .expect("replace")
        .expect("old present");
    assert_eq!(old.sha256_hex, SHA256_A);
    assert_eq!(store.trusted_cert(&ep).expect("now b").sha256_hex, SHA256_B);

    // F14: Managed identities import, 0o600/0o700 perms, traversal/reserved rejection, remove.
    let pem_bytes = b"-----BEGIN PRIVATE KEY-----\nTEST-KEY\n-----END PRIVATE KEY-----\n".to_vec();
    let p12_bytes = b"PKCS12-SECRET-BYTES".to_vec();
    let id_pem = IdentityId::parse("main-pem").expect("id pem");
    let id_p12 = IdentityId::parse("backup-p12").expect("id p12");

    let req_pem = IdentityImportRequest {
        id: id_pem.clone(),
        label: "Main PEM".to_owned(),
        common_name: Some("alice".to_owned()),
        format: IdentityFormat::Pem,
        material: IdentityMaterial::new(pem_bytes.clone(), Some("key-pass".to_owned()))
            .expect("mat"),
        created_at_unix: 1_700_000_123,
    };
    let req_debug = format!("{req_pem:?}");
    assert!(!req_debug.contains("TEST-KEY"));
    assert!(!req_debug.contains("key-pass"));
    assert!(req_debug.contains("[REDACTED]"));

    let meta_pem = store.import_identity(req_pem).expect("import pem");
    let (exp_sha1, exp_sha256) = compute_fingerprints(&pem_bytes);
    assert_eq!(meta_pem.sha1_hex, exp_sha1);
    assert_eq!(meta_pem.sha256_hex, exp_sha256);
    assert!(meta_pem.has_passphrase);

    let pem_path = store.identity_path(&id_pem).expect("pem path");
    assert_eq!(
        store.read_identity_bytes(&id_pem).expect("read pem"),
        pem_bytes
    );
    #[cfg(unix)]
    {
        assert_eq!(unix_mode(&store.paths().certs_dir), 0o700);
        assert_eq!(unix_mode(&pem_path), 0o600);
    }

    let req_p12 = IdentityImportRequest {
        id: id_p12.clone(),
        label: "Backup P12".to_owned(),
        common_name: None,
        format: IdentityFormat::Pkcs12,
        material: IdentityMaterial::new(p12_bytes.clone(), None).expect("mat"),
        created_at_unix: 1_700_000_124,
    };
    store.import_identity(req_p12).expect("import p12");
    store
        .rename_identity(&id_p12, "Renamed P12")
        .expect("rename");

    // Reserved Windows device name rejected before writing anything to certs_dir.
    let reserved_req = IdentityImportRequest {
        id: IdentityId::parse("CON").expect("id"),
        label: "Reserved".to_owned(),
        common_name: None,
        format: IdentityFormat::Pem,
        material: IdentityMaterial::new(b"x".to_vec(), None).expect("mat"),
        created_at_unix: 1,
    };
    assert!(store.import_identity(reserved_req).is_err());

    // Traversal metadata rejected on registration.
    let escape_meta = ClientIdentityMeta {
        id: IdentityId::parse("escape").expect("escape"),
        label: "Escape".to_owned(),
        common_name: None,
        sha1_hex: exp_sha1.clone(),
        sha256_hex: exp_sha256.clone(),
        format: IdentityFormat::Pem,
        relative_path: PathBuf::from("../escape.pem"),
        created_at_unix: 1,
        has_passphrase: false,
    };
    assert!(store.register_identity(escape_meta).is_err());

    // Symlink inside certs_dir rejected on read and import.
    #[cfg(unix)]
    {
        let outside = outside_dir.join("outside.pem");
        fs::write(&outside, b"outside-secret").expect("write outside");
        let symlink_id = IdentityId::parse("sym-id").expect("sym id");
        let symlink_path = store.paths().certs_dir.join("sym-id.pem");
        std::os::unix::fs::symlink(&outside, &symlink_path).expect("symlink");
        let sym_req = IdentityImportRequest {
            id: symlink_id.clone(),
            label: "Symlink".to_owned(),
            common_name: None,
            format: IdentityFormat::Pem,
            material: IdentityMaterial::new(b"abc".to_vec(), None).expect("mat"),
            created_at_unix: 1,
        };
        assert!(store.import_identity(sym_req).is_err());
        fs::remove_file(&symlink_path).expect("cleanup symlink");
    }

    (id_pem, id_p12, p12_bytes, pem_path)
}
