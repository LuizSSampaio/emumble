//! Unit tests for client certificate generation, loading, and PEM/PKCS#12 conversion.

use mumble_client_protocol::cert_hash;
use p12_keystore::{
    Certificate as P12Cert, EncryptionAlgorithm, KeyStore, KeyStoreEntry, MacAlgorithm,
    PrivateKey as P12Key, PrivateKeyChain,
};
use rustls::pki_types::{PrivateKeyDer, PrivateSec1KeyDer};

use super::pkcs8_wrap::read_der_tlv;
use super::{
    ClientKeyAlgorithm, IdentityError, IdentityFormat, export_pem_bundle, export_pkcs12_bundle,
    generate_self_signed_identity, load_identity_for_tls,
};

#[test]
fn generate_ecdsa_and_rsa_identities_and_round_trip_pem_and_p12() {
    for alg in [ClientKeyAlgorithm::EcdsaP256, ClientKeyAlgorithm::Rsa2048] {
        let generated =
            generate_self_signed_identity("Alice", alg, Some("hunter2")).expect("generate");
        assert_eq!(generated.common_name, "Alice");
        assert_eq!(generated.leaf_sha1_hex.len(), 40);
        assert_eq!(generated.leaf_sha256_hex.len(), 64);

        let dbg_gen = format!("{generated:?}");
        assert!(dbg_gen.contains("[REDACTED]"));
        assert!(!dbg_gen.contains("BEGIN PRIVATE KEY"));

        let pem_loaded = load_identity_for_tls(&generated.pem_bundle, IdentityFormat::Pem, None)
            .expect("load pem");
        assert_eq!(pem_loaded.common_name.as_deref(), Some("Alice"));
        assert_eq!(pem_loaded.leaf_sha1_hex, generated.leaf_sha1_hex);
        assert_eq!(pem_loaded.leaf_sha256_hex, generated.leaf_sha256_hex);
        assert_eq!(
            pem_loaded.leaf_sha1_hex,
            cert_hash(pem_loaded.chain[0].as_ref())
        );

        let dbg_loaded = format!("{pem_loaded:?}");
        assert!(dbg_loaded.contains("[REDACTED]"));

        let p12_bytes = generated
            .pkcs12_bundle
            .as_deref()
            .expect("pkcs12 generated when passphrase provided");
        let p12_loaded = load_identity_for_tls(p12_bytes, IdentityFormat::Pkcs12, Some("hunter2"))
            .expect("load p12");
        assert_eq!(p12_loaded.leaf_sha1_hex, generated.leaf_sha1_hex);
        assert_eq!(p12_loaded.leaf_sha256_hex, generated.leaf_sha256_hex);
        assert_eq!(p12_loaded.common_name.as_deref(), Some("Alice"));

        // Re-exporting from loaded PEM -> PKCS#12 -> load preserves leaf DER hashes
        let re_p12 = p12_loaded
            .export_pkcs12_bundle(Some("newpass"))
            .expect("re-export p12");
        let re_loaded =
            load_identity_for_tls(&re_p12, IdentityFormat::Pkcs12, Some("newpass")).unwrap();
        assert_eq!(re_loaded.leaf_sha1_hex, generated.leaf_sha1_hex);
        assert_eq!(re_loaded.leaf_sha256_hex, generated.leaf_sha256_hex);

        let re_pem = re_loaded.export_pem_bundle().expect("re-export pem");
        let re_pem_loaded = load_identity_for_tls(&re_pem, IdentityFormat::Pem, None).unwrap();
        assert_eq!(re_pem_loaded.leaf_sha1_hex, generated.leaf_sha1_hex);

        let client_id = re_pem_loaded.to_client_identity();
        assert_eq!(client_id.chain.len(), 1);
    }
}

#[test]
fn pkcs12_empty_passphrase_none_interop_and_pbes1_support() {
    let generated =
        generate_self_signed_identity("LegacyUser", ClientKeyAlgorithm::EcdsaP256, None)
            .expect("generate");
    assert!(generated.pkcs12_bundle.is_none());

    let (chain, key) = generated.to_tls_parts();
    let p12_empty =
        export_pkcs12_bundle(&chain, &key, Some("LegacyUser"), None).expect("export empty pass");

    // Passing None automatically tries ""
    let loaded_none = load_identity_for_tls(&p12_empty, IdentityFormat::Pkcs12, None)
        .expect("load p12 with None passphrase");
    assert_eq!(loaded_none.leaf_sha1_hex, generated.leaf_sha1_hex);

    // Also test legacy PBES1 3DES-CBC + HMAC-SHA1 PKCS#12 (like older Mumble desktop exports)
    let mut ks = KeyStore::new();
    let p12_cert = P12Cert::from_der(chain[0].as_ref()).unwrap();
    let p12_key = P12Key::from_der(key.secret_der()).unwrap();
    ks.add_entry(
        "mumble-legacy",
        KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new(
            b"legacy-id".to_vec(),
            p12_key,
            vec![p12_cert],
        )),
    );
    let legacy_p12 = ks
        .writer("")
        .encryption_algorithm(EncryptionAlgorithm::PbeWithShaAnd3KeyTripleDesCbc)
        .mac_algorithm(MacAlgorithm::HmacSha1)
        .write()
        .expect("write legacy pbes1 p12");

    let loaded_legacy = load_identity_for_tls(&legacy_p12, IdentityFormat::Pkcs12, None)
        .expect("load legacy pbes1 p12");
    assert_eq!(loaded_legacy.leaf_sha1_hex, generated.leaf_sha1_hex);
    assert_eq!(loaded_legacy.common_name.as_deref(), Some("LegacyUser"));
}

