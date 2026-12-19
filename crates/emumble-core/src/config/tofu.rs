use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, load_toml_versioned, noop_toml_migration, parse_toml_versioned,
    serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::events::TrustedServerCertSummary;
use crate::ids::ServerEndpointKey;
use crate::storage::{self, FileSensitivity};

const SHA256_HEX_LEN: usize = 64;
const SHA1_HEX_LEN: usize = 40;

/// Normalizes a SHA-256 fingerprint to 64 lowercase ASCII hexadecimal characters.
///
/// Accepts raw lowercase/uppercase hex, byte-pair colon-separated hex (`AA:BB:...`),
/// and ASCII whitespace separators; rejects malformed colons, odd groups, non-hex
/// characters, `-`, `.`, `0x`, non-ASCII whitespace, and wrong lengths.
pub fn normalize_sha256_hex(raw: &str) -> Result<String> {
    normalize_hex_fingerprint(raw, SHA256_HEX_LEN, "SHA-256")
}

/// Normalizes a SHA-1 fingerprint to 40 lowercase ASCII hexadecimal characters.
///
/// Accepts raw lowercase/uppercase hex, byte-pair colon-separated hex (`AA:BB:...`),
/// and ASCII whitespace separators; rejects malformed colons, odd groups, non-hex
/// characters, `-`, `.`, `0x`, non-ASCII whitespace, and wrong lengths.
pub fn normalize_sha1_hex(raw: &str) -> Result<String> {
    normalize_hex_fingerprint(raw, SHA1_HEX_LEN, "SHA-1")
}

fn normalize_hex_fingerprint(
    raw: &str,
    expected_hex_len: usize,
    algo_name: &str,
) -> Result<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint cannot be empty"
        )));
    }

    let mut out = String::with_capacity(expected_hex_len);
    let mut seen_hex = false;
    let mut prev_was_colon = false;
    let mut group_hex_len = 0usize;

    for ch in trimmed.chars() {
        if ch.is_ascii_hexdigit() {
            out.push(ch.to_ascii_lowercase());
            seen_hex = true;
            prev_was_colon = false;
            group_hex_len += 1;
        } else if ch == ':' {
            if !seen_hex || prev_was_colon || group_hex_len == 0 || !group_hex_len.is_multiple_of(2)
            {
                return Err(EmumbleError::validation(format!(
                    "malformed colon placement in {algo_name} fingerprint"
                )));
            }
            group_hex_len = 0;
            prev_was_colon = true;
        } else if ch.is_ascii_whitespace() {
            // Preserve `prev_was_colon` so sequences like `: :` are rejected.
        } else {
            return Err(EmumbleError::validation(format!(
                "invalid character {ch:?} in {algo_name} fingerprint"
            )));
        }
    }

    if prev_was_colon {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint cannot end with ':'"
        )));
    }
    if out.len() != expected_hex_len {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint must contain exactly {expected_hex_len} hex digits, got {}",
            out.len()
        )));
    }

    Ok(out)
}

fn canonical_endpoint(endpoint: &ServerEndpointKey) -> Result<ServerEndpointKey> {
    ServerEndpointKey::new(&endpoint.host, endpoint.port)
}

/// Pinned TOFU certificate record for a normalized `(host, port)` server endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTrustedServerCert")]
pub struct TrustedServerCert {
    pub sha256_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub first_seen_unix: i64,
    #[serde(default)]
    pub last_seen_unix: i64,
}

#[derive(Deserialize)]
struct RawTrustedServerCert {
    sha256_hex: String,
    #[serde(default)]
    sha1_hex: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    issuer: Option<String>,
    #[serde(default)]
    valid_from: Option<String>,
    #[serde(default)]
    valid_until: Option<String>,
    #[serde(default)]
    first_seen_unix: i64,
    #[serde(default)]
    last_seen_unix: i64,
}

impl TryFrom<RawTrustedServerCert> for TrustedServerCert {
    type Error = EmumbleError;

    fn try_from(raw: RawTrustedServerCert) -> Result<Self> {
        let sha256_hex = normalize_sha256_hex(&raw.sha256_hex)?;
        let sha1_hex = raw
            .sha1_hex
            .as_deref()
            .map(normalize_sha1_hex)
            .transpose()?;
        Ok(Self {
            sha256_hex,
            sha1_hex,
            subject: raw.subject,
            issuer: raw.issuer,
            valid_from: raw.valid_from,
            valid_until: raw.valid_until,
            first_seen_unix: raw.first_seen_unix,
            last_seen_unix: raw.last_seen_unix,
        })
    }
}

