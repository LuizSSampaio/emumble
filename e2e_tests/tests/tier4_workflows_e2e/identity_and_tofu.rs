use std::fs;
use std::time::Duration;

use emumble_core::events::{AppEvent, BackendCommand, ConnectionPhase};
use emumble_core::ids::{IdentityId, ServerEndpointKey};
use tempfile::TempDir;

use crate::support_app;

#[test]
fn e2e_t4_02_identity_bookmark_tofu_trust_and_restart() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let identity_id = IdentityId::parse("main_client_cert").expect("valid IdentityId");
    let secret_pem_key = "PRIVATE_KEY_PAYLOAD_T402_SECRET";
    let pem_bytes = format!(
        "-----BEGIN CERTIFICATE-----\nCERT_T402\n-----END CERTIFICATE-----\n\
         -----BEGIN PRIVATE KEY-----\n{secret_pem_key}\n-----END PRIVATE KEY-----\n"
    )
    .into_bytes();
    let meta = support_app::store_create_managed_identity(
        &mut store,
        identity_id.clone(),
        "Main Client Cert",
        "pem",
        &pem_bytes,
    )
    .expect("create managed identity");

    let secret_pw = "GuildSecret_T402!";
    let secret_tok = "GuildToken_T402!";
    let bookmark = support_app::new_bookmark(
        "Primary Guild",
        "Mumble.Guild.Example",
        64738,
        "charlie",
        Some(secret_pw),
        vec![secret_tok.to_string()],
        Some(identity_id.clone()),
    );
    let bookmark_dbg = format!("{bookmark:?}");
    let meta_dbg = format!("{meta:?}");
    assert!(!bookmark_dbg.contains(secret_pw));
    assert!(!bookmark_dbg.contains(secret_tok));
    assert!(!meta_dbg.contains(secret_pem_key));

    let (_out, logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(?bookmark, ?meta, "saving bookmark and identity");
    });
    assert!(!logs.contains(secret_pw));
    assert!(!logs.contains(secret_tok));
    assert!(!logs.contains(secret_pem_key));

    support_app::store_add_bookmark(&mut store, bookmark).expect("save bookmark");

    let endpoint =
        ServerEndpointKey::new("  mumble.guild.example ", 64738).expect("normalized endpoint");
    let server_sha256 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    assert_eq!(
        support_app::store_lookup_tofu(&mut store, &endpoint, server_sha256)
            .expect("lookup unknown"),
        support_app::TofuLookupOutcome::Unknown
    );
    let trusted = support_app::new_trusted_cert(
        server_sha256,
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        Some("CN=mumble.guild.example"),
        Some("CN=ExampleCA"),
    );
    let initial_first_seen = trusted.first_seen_unix;
    support_app::store_trust_cert(&mut store, endpoint.clone(), trusted)
        .expect("trust initial server cert");
    drop(store);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let managed_path = support_app::managed_identity_file_path(&paths, &identity_id, "pem");
        let mode = fs::metadata(&managed_path)
            .expect("stat managed identity file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "managed identity file must enforce 0600 mode");

        let bookmarks_mode = fs::metadata(paths.bookmarks_file())
            .expect("stat bookmarks file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            bookmarks_mode, 0o600,
            "bookmarks file with secrets must enforce 0600 mode"
        );
    }

    let mut reopened = support_app::open_store(paths).expect("reopen ConfigStore");
    let loaded_bytes =
        support_app::store_read_identity_bytes(&reopened, &identity_id).expect("read identity");
    assert_eq!(loaded_bytes, pem_bytes);

    let bookmarks = support_app::store_bookmarks(&reopened);
    assert_eq!(bookmarks.len(), 1);
    assert_eq!(
        support_app::bookmark_identity_id(&bookmarks[0]),
        Some(&identity_id)
    );

    assert_eq!(
        support_app::store_lookup_tofu(
            &mut reopened,
            &endpoint,
            "AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA"
        )
        .expect("lookup matched after reload"),
        support_app::TofuLookupOutcome::Matched
    );
    if let Some((first_seen, last_seen)) =
        support_app::store_trusted_cert_timestamps(&reopened, &endpoint)
    {
        assert_eq!(first_seen, initial_first_seen);
        assert!(last_seen >= initial_first_seen);
    }
}

