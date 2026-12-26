use std::sync::Arc;

use emumble_core::ids::IdentityId;
use rustls::{ClientConfig, RootCertStore};
use sha2::Digest;
use tempfile::TempDir;

use crate::support_app;

#[test]
fn e2e_t3_06_tracing_redacts_server_bookmark_secrets() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let secret_pw = "BookmarkPw_T306!";
    let secret_tok_a = "AccessTok_T306_Alpha";
    let secret_tok_b = "AccessTok_T306_Beta";

    let bookmark = support_app::new_bookmark(
        "Redaction Guild",
        "voice.redacted.example",
        64738,
        "bob",
        Some(secret_pw),
        vec![secret_tok_a.to_string(), secret_tok_b.to_string()],
        None,
    );
    support_app::store_add_bookmark(&mut store, bookmark).expect("save bookmark");
    drop(store);

    let reloaded_store = support_app::open_store(paths).expect("reopen store");
    let loaded = support_app::store_bookmarks(&reloaded_store);
    assert_eq!(loaded.len(), 1);

    let dbg = format!("{:?}", loaded[0]);
    assert!(!dbg.contains(secret_pw));
    assert!(!dbg.contains(secret_tok_a));
    assert!(!dbg.contains(secret_tok_b));

    let ((), logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(bookmark = ?loaded[0], "loaded persisted bookmark");
    });
    assert!(logs.contains("Redaction Guild"));
    assert!(logs.contains("voice.redacted.example"));
    assert!(!logs.contains(secret_pw));
    assert!(!logs.contains(secret_tok_a));
    assert!(!logs.contains(secret_tok_b));
}

#[test]
fn e2e_t3_07_tracing_logs_identity_hashes_without_key_secrets() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let id = IdentityId::parse("team_cert_t307").expect("valid IdentityId");
    let secret_key_marker = "SecretKeyBody_T307_PrivateMaterial";
    let pem_bytes = format!(
        "-----BEGIN CERTIFICATE-----\nMIIB_PUBLIC_CERT\n-----END CERTIFICATE-----\n\
         -----BEGIN PRIVATE KEY-----\n{secret_key_marker}\n-----END PRIVATE KEY-----\n"
    )
    .into_bytes();

    let sha1: String = sha1::Sha1::digest(&pem_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sha256: String = sha2::Sha256::digest(&pem_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let meta = support_app::store_create_managed_identity(
        &mut store,
        id,
        "Team Identity",
        "pem",
        &pem_bytes,
    )
    .expect("create managed identity");
    drop(store);

    let reloaded = support_app::open_store(paths).expect("reopen store");
    let metas = support_app::store_list_identities(&reloaded);
    assert_eq!(metas.len(), 1);

    let meta_dbg = format!("{:?}", metas[0]);
    assert!(!meta_dbg.contains(secret_key_marker));
    assert!(
        meta_dbg.to_ascii_lowercase().contains(&sha1)
            || meta_dbg.to_ascii_lowercase().contains(&sha256)
    );

    let ((), logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(identity = ?meta, reloaded_list = ?metas, "client identity active");
    });
    let lower_logs = logs.to_ascii_lowercase();
    assert!(
        lower_logs.contains(&sha1) || lower_logs.contains(&sha256),
        "tracing output should include identity fingerprint hashes: {logs}"
    );
    assert!(
        !logs.contains(secret_key_marker),
        "tracing output must never expose private key material"
    );
}

#[test]
fn e2e_t3_10_mumble_aws_lc_rs_isolated_from_siblings() {
    let provider = support_app::mumble_aws_lc_rs_provider();
    let cfg = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs supports TLS 1.2 & 1.3")
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth();
    assert!(!cfg.crypto_provider().cipher_suites.is_empty());

    let mumble_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-mumble"));
    let mumble_deps = support_app::direct_dependency_names(&mumble_manifest);
    assert!(mumble_deps.iter().any(|d| d == "rustls"));
    assert!(mumble_deps.iter().any(|d| d == "tokio-rustls"));
    assert!(!mumble_deps.iter().any(|d| d == "ring"));
    assert!(!mumble_deps.iter().any(|d| d == "emumble-vdo"));

    let vdo_cfg = emumble_vdo::protocol::build_rustls_client_config()
        .expect("emumble-vdo builds rustls ClientConfig via aws-lc-rs");
    assert!(!vdo_cfg.crypto_provider().cipher_suites.is_empty());

    let vdo_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-vdo"));
    let vdo_deps = support_app::direct_dependency_names(&vdo_manifest);
    for required in ["rustls", "tokio-rustls", "aws-lc-rs"] {
        assert!(
            vdo_deps.iter().any(|d| d == required),
            "emumble-vdo must depend on {required}, found: {vdo_deps:?}"
        );
    }
    for forbidden in ["ring", "emumble-mumble"] {
        assert!(
            !vdo_deps.iter().any(|d| d == forbidden),
            "emumble-vdo must remain decoupled from {forbidden}, found: {vdo_deps:?}"
        );
    }

    for isolated_crate in ["emumble-core", "emumble-audio", "emumble-media"] {
        let manifest =
            support_app::parse_toml_file(&support_app::crate_manifest_path(isolated_crate));
        let deps = support_app::direct_dependency_names(&manifest);
        for forbidden in [
            "rustls",
            "tokio-rustls",
            "aws-lc-rs",
            "ring",
            "emumble-mumble",
            "emumble-vdo",
        ] {
            assert!(
                !deps.iter().any(|d| d == forbidden),
                "{isolated_crate} must remain decoupled from {forbidden}, found: {deps:?}"
            );
        }
    }

    let active_pkgs = support_app::active_workspace_dependency_names();
    assert!(active_pkgs.iter().any(|p| p == "aws-lc-rs"));
    assert!(
        !active_pkgs.iter().any(|p| p == "ring"),
        "workspace active dependency graph must not depend on ring across any target"
    );
}
