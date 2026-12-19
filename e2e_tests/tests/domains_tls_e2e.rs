mod support_app;

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use rustls::crypto::CryptoProvider;
use rustls::{ClientConfig, RootCertStore};

#[test]
fn e2e_t1_f03_04_domain_stubs_non_panicking() {
    let mumble_res = support_app::exercise_mumble_stub();
    let audio_res = support_app::exercise_audio_stub();
    let media_res = support_app::exercise_media_stub();
    let vdo_res = support_app::exercise_vdo_stub();

    match mumble_res {
        Ok(()) | Err(EmumbleError::Protocol(_)) => {}
        Err(other) => panic!("unexpected mumble stub error variant: {other:?}"),
    }
    match audio_res {
        Ok(()) | Err(EmumbleError::Audio(_)) => {}
        Err(other) => panic!("unexpected audio stub error variant: {other:?}"),
    }
    match media_res {
        Ok(()) | Err(EmumbleError::Media(_)) => {}
        Err(other) => panic!("unexpected media stub error variant: {other:?}"),
    }
    match vdo_res {
        Ok(()) | Err(EmumbleError::Vdo(_)) => {}
        Err(other) => panic!("unexpected vdo stub error variant: {other:?}"),
    }
}

#[test]
fn e2e_t1_f07_05_aws_lc_rs_provider_linux() {
    let provider = support_app::mumble_aws_lc_rs_provider();
    assert!(
        !provider.cipher_suites.is_empty(),
        "aws-lc-rs CryptoProvider must advertise TLS cipher suites"
    );
    assert!(
        !provider.kx_groups.is_empty(),
        "aws-lc-rs CryptoProvider must advertise key exchange groups"
    );

    let mut random_bytes = [0u8; 32];
    provider
        .secure_random
        .fill(&mut random_bytes)
        .expect("aws-lc-rs secure_random must generate entropy on Linux");
    assert_ne!(
        random_bytes, [0u8; 32],
        "CSPRNG output must not remain all zeroes"
    );

    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("default TLS 1.2 + 1.3 versions must be compatible with aws-lc-rs")
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth();
    assert!(
        !config.crypto_provider().cipher_suites.is_empty(),
        "built ClientConfig must retain aws-lc-rs cipher suites"
    );

    support_app::install_mumble_tls_provider_idempotent()
        .expect("installing emumble-mumble aws-lc-rs TLS provider must succeed on Linux");
    assert!(
        CryptoProvider::get_default().is_some(),
        "process default CryptoProvider must be installed after provider init"
    );
}

#[test]
fn e2e_t2_f03_03_mumble_tls_decoupled_from_core() {
    let core_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-core"));
    let core_deps = support_app::direct_dependency_names(&core_manifest);
    for forbidden in ["rustls", "tokio-rustls", "aws-lc-rs", "ring", "rune"] {
        assert!(
            !core_deps
                .iter()
                .any(|d| d == forbidden || d.starts_with("rune-")),
            "emumble-core must remain decoupled from {forbidden}, found deps: {core_deps:?}"
        );
    }

    let mumble_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-mumble"));
    let mumble_deps = support_app::direct_dependency_names(&mumble_manifest);
    assert!(
        mumble_deps.iter().any(|d| d == "emumble-core"),
        "emumble-mumble must depend on emumble-core"
    );
    for forbidden in [
        "ring",
        "rune",
        "emumble-audio",
        "emumble-media",
        "emumble-vdo",
        "emumble-app",
    ] {
        assert!(
            !mumble_deps
                .iter()
                .any(|d| d == forbidden || d.starts_with("rune-")),
            "emumble-mumble must remain decoupled from {forbidden}, found deps: {mumble_deps:?}"
        );
    }

    let active_pkgs = support_app::active_workspace_dependency_names();
    assert!(
        !active_pkgs.iter().any(|name| name == "ring"),
        "workspace active dependency graph must not depend on ring across any target"
    );

    let provider = support_app::mumble_aws_lc_rs_provider();
    assert!(!provider.cipher_suites.is_empty());
}

#[test]
fn e2e_t2_f03_05_domain_traits_send_sync_concurrent() {
    let results = support_app::exercise_all_domain_stubs_concurrent(8);
    assert_eq!(results.len(), 32);
    for res in results {
        match res {
            Ok(())
            | Err(EmumbleError::Protocol(_))
            | Err(EmumbleError::Audio(_))
            | Err(EmumbleError::Media(_))
            | Err(EmumbleError::Vdo(_)) => {}
            Err(other) => panic!("unexpected concurrent domain stub error: {other:?}"),
        }
    }
}

#[test]
fn e2e_t2_f07_03_aws_lc_rs_provider_idempotent() {
    let p1 = support_app::mumble_aws_lc_rs_provider();
    let p2 = support_app::mumble_aws_lc_rs_provider();
    assert_eq!(p1.cipher_suites.len(), p2.cipher_suites.len());

    support_app::install_mumble_tls_provider_idempotent()
        .expect("first idempotent TLS provider install must succeed");
    support_app::install_mumble_tls_provider_idempotent()
        .expect("second idempotent TLS provider install must not panic or error");

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                support_app::install_mumble_tls_provider_idempotent()
                    .expect("concurrent idempotent TLS provider install must succeed");
            });
        }
    });

    assert!(CryptoProvider::get_default().is_some());
}