impl TrustedServerCert {
    /// Constructs a validated certificate record with `first_seen_unix = last_seen_unix = now_unix`.
    pub fn new(
        sha256_hex: &str,
        sha1_hex: Option<&str>,
        subject: Option<String>,
        issuer: Option<String>,
        valid_from: Option<String>,
        valid_until: Option<String>,
        now_unix: i64,
    ) -> Result<Self> {
        Ok(Self {
            sha256_hex: normalize_sha256_hex(sha256_hex)?,
            sha1_hex: sha1_hex.map(normalize_sha1_hex).transpose()?,
            subject,
            issuer,
            valid_from,
            valid_until,
            first_seen_unix: now_unix,
            last_seen_unix: now_unix,
        })
    }

    /// Converts an event-bus [`TrustedServerCertSummary`] into a validated pinned cert record.
    pub fn from_summary(summary: &TrustedServerCertSummary, now_unix: i64) -> Result<Self> {
        Self::new(
            &summary.sha256_hex,
            summary.sha1_hex.as_deref(),
            summary.subject.clone(),
            summary.issuer.clone(),
            summary.valid_from.clone(),
            summary.valid_until.clone(),
            now_unix,
        )
    }

    /// Projects this pinned record into a lightweight [`TrustedServerCertSummary`].
    pub fn to_summary(&self) -> TrustedServerCertSummary {
        TrustedServerCertSummary {
            sha256_hex: self.sha256_hex.clone(),
            sha1_hex: self.sha1_hex.clone(),
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
        }
    }

    fn normalized(&self) -> Result<Self> {
        Ok(Self {
            sha256_hex: normalize_sha256_hex(&self.sha256_hex)?,
            sha1_hex: self
                .sha1_hex
                .as_deref()
                .map(normalize_sha1_hex)
                .transpose()?,
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
            first_seen_unix: self.first_seen_unix,
            last_seen_unix: self.last_seen_unix,
        })
    }
}

/// Result of checking a presented server certificate fingerprint against [`TofuCertStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TofuLookup {
    Unknown,
    Matched(TrustedServerCert),
    Mismatch {
        expected: TrustedServerCert,
        actual_sha256: String,
    },
}

/// Versioned Trust-On-First-Use certificate store keyed by normalized [`ServerEndpointKey`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawTofuCertStore")]
pub struct TofuCertStore {
    schema_version: u32,
    entries: BTreeMap<ServerEndpointKey, TrustedServerCert>,
}

impl Default for TofuCertStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl Serialize for TofuCertStore {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        // Serialize scalar `schema_version` before `entries` to satisfy TOML 0.8 ordering rules.
        let wire_entries: BTreeMap<String, &TrustedServerCert> = self
            .entries
            .iter()
            .map(|(endpoint, cert)| (endpoint.to_string(), cert))
            .collect();
        let mut state = serializer.serialize_struct("TofuCertStore", 2)?;
        state.serialize_field("schema_version", &self.schema_version)?;
        state.serialize_field("entries", &wire_entries)?;
        state.end()
    }
}

#[derive(Deserialize)]
struct RawTofuCertStore {
    #[serde(default)]
    schema_version: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_unique_endpoints")]
    entries: BTreeMap<ServerEndpointKey, TrustedServerCert>,
}

impl TryFrom<RawTofuCertStore> for TofuCertStore {
    type Error = EmumbleError;

    fn try_from(raw: RawTofuCertStore) -> Result<Self> {
        let version = raw.schema_version.unwrap_or(0);
        if version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }
        Ok(Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: raw.entries,
        })
    }
}

