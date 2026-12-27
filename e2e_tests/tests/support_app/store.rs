use emumble_core::config::CURRENT_SCHEMA_VERSION;
use emumble_core::config::bookmarks::ServerBookmark;
use emumble_core::config::identity::ClientIdentityMeta;
use emumble_core::config::tofu::TrustedServerCert;
use emumble_core::error::EmumbleError;
use emumble_core::ids::{IdentityId, ServerEndpointKey, ServerId};
use emumble_core::paths::AppPaths;
use emumble_core::store::ConfigStore;

// ---------------------------------------------------------------------------
// ConfigStore Bookmark, TOFU, and Identity Adapters
// ---------------------------------------------------------------------------

fn current_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after UNIX epoch")
        .as_secs() as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TofuLookupOutcome {
    Unknown,
    Matched,
    Mismatch { expected_sha256: String },
}

pub fn open_store(paths: AppPaths) -> Result<ConfigStore, EmumbleError> {
    ConfigStore::open(paths)
}

pub fn schema_version_const() -> u32 {
    CURRENT_SCHEMA_VERSION
}

pub fn new_bookmark(
    label: &str,
    host: &str,
    port: u16,
    username: &str,
    password: Option<&str>,
    access_tokens: Vec<String>,
    identity_id: Option<IdentityId>,
) -> ServerBookmark {
    ServerBookmark {
        id: ServerId::new_v4(),
        label: label.to_string(),
        host: host.to_string(),
        port,
        username: username.to_string(),
        password: password.map(ToOwned::to_owned),
        saved_credentials: Vec::new(),
        access_tokens,
        identity_id,
        auto_connect: false,
        last_channel: None,
    }
}

pub fn bookmark_id(b: &ServerBookmark) -> ServerId {
    b.id.clone()
}

pub fn bookmark_identity_id(b: &ServerBookmark) -> Option<&IdentityId> {
    b.identity_id.as_ref()
}

pub fn bookmark_label(b: &ServerBookmark) -> &str {
    &b.label
}

pub fn bookmark_host(b: &ServerBookmark) -> &str {
    &b.host
}

pub fn bookmark_set_label_and_host(b: &mut ServerBookmark, label: &str, host: &str) {
    b.label = label.to_string();
    b.host = host.to_string();
}

pub fn store_add_bookmark(
    store: &mut ConfigStore,
    bookmark: ServerBookmark,
) -> Result<(), EmumbleError> {
    store.add_bookmark(bookmark)?;
    store.save_bookmarks()
}

pub fn store_update_bookmark(
    store: &mut ConfigStore,
    bookmark: ServerBookmark,
) -> Result<(), EmumbleError> {
    store.update_bookmark(bookmark)?;
    store.save_bookmarks()
}

pub fn store_reorder_bookmarks(
    store: &mut ConfigStore,
    order: &[ServerId],
) -> Result<(), EmumbleError> {
    store.reorder_bookmarks(order)?;
    store.save_bookmarks()
}

pub fn store_remove_bookmark(store: &mut ConfigStore, id: &ServerId) -> Result<(), EmumbleError> {
    store.remove_bookmark(id)?;
    store.save_bookmarks()
}

pub fn store_bookmarks(store: &ConfigStore) -> Vec<ServerBookmark> {
    store.bookmarks().to_vec()
}

pub fn new_trusted_cert(
    sha256_hex: &str,
    sha1_hex: Option<&str>,
    subject: Option<&str>,
    issuer: Option<&str>,
) -> TrustedServerCert {
    TrustedServerCert::new(
        sha256_hex,
        sha1_hex,
        subject.map(ToOwned::to_owned),
        issuer.map(ToOwned::to_owned),
        Some("2026-01-01T00:00:00Z".to_string()),
        Some("2027-01-01T00:00:00Z".to_string()),
        1_700_000_000,
    )
    .expect("valid trusted server cert")
}

pub fn store_lookup_tofu(
    store: &mut ConfigStore,
    endpoint: &ServerEndpointKey,
    presented_sha256_hex: &str,
) -> Result<TofuLookupOutcome, EmumbleError> {
    use emumble_core::config::tofu::TofuLookup;
    match store.verify_trusted_cert(endpoint, presented_sha256_hex)? {
        TofuLookup::Unknown => Ok(TofuLookupOutcome::Unknown),
        TofuLookup::Matched(_) => Ok(TofuLookupOutcome::Matched),
        TofuLookup::Mismatch { expected, .. } => Ok(TofuLookupOutcome::Mismatch {
            expected_sha256: expected.sha256_hex,
        }),
    }
}

pub fn store_trust_cert(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    cert: TrustedServerCert,
) -> Result<(), EmumbleError> {
    store.trust_server_cert(endpoint, cert)?;
    store.save_trusted_certs()
}

pub fn store_replace_trusted_cert(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    cert: TrustedServerCert,
) -> Result<(), EmumbleError> {
    store.replace_trusted_cert(endpoint, cert)?;
    store.save_trusted_certs()
}

pub fn store_trusted_cert_timestamps(
    store: &ConfigStore,
    endpoint: &ServerEndpointKey,
) -> Option<(i64, i64)> {
    store
        .trusted_cert(endpoint)
        .map(|cert| (cert.first_seen_unix, cert.last_seen_unix))
}

pub fn make_identity_id(raw: &str) -> Result<IdentityId, EmumbleError> {
    IdentityId::parse(raw)
}

pub fn store_create_managed_identity(
    store: &mut ConfigStore,
    id: IdentityId,
    label: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<ClientIdentityMeta, EmumbleError> {
    use emumble_core::config::identity::{IdentityFormat, IdentityImportRequest, IdentityMaterial};
    let format = match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "pem" => IdentityFormat::Pem,
        "p12" | "pfx" | "pkcs12" => IdentityFormat::Pkcs12,
        other => {
            return Err(EmumbleError::validation(format!(
                "unsupported identity format extension '{other}'"
            )));
        }
    };
    let material = IdentityMaterial::new(bytes.to_vec(), None)?;
    store.import_identity(IdentityImportRequest {
        id,
        label: label.to_string(),
        common_name: None,
        format,
        material,
        created_at_unix: current_unix_secs(),
    })
}

pub fn store_read_identity_bytes(
    store: &ConfigStore,
    id: &IdentityId,
) -> Result<Vec<u8>, EmumbleError> {
    store.read_identity_bytes(id)
}

pub fn store_list_identities(store: &ConfigStore) -> Vec<ClientIdentityMeta> {
    store.identities().to_vec()
}
