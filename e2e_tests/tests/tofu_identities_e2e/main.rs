#[path = "../support_core/mod.rs"]
mod support_core;

mod tier1_identities;
mod tier1_tofu;
mod tier2_identities;
mod tier2_tofu;

const SHA256_A: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SHA256_B: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";