#[test]
fn e2e_t4_03_tofu_cert_rotation_mitm_warning_and_retrust() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let endpoint = ServerEndpointKey::new("voice.rotates.example", 64738).expect("valid endpoint");
    let cert_a = "1111111111111111111111111111111111111111111111111111111111111111";
    let cert_b = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

    support_app::store_trust_cert(
        &mut store,
        endpoint.clone(),
        support_app::new_trusted_cert(cert_a, None, Some("CN=voice.rotates.example"), None),
    )
    .expect("trust initial cert A");
    let disk_before_mismatch =
        fs::read(paths.trusted_certs_file()).expect("read trusted certs file");

    let outcome =
        support_app::store_lookup_tofu(&mut store, &endpoint, cert_b).expect("check cert B");
    assert_eq!(
        outcome,
        support_app::TofuLookupOutcome::Mismatch {
            expected_sha256: cert_a.to_string(),
        }
    );
    let disk_after_mismatch =
        fs::read(paths.trusted_certs_file()).expect("read trusted certs after mismatch");
    assert_eq!(
        disk_before_mismatch, disk_after_mismatch,
        "TOFU mismatch must never auto-overwrite trusted cert on disk"
    );

    // Simulate UI TOFU challenge + user rejection then explicit confirmation via UiBridge.
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let summary_b = support_app::make_tofu_summary(cert_b, "CN=voice.rotates.example", "CN=NewCA");
    assert!(support_app::app_state_apply_event(
        harness.state_mut(),
        AppEvent::TofuChallenge {
            endpoint: endpoint.clone(),
            cert: summary_b,
            previous_sha256: Some(cert_a.to_string()),
        }
    ));
    assert_eq!(
        support_app::app_state_phase(harness.state()),
        ConnectionPhase::TofuPromptRequired
    );
    assert!(
        !support_app::app_state_apply_event(
            harness.state_mut(),
            AppEvent::ConnectionStateChanged(ConnectionPhase::TofuPromptRequired)
        ),
        "TofuChallenge already sets TofuPromptRequired; redundant state event must deduplicate"
    );

    harness
        .send(BackendCommand::TofuDecision {
            endpoint: endpoint.clone(),
            sha256_hex: cert_b.to_string(),
            remember: false,
            accept: false,
        })
        .expect("send reject decision");
    std::thread::sleep(Duration::from_millis(25));
    let _ = harness.poll_into_state();

    // Cert A still remains trusted on disk after rejection.
    assert_eq!(
        support_app::store_lookup_tofu(&mut store, &endpoint, cert_a).expect("still cert A"),
        support_app::TofuLookupOutcome::Matched
    );

    // User explicitly accepts & remembers rotated cert B.
    harness
        .send(BackendCommand::TofuDecision {
            endpoint: endpoint.clone(),
            sha256_hex: cert_b.to_string(),
            remember: true,
            accept: true,
        })
        .expect("send accept & remember decision");
    support_app::store_replace_trusted_cert(
        &mut store,
        endpoint.clone(),
        support_app::new_trusted_cert(cert_b, None, Some("CN=voice.rotates.example"), None),
    )
    .expect("explicitly re-trust cert B");
    drop(store);
    harness.shutdown().expect("shutdown bridge");

    let mut reopened = support_app::open_store(paths).expect("reopen store");
    assert_eq!(
        support_app::store_lookup_tofu(&mut reopened, &endpoint, cert_b)
            .expect("cert B matched after reload"),
        support_app::TofuLookupOutcome::Matched
    );
    assert!(matches!(
        support_app::store_lookup_tofu(&mut reopened, &endpoint, cert_a)
            .expect("old cert A mismatches after rotation"),
        support_app::TofuLookupOutcome::Mismatch { .. }
    ));
}
