//! Integration tests for ECDSA/RSA client cert generation, PKCS#12/PEM round-trips, and leaf DER hash parity.

use emumble_mumble::identity::{
    ClientKeyAlgorithm, IdentityFormat, export_pkcs12_bundle, generate_self_signed_identity,
    load_identity_for_tls,
};
use emumble_mumble::tls::cert_parse::extract_cert_details;
use mumble_client_protocol::cert_hash;

#[test]
fn ecdsa_and_rsa_round_trips_preserve_leaf_der_hashes_and_empty_passphrase() {
    for (name, alg) in [
        ("EcdsaUser", ClientKeyAlgorithm::EcdsaP256),
        ("RsaUser", ClientKeyAlgorithm::Rsa2048),
    ] {
        let generated =
            generate_self_signed_identity(name, alg, Some("s3cr3t")).expect("generate identity");
        let pem_loaded = load_identity_for_tls(&generated.pem_bundle, IdentityFormat::Pem, None)
            .expect("load pem");
        let p12_loaded = load_identity_for_tls(
            generated.pkcs12_bundle.as_deref().unwrap(),
            IdentityFormat::Pkcs12,
            Some("s3cr3t"),
        )
        .expect("load p12");

        // Leaf DER hash parity across generated, PEM, PKCS#12, x509-parser, and mumble-client-protocol
        let details = extract_cert_details(pem_loaded.chain[0].as_ref()).unwrap();
        assert_eq!(generated.leaf_sha1_hex, details.sha1_hex);
        assert_eq!(generated.leaf_sha256_hex, details.sha256_hex);
        assert_eq!(
            pem_loaded.leaf_sha1_hex,
            cert_hash(pem_loaded.chain[0].as_ref())
        );
        assert_eq!(p12_loaded.leaf_sha1_hex, pem_loaded.leaf_sha1_hex);
        assert_eq!(p12_loaded.leaf_sha256_hex, pem_loaded.leaf_sha256_hex);
        assert_eq!(p12_loaded.common_name.as_deref(), Some(name));

        // Export .p12 with empty passphrase and load with passphrase = None
        let (chain, key) = p12_loaded.to_tls_parts();
        let empty_p12 = export_pkcs12_bundle(&chain, &key, Some(name), None).unwrap();
        let loaded_empty = load_identity_for_tls(&empty_p12, IdentityFormat::Pkcs12, None).unwrap();
        assert_eq!(loaded_empty.leaf_sha256_hex, generated.leaf_sha256_hex);
    }
}
