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
