use super::TofuCertStore;

mod fingerprint_and_toml;
mod store_ops;

const SHA256_A: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SHA256_B: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";

fn colon_format(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .expect("ascii hex")
                .to_ascii_uppercase()
        })
        .collect::<Vec<_>>()
        .join(":")
}

#[test]
fn json_versioned_deserialization_rejects_null_and_normalizes_v0() {
    assert!(serde_json::from_str::<TofuCertStore>(r#"{"schema_version":null}"#).is_err());
    assert!(serde_json::from_str::<TofuCertStore>(r#"{"schema_version":2}"#).is_err());

    let v0 = serde_json::from_str::<TofuCertStore>(r#"{"schema_version":0}"#)
        .expect("explicit v0 JSON should migrate");
    assert_eq!(v0.schema_version(), crate::config::CURRENT_SCHEMA_VERSION);
}
