use std::sync::{Arc, Mutex};

use emumble_app::bridge::{BridgeConfig, BridgeHandle, LiveBackendHandler, UiBridge};
use emumble_app::logging::{REDACTED, build_env_filter, build_subscriber};
use emumble_app::services::{ConfigClientIdentityProvider, LiveServices, init_tls_provider};
use emumble_app::state::AppState;
use emumble_core::{
    BackendCommand, ClientCertAlgorithmDto, ConfigStore, IdentityFormatDto, IdentityId, NoticeLevel,
};
use emumble_mumble::{ClientIdentityProvider, LiveMumbleConfig, load_identity_for_tls};

use crate::helpers::{
    CountingWaker, SharedBuffer, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until,
};

fn start_live_bridge(
    store: &Arc<Mutex<ConfigStore>>,
) -> (UiBridge, BridgeHandle, ConfigClientIdentityProvider) {
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store(
        Arc::clone(store),
        waker.clone(),
        LiveMumbleConfig::default(),
    )
    .expect("build LiveServices");
    let provider = ConfigClientIdentityProvider::with_passphrase_cache(
        Arc::clone(store),
        services.passphrases.clone(),
    );
    let bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    (bridge, handle, provider)
}

#[test]
fn live_bridge_client_identity_crud_resolves_hashes_and_redacts_secrets() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-live-ident");
    let store = Arc::new(Mutex::new(
        ConfigStore::open(isolated_paths(temp.path())).expect("open config store"),
    ));
    let (mut bridge, handle, provider) = start_live_bridge(&store);
    let unknown = IdentityId::parse("missing-id").expect("valid id");
    assert!(provider.resolve_identity(&unknown).unwrap().is_none());

    let mut ui = AppState::default();
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        handle.drain_events(&mut ui) && ui.backend_ready
    }));

    let secret_pass = "super-secret-pkcs12-pass";
    let (filter, _) = build_env_filter(Some("debug"));
    let buf = SharedBuffer::default();
    let subscriber = build_subscriber(filter, buf.clone(), false, None);

    tracing::subscriber::with_default(subscriber, || {
        handle
            .send_command(BackendCommand::GenerateClientIdentity {
                label: "Desktop".to_owned(),
                common_name: "alice".to_owned(),
                algorithm: ClientCertAlgorithmDto::EcdsaP256,
                passphrase: None,
            })
            .expect("send generate identity");
        assert!(wait_until(TEST_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            !ui.client_identities.is_empty()
        }));

        let generated = ui.client_identities[0].clone();
        assert_eq!(generated.label, "Desktop");
        assert_eq!(generated.sha1_hex.len(), 40);
        assert_eq!(generated.sha256_hex.len(), 64);
        assert_eq!(
            provider
                .resolve_identity(&generated.id)
                .unwrap()
                .unwrap()
                .leaf_sha256_hex,
            generated.sha256_hex
        );

        handle
            .send_command(BackendCommand::ExportClientIdentity {
                id: generated.id.clone(),
                format: IdentityFormatDto::Pkcs12,
                passphrase: Some(secret_pass.to_owned()),
            })
            .expect("send export identity");
        assert!(wait_until(TEST_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.last_exported_identity.is_some()
        }));

        let (exp_id, exp_fmt, exp_bytes) =
            ui.last_exported_identity.as_ref().expect("exported bytes");
        assert_eq!(exp_id, &generated.id);
        let parsed = load_identity_for_tls(exp_bytes, (*exp_fmt).into(), Some(secret_pass))
            .expect("exported PKCS#12 loads with passphrase");
        assert_eq!(parsed.leaf_sha256_hex, generated.sha256_hex);

        let state_dbg = format!("{ui:?}");
        assert!(state_dbg.contains(REDACTED) && !state_dbg.contains(secret_pass));

        handle
            .send_command(BackendCommand::ImportClientIdentity {
                label: "Imported".to_owned(),
                format: IdentityFormatDto::Pkcs12,
                bytes: exp_bytes.clone(),
                passphrase: Some(secret_pass.to_owned()),
            })
            .expect("send import identity");
        assert!(wait_until(TEST_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.client_identities.len() == 2
        }));
        let imported = &ui.client_identities[1];
        assert_eq!(imported.sha256_hex, generated.sha256_hex);
        assert_eq!(
            provider
                .resolve_identity(&imported.id)
                .unwrap()
                .unwrap()
                .leaf_sha256_hex,
            generated.sha256_hex
        );
    });

    assert!(!buf.contents().contains(secret_pass));
    bridge.shutdown();
}

