use std::path::Path;

use emumble_core::config::{TofuLookup, TrustedServerCert};
use emumble_core::{ConfigStore, EmumbleError, Result, ServerEndpointKey};

use super::disk_doc::{DiskDoc, read_disk_doc, write_disk_doc};
use super::env::current_unix_secs;

// ---------------------------------------------------------------------------
// TOFU Trusted Server Certs Adapter (F13)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TofuOutcome {
    Unknown,
    Matched,
    Mismatch { expected_sha256: String },
}

#[derive(Debug, Clone)]
pub struct TofuCertInput<'a> {
    pub sha256_hex: &'a str,
    pub sha1_hex: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub issuer: Option<&'a str>,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
}

pub fn tofu_verify(
    store: &mut ConfigStore,
    endpoint: &ServerEndpointKey,
    presented_sha256: &str,
) -> Result<TofuOutcome> {
    match store.verify_trusted_cert(endpoint, presented_sha256)? {
        TofuLookup::Unknown => Ok(TofuOutcome::Unknown),
        TofuLookup::Matched(_) => Ok(TofuOutcome::Matched),
        TofuLookup::Mismatch { expected, .. } => Ok(TofuOutcome::Mismatch {
            expected_sha256: expected.sha256_hex,
        }),
    }
}

pub fn tofu_trust_first(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    input: TofuCertInput<'_>,
) -> Result<()> {
    let cert = TrustedServerCert::new(
        input.sha256_hex,
        input.sha1_hex,
        input.subject.map(str::to_owned),
        input.issuer.map(str::to_owned),
        input.valid_from.map(str::to_owned),
        input.valid_until.map(str::to_owned),
        current_unix_secs(),
    )?;
    store.trust_server_cert(endpoint, cert)
}

pub fn tofu_replace_trusted(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    input: TofuCertInput<'_>,
) -> Result<()> {
    let cert = TrustedServerCert::new(
        input.sha256_hex,
        input.sha1_hex,
        input.subject.map(str::to_owned),
        input.issuer.map(str::to_owned),
        input.valid_from.map(str::to_owned),
        input.valid_until.map(str::to_owned),
        current_unix_secs(),
    )?;
    store.replace_trusted_cert(endpoint, cert).map(|_| ())
}

pub fn tofu_get<'a>(
    store: &'a ConfigStore,
    endpoint: &ServerEndpointKey,
) -> Option<&'a TrustedServerCert> {
    store.trusted_cert(endpoint)
}

pub fn tofu_remove(store: &mut ConfigStore, endpoint: &ServerEndpointKey) -> Result<()> {
    store
        .remove_trusted_cert(endpoint)
        .map(|_| ())
        .ok_or_else(|| EmumbleError::not_found(format!("trusted cert '{endpoint}'")))
}

fn json_backdate_ts(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
    old_iso: &str,
    old_unix: i64,
) -> bool {
    for k in keys {
        if let Some(existing) = obj.get_mut(*k) {
            match existing {
                serde_json::Value::String(_) => {
                    *existing = serde_json::Value::String(old_iso.to_owned());
                    return true;
                }
                serde_json::Value::Number(_) => {
                    *existing = serde_json::json!(old_unix);
                    return true;
                }
                _ => {}
            }
        }
    }
    for val in obj.values_mut() {
        match val {
            serde_json::Value::Object(child) => {
                if json_backdate_ts(child, keys, old_iso, old_unix) {
                    return true;
                }
            }
            serde_json::Value::Array(arr) => {
                for elem in arr {
                    if let serde_json::Value::Object(child) = elem
                        && json_backdate_ts(child, keys, old_iso, old_unix)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn toml_backdate_ts(tbl: &mut toml::Table, keys: &[&str], old_iso: &str, old_unix: i64) -> bool {
    for k in keys {
        if let Some(existing) = tbl.get_mut(*k) {
            match existing {
                toml::Value::String(_) => {
                    *existing = toml::Value::String(old_iso.to_owned());
                    return true;
                }
                toml::Value::Integer(_) => {
                    *existing = toml::Value::Integer(old_unix);
                    return true;
                }
                toml::Value::Datetime(dt) => {
                    if let Ok(parsed) = old_iso.parse::<toml::value::Datetime>() {
                        *dt = parsed;
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    for (_key, val) in tbl.iter_mut() {
        match val {
            toml::Value::Table(child) => {
                if toml_backdate_ts(child, keys, old_iso, old_unix) {
                    return true;
                }
            }
            toml::Value::Array(arr) => {
                for elem in arr {
                    if let toml::Value::Table(child) = elem
                        && toml_backdate_ts(child, keys, old_iso, old_unix)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Seeds `first_seen_unix` and `last_seen_unix` on disk for a stored TOFU record to an older timestamp
/// so tests can verify `last_seen_unix` advances on match while `first_seen_unix` stays unchanged without sleeping.
pub fn backdate_tofu_timestamps_on_disk(path: &Path, old_iso: &str, old_unix: i64) {
    let mut doc = read_disk_doc(path);
    for keys in [
        &["first_seen_unix", "first_seen", "first_seen_at"][..],
        &["last_seen_unix", "last_seen", "last_seen_at"][..],
    ] {
        let updated = match &mut doc {
            DiskDoc::Json(serde_json::Value::Object(map)) => {
                json_backdate_ts(map, keys, old_iso, old_unix)
            }
            DiskDoc::Toml(tbl) => toml_backdate_ts(tbl, keys, old_iso, old_unix),
            _ => panic!("expected root object/table in {}", path.display()),
        };
        assert!(
            updated,
            "expected timestamp field {:?} in {}",
            keys,
            path.display()
        );
    }
    write_disk_doc(path, &doc);
}