#[test]
fn identity_validation_and_error_paths() {
    assert!(matches!(
        generate_self_signed_identity("   ", ClientKeyAlgorithm::EcdsaP256, None),
        Err(IdentityError::InvalidCommonName)
    ));
    assert!(matches!(
        generate_self_signed_identity("bad\nname", ClientKeyAlgorithm::EcdsaP256, None),
        Err(IdentityError::InvalidCommonName)
    ));

    assert!(matches!(
        load_identity_for_tls(&[], IdentityFormat::Pem, None),
        Err(IdentityError::EmptyInput)
    ));
    assert!(matches!(
        load_identity_for_tls(&[], IdentityFormat::Pkcs12, None),
        Err(IdentityError::EmptyInput)
    ));

    let id1 = generate_self_signed_identity("One", ClientKeyAlgorithm::EcdsaP256, Some("pw1"))
        .expect("id1");
    let id2 =
        generate_self_signed_identity("Two", ClientKeyAlgorithm::EcdsaP256, None).expect("id2");

    // Wrong passphrase on PKCS#12
    assert!(matches!(
        load_identity_for_tls(
            id1.pkcs12_bundle.as_deref().unwrap(),
            IdentityFormat::Pkcs12,
            Some("wrong"),
        ),
        Err(IdentityError::Pkcs12(_))
    ));

    // Mismatched cert and key in PEM bundle
    let (chain1, _) = id1.to_tls_parts();
    let (_, key2) = id2.to_tls_parts();
    let mismatched_pem = export_pem_bundle(&chain1, &key2).expect("export mismatched pem");
    assert!(matches!(
        load_identity_for_tls(&mismatched_pem, IdentityFormat::Pem, None),
        Err(IdentityError::KeyCertMismatch(_))
    ));
}

fn extract_ec_private_key_from_pkcs8(pkcs8_der: &[u8]) -> Vec<u8> {
    let seq = read_der_tlv(pkcs8_der).expect("pkcs8 sequence");
    assert_eq!(seq.tag, 0x30);
    assert!(seq.rest.is_empty());
    let ver = read_der_tlv(seq.value).expect("version");
    let alg = read_der_tlv(ver.rest).expect("alg_id");
    let oct = read_der_tlv(alg.rest).expect("privateKey octet string");
    assert_eq!(oct.tag, 0x04);
    assert!(oct.rest.is_empty());
    oct.value.to_vec()
}

fn with_p256_sec1_params(ec_der: &[u8], include_params: bool) -> Vec<u8> {
    // P-256 curve OID 1.2.840.10045.3.1.7 wrapped in [0] EXPLICIT
    const P256_PARAM_0: &[u8] = &[
        0xa0, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07,
    ];
    let seq = read_der_tlv(ec_der).expect("ec seq");
    let ver = read_der_tlv(seq.value).expect("ec version");
    let key = read_der_tlv(ver.rest).expect("ec key");
    let mut cursor = key.rest;
    let mut pub_tlv: Option<&[u8]> = None;
    while !cursor.is_empty() {
        let opt = read_der_tlv(cursor).expect("ec opt");
        cursor = opt.rest;
        if opt.tag == 0xa1 {
            pub_tlv = Some(opt.raw);
        }
    }
    let mut inner = Vec::new();
    inner.extend_from_slice(ver.raw);
    inner.extend_from_slice(key.raw);
    if include_params {
        inner.extend_from_slice(P256_PARAM_0);
    }
    if let Some(p) = pub_tlv {
        inner.extend_from_slice(p);
    }
    let mut out = vec![0x30];
    if inner.len() < 0x80 {
        out.push(inner.len() as u8);
    } else {
        out.push(0x81);
        out.push(inner.len() as u8);
    }
    out.extend_from_slice(&inner);
    out
}

#[test]
fn sec1_ec_pem_loads_and_round_trips_through_pkcs12() {
    let generated = generate_self_signed_identity("Sec1User", ClientKeyAlgorithm::EcdsaP256, None)
        .expect("generate");
    let (chain, key) = generated.to_tls_parts();
    let base_sec1 = extract_ec_private_key_from_pkcs8(key.secret_der());

    for include_params in [true, false] {
        let sec1_der = with_p256_sec1_params(&base_sec1, include_params);
        let sec1_key = PrivateKeyDer::Sec1(PrivateSec1KeyDer::from(sec1_der));
        let sec1_pem = export_pem_bundle(&chain, &sec1_key).expect("export sec1 pem");
        let pem_text = std::str::from_utf8(&sec1_pem).expect("utf8");
        assert!(pem_text.contains("-----BEGIN EC PRIVATE KEY-----"));
        assert!(!pem_text.contains("-----BEGIN PRIVATE KEY-----"));

        let loaded =
            load_identity_for_tls(&sec1_pem, IdentityFormat::Pem, None).expect("load sec1 pem");
        assert!(matches!(loaded.key, PrivateKeyDer::Sec1(_)));
        assert_eq!(loaded.leaf_sha1_hex, generated.leaf_sha1_hex);
        assert_eq!(loaded.leaf_sha256_hex, generated.leaf_sha256_hex);

        let p12 = loaded
            .export_pkcs12_bundle(Some("sec1pass"))
            .expect("export sec1 to p12");
        let reloaded = load_identity_for_tls(&p12, IdentityFormat::Pkcs12, Some("sec1pass"))
            .expect("reload exported p12");
        assert_eq!(reloaded.leaf_sha1_hex, generated.leaf_sha1_hex);
        assert_eq!(reloaded.leaf_sha256_hex, generated.leaf_sha256_hex);
        assert_eq!(reloaded.common_name.as_deref(), Some("Sec1User"));
    }
}