#[test]
fn passphrase_protected_pkcs12_resolve_reexport_and_unlock() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-live-p12-pass");
    let paths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(ConfigStore::open(paths.clone()).expect("open")));
    let (mut bridge, handle, provider) = start_live_bridge(&store);
    let mut ui = AppState::default();
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        handle.drain_events(&mut ui) && ui.backend_ready
    }));

    let pass_a = "initial-pkcs12-secret";
    let pass_b = "reexported-pkcs12-secret";
    let unlock_dbg = format!(
        "{:?}",
        BackendCommand::UnlockClientIdentity {
            id: IdentityId::parse("sample").expect("id"),
            passphrase: pass_a.to_owned(),
        }
    );
    assert!(!unlock_dbg.contains(pass_a) && unlock_dbg.contains(REDACTED));

    handle
        .send_command(BackendCommand::GenerateClientIdentity {
            label: "Locked".to_owned(),
            common_name: "bob".to_owned(),
            algorithm: ClientCertAlgorithmDto::EcdsaP256,
            passphrase: Some(pass_a.to_owned()),
        })
        .expect("send generate");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        !ui.client_identities.is_empty()
    }));

    let meta = ui.client_identities[0].clone();
    assert_eq!(meta.format, IdentityFormatDto::Pkcs12);
    assert!(meta.has_passphrase);
    assert_eq!(
        provider
            .resolve_identity(&meta.id)
            .unwrap()
            .unwrap()
            .leaf_sha256_hex,
        meta.sha256_hex
    );

    handle
        .send_command(BackendCommand::ExportClientIdentity {
            id: meta.id.clone(),
            format: IdentityFormatDto::Pkcs12,
            passphrase: Some(pass_b.to_owned()),
        })
        .expect("send re-export");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.last_exported_identity.is_some()
    }));
    let (_, _, reexported) = ui.last_exported_identity.as_ref().expect("exported");
    let loaded_b =
        load_identity_for_tls(reexported, IdentityFormatDto::Pkcs12.into(), Some(pass_b))
            .expect("re-exported p12 decrypts with pass_b");
    assert_eq!(loaded_b.leaf_sha256_hex, meta.sha256_hex);
    bridge.shutdown();

    // Simulate restart with fresh ConfigStore & empty in-memory passphrase cache.
    let store2 = Arc::new(Mutex::new(ConfigStore::open(paths).expect("reopen")));
    let (mut bridge2, handle2, provider2) = start_live_bridge(&store2);
    assert!(provider2.resolve_identity(&meta.id).is_err());

    let mut ui2 = AppState::default();
    handle2
        .send_command(BackendCommand::UnlockClientIdentity {
            id: meta.id.clone(),
            passphrase: "wrong-password".to_owned(),
        })
        .expect("send wrong unlock");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle2.drain_events(&mut ui2);
        ui2.notifications
            .iter()
            .any(|(l, _)| *l == NoticeLevel::Error)
    }));
    assert!(provider2.resolve_identity(&meta.id).is_err());

    handle2
        .send_command(BackendCommand::UnlockClientIdentity {
            id: meta.id.clone(),
            passphrase: pass_a.to_owned(),
        })
        .expect("send valid unlock");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle2.drain_events(&mut ui2);
        ui2.notifications
            .iter()
            .any(|(l, m)| *l == NoticeLevel::Info && m.contains("Unlocked"))
    }));
    assert_eq!(
        provider2
            .resolve_identity(&meta.id)
            .unwrap()
            .unwrap()
            .leaf_sha256_hex,
        meta.sha256_hex
    );
    bridge2.shutdown();
}