fn deserialize_unique_endpoints<'de, D>(
    deserializer: D,
) -> std::result::Result<BTreeMap<ServerEndpointKey, TrustedServerCert>, D::Error>
where
    D: Deserializer<'de>,
{
    struct UniqueEndpointsVisitor;

    impl<'de> Visitor<'de> for UniqueEndpointsVisitor {
        type Value = BTreeMap<ServerEndpointKey, TrustedServerCert>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map of server endpoint keys to trusted certificate records")
        }

        fn visit_map<A>(self, mut access: A) -> std::result::Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut map = BTreeMap::new();
            while let Some((raw_key, cert)) = access.next_entry::<String, TrustedServerCert>()? {
                let key = raw_key
                    .parse::<ServerEndpointKey>()
                    .map_err(de::Error::custom)?;
                if map.contains_key(&key) {
                    return Err(de::Error::custom(format!(
                        "duplicate normalized TOFU endpoint key '{key}' (from {raw_key:?})"
                    )));
                }
                map.insert(key, cert);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(UniqueEndpointsVisitor)
}

impl TofuCertStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Checks a presented SHA-256 fingerprint without mutating the store.
    pub fn lookup(&self, endpoint: &ServerEndpointKey, actual_sha256: &str) -> Result<TofuLookup> {
        let key = canonical_endpoint(endpoint)?;
        let normalized_actual = normalize_sha256_hex(actual_sha256)?;
        match self.entries.get(&key) {
            None => Ok(TofuLookup::Unknown),
            Some(expected) if expected.sha256_hex == normalized_actual => {
                Ok(TofuLookup::Matched(expected.clone()))
            }
            Some(expected) => Ok(TofuLookup::Mismatch {
                expected: expected.clone(),
                actual_sha256: normalized_actual,
            }),
        }
    }

    /// Pins a newly trusted server certificate.
    ///
    /// Never overwrites a mismatched fingerprint: returns [`EmumbleError::Validation`]
    /// if the endpoint is already pinned to a different SHA-256 hash. Calling this with
    /// the same SHA-256 hash is idempotent, preserving `first_seen_unix` and advancing
    /// `last_seen_unix` to `max(existing.last_seen_unix, cert.last_seen_unix)`.
    pub fn trust_new(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<()> {
        let key = canonical_endpoint(&endpoint)?;
        let normalized = cert.normalized()?;

        if let Some(existing) = self.entries.get_mut(&key) {
            if existing.sha256_hex != normalized.sha256_hex {
                return Err(EmumbleError::validation(format!(
                    "refusing to overwrite mismatched TOFU certificate for '{key}'"
                )));
            }
            existing.last_seen_unix = existing.last_seen_unix.max(normalized.last_seen_unix);
            return Ok(());
        }

        self.entries.insert(key, normalized);
        Ok(())
    }

    /// Updates `last_seen_unix` for an already-pinned endpoint, preserving `first_seen_unix`.
    pub fn touch_last_seen(
        &mut self,
        endpoint: &ServerEndpointKey,
        seen_at_unix: i64,
    ) -> Result<()> {
        let key = canonical_endpoint(endpoint)?;
        let entry = self
            .entries
            .get_mut(&key)
            .ok_or_else(|| EmumbleError::not_found(format!("trusted certificate for '{key}'")))?;
        entry.last_seen_unix = seen_at_unix;
        Ok(())
    }

    /// Explicitly replaces (or inserts) the trusted certificate for `endpoint`,
    /// returning the previously pinned record if present.
    pub fn replace_trusted(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<Option<TrustedServerCert>> {
        let key = canonical_endpoint(&endpoint)?;
        let normalized = cert.normalized()?;
        Ok(self.entries.insert(key, normalized))
    }

    pub fn remove(&mut self, endpoint: &ServerEndpointKey) -> Option<TrustedServerCert> {
        let key = canonical_endpoint(endpoint).ok()?;
        self.entries.remove(&key)
    }

    pub fn get(&self, endpoint: &ServerEndpointKey) -> Option<&TrustedServerCert> {
        let key = canonical_endpoint(endpoint).ok()?;
        self.entries.get(&key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ServerEndpointKey, &TrustedServerCert)> {
        self.entries.iter()
    }

    /// Parses and validates a versioned TOML TOFU store document.
    pub fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        parse_toml_versioned(raw, path, noop_toml_migration)
    }

    /// Loads and validates a versioned TOML TOFU store file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        load_toml_versioned(path, noop_toml_migration)
    }

    /// Serializes the TOFU store as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        serialize_toml_pretty(self, path)
    }

    /// Atomically saves the TOFU store with [`FileSensitivity::Standard`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_string(path)?;
        storage::write_atomic(path, content.as_bytes(), FileSensitivity::Standard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn fingerprint_normalization_accepts_valid_and_rejects_malformed() {
        let colon_256 = colon_format(SHA256_A);
        let upper_256 = SHA256_A.to_ascii_uppercase();
        let spaced_256 = colon_256.replace(':', ": ");
        let wrapped_256 = format!("  {} {} \n", &SHA256_A[..32], &SHA256_A[32..]);

        assert_eq!(normalize_sha256_hex(SHA256_A).expect("lower"), SHA256_A);
        assert_eq!(normalize_sha256_hex(&upper_256).expect("upper"), SHA256_A);
        assert_eq!(normalize_sha256_hex(&colon_256).expect("colon"), SHA256_A);
        assert_eq!(normalize_sha256_hex(&spaced_256).expect("spaced"), SHA256_A);
        assert_eq!(
            normalize_sha256_hex(&wrapped_256).expect("wrapped"),
            SHA256_A
        );

        let colon_1 = colon_format(SHA1_A);
        assert_eq!(normalize_sha1_hex(SHA1_A).expect("sha1 lower"), SHA1_A);
        assert_eq!(normalize_sha1_hex(&colon_1).expect("sha1 colon"), SHA1_A);

        let bad_256_cases = [
            "".to_owned(),
            "   ".to_owned(),
            ":".to_owned(),
            format!(":{}", colon_256),
            format!("{}:", colon_256),
            format!("{}::{}", &colon_256[..2], &colon_256[3..]),
            format!("{}: :{}", &colon_256[..2], &colon_256[3..]),
            format!("a:b:{}", &colon_256[4..]),
            colon_256.replace(':', "-"),
            colon_256.replace(':', "."),
            format!("0x{SHA256_A}"),
            format!("{}\u{00A0}{}", &SHA256_A[..32], &SHA256_A[32..]),
            format!("\u{00A0}{SHA256_A}"),
            format!("{SHA256_A}\u{00A0}"),
            format!("\u{2003}{SHA256_A}"),
            format!("{SHA256_A}\u{3000}"),
            SHA256_A[..63].to_owned(),
            SHA256_A[..62].to_owned(),
            format!("{SHA256_A}aa"),
            format!("zz{}", &SHA256_A[2..]),
        ];

        for bad in bad_256_cases {
            assert!(
                normalize_sha256_hex(&bad).is_err(),
                "expected SHA-256 rejection for {bad:?}"
            );
        }

        assert!(normalize_sha1_hex("").is_err());
        assert!(normalize_sha1_hex(&SHA1_A[..39]).is_err());
        assert!(normalize_sha1_hex(&format!("{SHA1_A}00")).is_err());
        assert!(normalize_sha1_hex(&format!("0x{SHA1_A}")).is_err());
        assert!(normalize_sha1_hex(&colon_1.replace(':', "-")).is_err());
        assert!(normalize_sha1_hex(&format!("\u{00A0}{SHA1_A}")).is_err());
        assert!(normalize_sha1_hex(&format!("{SHA1_A}\u{00A0}")).is_err());
    }

    #[test]
    fn toml_roundtrip_ordering_and_duplicate_endpoint_rejection() {
        let mut store = TofuCertStore::new();
        assert!(store.is_empty());

        let ep_domain = ServerEndpointKey::new("Mumble.Example.COM", 64738).expect("domain");
        let ep_v4 = ServerEndpointKey::new("127.0.0.1", 64738).expect("v4");
        let ep_lo6 = ServerEndpointKey::new("::1", 64738).expect("lo6");
        let ep_v6 = ServerEndpointKey::new("2001:0DB8:0:0::1", 64738).expect("v6");

        let cert_full = TrustedServerCert::new(
            &colon_format(SHA256_A),
            Some(&colon_format(SHA1_A)),
            Some("CN=mumble.example.com".to_owned()),
            Some("CN=Root CA".to_owned()),
            Some("2026-01-01T00:00:00Z".to_owned()),
            Some("2027-01-01T00:00:00Z".to_owned()),
            1_700_000_000,
        )
        .expect("cert full");
        let cert_min =
            TrustedServerCert::new(SHA256_B, None, None, None, None, None, 1_700_000_001)
                .expect("cert min");

        store.trust_new(ep_domain, cert_full).expect("trust domain");
        store.trust_new(ep_v4, cert_min.clone()).expect("trust v4");
        store
            .trust_new(ep_lo6, cert_min.clone())
            .expect("trust lo6");
        store.trust_new(ep_v6, cert_min).expect("trust v6");

        let toml_text = store
            .to_toml_string(Path::new("trusted_certs.toml"))
            .expect("serialize");
        let ver_idx = toml_text
            .find("schema_version = 1")
            .expect("schema_version");
        let entry_idx = toml_text.find("[entries.").expect("entries section");
        assert!(ver_idx < entry_idx, "toml_text=\n{toml_text}");
        assert!(toml_text.contains("\"[::1]:64738\""));
        assert!(toml_text.contains("\"[2001:db8::1]:64738\""));
        assert!(toml_text.contains("\"mumble.example.com:64738\""));

        let decoded = TofuCertStore::from_toml_str(&toml_text, Path::new("trusted_certs.toml"))
            .expect("roundtrip");
        assert!(!decoded.migrated);
        assert_eq!(decoded.value, store);

        // Empty store round-trip.
        let empty = TofuCertStore::new();
        let empty_toml = empty
            .to_toml_string(Path::new("trusted_certs.toml"))
            .expect("empty toml");
        let empty_decoded =
            TofuCertStore::from_toml_str(&empty_toml, Path::new("trusted_certs.toml"))
                .expect("empty roundtrip");
        assert!(empty_decoded.value.is_empty());

        // Duplicate normalized endpoints rejected in TOML.
        let dup_toml_cases = [
            format!(
                "schema_version = 1\n[entries.\"Example.COM:64738\"]\nsha256_hex = \"{SHA256_A}\"\n[entries.\"example.com:64738\"]\nsha256_hex = \"{SHA256_B}\"\n"
            ),
            format!(
                "schema_version = 1\n[entries.\"[2001:0DB8::1]:64738\"]\nsha256_hex = \"{SHA256_A}\"\n[entries.\"[2001:db8::1]:64738\"]\nsha256_hex = \"{SHA256_B}\"\n"
            ),
            format!(
                "schema_version = 1\n[entries.\"example.com:064738\"]\nsha256_hex = \"{SHA256_A}\"\n[entries.\"example.com:64738\"]\nsha256_hex = \"{SHA256_B}\"\n"
            ),
        ];
        for dup in dup_toml_cases {
            let err = TofuCertStore::from_toml_str(&dup, Path::new("trusted_certs.toml"))
                .expect_err(&format!("duplicate TOML endpoint must fail: {dup}"));
            assert!(matches!(err, EmumbleError::ConfigParse { .. }));
        }

        // Exact and normalized duplicate endpoints rejected in JSON.
        let dup_json_cases = [
            format!(
                r#"{{"schema_version":1,"entries":{{"example.com:64738":{{"sha256_hex":"{SHA256_A}"}},"example.com:64738":{{"sha256_hex":"{SHA256_B}"}}}}}}"#
            ),
            format!(
                r#"{{"schema_version":1,"entries":{{"Example.COM:64738":{{"sha256_hex":"{SHA256_A}"}},"example.com:64738":{{"sha256_hex":"{SHA256_B}"}}}}}}"#
            ),
        ];
        for dup in dup_json_cases {
            assert!(
                serde_json::from_str::<TofuCertStore>(&dup).is_err(),
                "duplicate JSON endpoint must fail: {dup}"
            );
        }
    }

    #[test]
    fn lookup_trust_new_touch_replace_remove_and_summary() {
        let mut store = TofuCertStore::new();
        let ep = ServerEndpointKey::new("Voice.Example.COM", 64738).expect("ep");
        let raw_unnormalized_ep = ServerEndpointKey {
            host: "  VOICE.example.com ".to_owned(),
            port: 64738,
        };

        // Malformed actual_sha256 rejected even when endpoint is unknown.
        assert!(matches!(
            store.lookup(&ep, "not-a-hash"),
            Err(EmumbleError::Validation(_))
        ));
        assert_eq!(
            store.lookup(&ep, SHA256_A).expect("unknown"),
            TofuLookup::Unknown
        );

        let cert_a = TrustedServerCert::new(
            &colon_format(SHA256_A),
            Some(SHA1_A),
            Some("CN=voice".to_owned()),
            Some("CN=issuer".to_owned()),
            Some("2026-01-01".to_owned()),
            Some("2027-01-01".to_owned()),
            1000,
        )
        .expect("cert a");
        let summary = cert_a.to_summary();
        assert_eq!(
            TrustedServerCert::from_summary(&summary, 1000).expect("from_summary"),
            cert_a
        );

        store
            .trust_new(raw_unnormalized_ep.clone(), cert_a.clone())
            .expect("trust_new");
        assert_eq!(store.len(), 1);
        assert_eq!(
            store.lookup(&ep, &colon_format(SHA256_A)).expect("match"),
            TofuLookup::Matched(cert_a.clone())
        );

        // Idempotent trust_new on matching hash preserves first_seen and takes max last_seen.
        let mut cert_a_later = cert_a.clone();
        cert_a_later.first_seen_unix = 9999;
        cert_a_later.last_seen_unix = 2500;
        store
            .trust_new(ep.clone(), cert_a_later)
            .expect("idempotent trust");
        let after_idem = store.get(&ep).expect("present");
        assert_eq!(after_idem.first_seen_unix, 1000);
        assert_eq!(after_idem.last_seen_unix, 2500);

        // Mismatch lookup and trust_new never overwrite pinned cert.
        let before = store.clone();
        let mismatch = store.lookup(&ep, SHA256_B).expect("mismatch lookup");
        assert!(matches!(
            mismatch,
            TofuLookup::Mismatch { ref actual_sha256, .. } if actual_sha256 == SHA256_B
        ));
        assert_eq!(store, before);

        let cert_b =
            TrustedServerCert::new(SHA256_B, None, None, None, None, None, 3000).expect("cert b");
        assert!(matches!(
            store.trust_new(ep.clone(), cert_b.clone()),
            Err(EmumbleError::Validation(_))
        ));
        assert_eq!(store, before);

        // touch_last_seen preserves first_seen_unix and errors NotFound for unknown endpoint.
        store
            .touch_last_seen(&raw_unnormalized_ep, 4000)
            .expect("touch");
        assert_eq!(store.get(&ep).expect("present").first_seen_unix, 1000);
        assert_eq!(store.get(&ep).expect("present").last_seen_unix, 4000);
        let unknown_ep = ServerEndpointKey::new("unknown.test", 64738).expect("unknown");
        assert!(matches!(
            store.touch_last_seen(&unknown_ep, 4000),
            Err(EmumbleError::NotFound(_))
        ));

        // replace_trusted explicitly updates and returns old record.
        let old = store
            .replace_trusted(ep.clone(), cert_b.clone())
            .expect("replace")
            .expect("had previous");
        assert_eq!(old.sha256_hex, SHA256_A);
        assert_eq!(store.get(&ep), Some(&cert_b));
        assert_eq!(store.iter().count(), 1);

        // remove returns entry.
        assert_eq!(store.remove(&ep), Some(cert_b));
        assert!(store.is_empty());

        // Invalid struct-literal endpoint handled safely.
        let invalid_ep = ServerEndpointKey {
            host: "bad host".to_owned(),
            port: 0,
        };
        assert_eq!(store.get(&invalid_ep), None);
        assert_eq!(store.remove(&invalid_ep), None);
        assert!(store.lookup(&invalid_ep, SHA256_A).is_err());
    }

    #[test]
    fn schema_migration_future_version_unknown_fields_and_persistence() {
        let v0 = format!(
            "[entries.\"example.com:64738\"]\nsha256_hex = \"{}\"\nfuture_field = 123\n",
            colon_format(SHA256_A)
        );
        let loaded = TofuCertStore::from_toml_str(&v0, Path::new("trusted_certs.toml"))
            .expect("v0 tofu migrates");
        assert!(loaded.migrated);
        assert_eq!(loaded.source_version, 0);
        assert_eq!(loaded.value.schema_version(), CURRENT_SCHEMA_VERSION);
        let ep = ServerEndpointKey::new("example.com", 64738).expect("ep");
        assert_eq!(loaded.value.get(&ep).expect("entry").sha256_hex, SHA256_A);

        let err =
            TofuCertStore::from_toml_str("schema_version = 2\n", Path::new("trusted_certs.toml"))
                .expect_err("future version must fail");
        assert!(matches!(
            err,
            EmumbleError::UnsupportedSchemaVersion {
                found: 2,
                max_supported: CURRENT_SCHEMA_VERSION
            }
        ));

        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("trusted_certs.toml");
        loaded.value.save_to_path(&path).expect("save tofu");
        let reloaded = TofuCertStore::load_from_path(&path).expect("reload tofu");
        assert!(reloaded.existed);
        assert!(!reloaded.migrated);
        assert_eq!(reloaded.value, loaded.value);
    }
}
