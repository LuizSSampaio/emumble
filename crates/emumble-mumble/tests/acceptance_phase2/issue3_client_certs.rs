//! Acceptance tests for Issue #3: Client ECDSA/RSA certs (.pem/.p12) and mTLS auth.

use std::sync::Arc;

use emumble_core::events::ConnectionPhase;
use emumble_core::ids::IdentityId;
use emumble_mumble::tls::cert_parse::extract_cert_details;
use emumble_mumble::{
    ClientIdentityProvider, ClientKeyAlgorithm, IdentityFormat, InMemoryTofuStore, MumbleClient,
    MumbleConnectRequest, TofuTrustStore, export_pem_bundle, export_pkcs12_bundle,
    generate_self_signed_identity, load_identity_for_tls,
};
use rustls::RootCertStore;

use super::harness::make_client;
use super::mock_server::MockMumbleServer;

#[tokio::test]
async fn client_ecdsa_rsa_pem_p12_empty_pass_hash_parity_and_mtls_auth() {
    for alg in [ClientKeyAlgorithm::EcdsaP256, ClientKeyAlgorithm::Rsa2048] {
        let generated =
            generate_self_signed_identity("alice-client", alg, Some("")).expect("generate");
        let pem = load_identity_for_tls(&generated.pem_bundle, IdentityFormat::Pem, None)
            .expect("load pem");
        let p12_bytes = generated.pkcs12_bundle.as_ref().expect("empty pass p12");
        let p12_empty =
            load_identity_for_tls(p12_bytes, IdentityFormat::Pkcs12, Some("")).expect("load ''");
        let p12_none =
            load_identity_for_tls(p12_bytes, IdentityFormat::Pkcs12, None).expect("load None");

        // Re-export roundtrip + hash parity across PEM, PKCS#12, and raw X.509 DER
        let re_pem = export_pem_bundle(&p12_empty.chain, &p12_empty.key).expect("re-export pem");
        let re_p12 = export_pkcs12_bundle(&pem.chain, &pem.key, Some("alice"), Some("pw"))
            .expect("re-export p12");
        let reloaded_p12 =
            load_identity_for_tls(&re_p12, IdentityFormat::Pkcs12, Some("pw")).expect("reload");
        let reloaded_pem =
            load_identity_for_tls(&re_pem, IdentityFormat::Pem, None).expect("reload pem");
        let parsed = extract_cert_details(pem.chain[0].as_ref()).expect("extract");

        for id in [&pem, &p12_empty, &p12_none, &reloaded_p12, &reloaded_pem] {
            assert_eq!(id.leaf_sha1_hex, generated.leaf_sha1_hex);
            assert_eq!(id.leaf_sha256_hex, generated.leaf_sha256_hex);
            assert_eq!(id.leaf_sha1_hex, parsed.sha1_hex);
            assert_eq!(id.leaf_sha256_hex, parsed.sha256_hex);
            assert_eq!(id.common_name.as_deref(), Some("alice-client"));
        }

        // Authenticate LiveMumbleClient over mTLS with this loaded identity
        let mut roots = RootCertStore::empty();
        roots.add(p12_empty.chain[0].clone()).unwrap();
        let server = Arc::new(MockMumbleServer::start(Some(roots)).await);
        let endpoint = server.endpoint();
        let store = Arc::new(InMemoryTofuStore::new());
        store
            .trust_or_replace(&endpoint, &server.cert_details.to_summary())
            .unwrap();

        let expected_id = IdentityId::new("alice-mtls").expect("valid IdentityId");
        let expected_id_for_provider = expected_id.clone();
        let id_clone = p12_empty.clone();
        let provider: Arc<dyn ClientIdentityProvider> = Arc::new(move |id: &IdentityId| {
            Ok((*id == expected_id_for_provider).then(|| id_clone.clone()))
        });
        let (client, _rx) = make_client(store, provider);

        let srv = tokio::spawn({
            let server = Arc::clone(&server);
            let expected_sha1 = generated.leaf_sha1_hex.clone();
            async move {
                let mut conn = server.accept_tls().await.unwrap();
                assert_eq!(conn.peer_certs.len(), 1);
                let peer_details = extract_cert_details(&conn.peer_certs[0]).unwrap();
                assert_eq!(peer_details.sha1_hex, expected_sha1);
                conn.complete_login(&server, 10, 72_000, "mtls ok").await;
                let _ = conn.recv_frame().await;
            }
        });

        client
            .connect(MumbleConnectRequest::new(endpoint, "alice").with_identity(expected_id))
            .await
            .expect("mTLS connect");
        assert_eq!(client.phase(), ConnectionPhase::Connected);
        client.disconnect().await.unwrap();
        srv.await.unwrap();
    }
}
