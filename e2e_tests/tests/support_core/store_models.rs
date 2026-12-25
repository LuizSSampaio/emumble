use std::path::PathBuf;

use emumble_core::{
    AppEvent, AppPaths, BackendCommand, ConfigStore, IdentityId, Result, ServerEndpointKey,
    ServerId, TrustedServerCertSummary, UserKey, UserOverrideKey,
};

// ---------------------------------------------------------------------------
// Frozen M1 ID & Event Constructors
// ---------------------------------------------------------------------------

pub fn parse_server_id(raw: &str) -> Result<ServerId> {
    ServerId::parse(raw)
}

pub fn parse_identity_id(raw: &str) -> Result<IdentityId> {
    IdentityId::parse(raw)
}

pub fn user_key_cert_hash(hex: &str) -> Result<UserKey> {
    UserKey::cert_hash(hex)
}

pub fn user_key_name(name: &str) -> Result<UserKey> {
    UserKey::name(name)
}

pub fn user_override_key(server_id: ServerId, user: UserKey) -> UserOverrideKey {
    UserOverrideKey::new(server_id, user)
}

pub fn managed_identity_path(paths: &AppPaths, id: &IdentityId, ext: &str) -> Result<PathBuf> {
    Ok(paths.managed_identity_path(id, ext))
}

pub fn make_backend_connect(
    bookmark_id: Option<ServerId>,
    endpoint: ServerEndpointKey,
    username: &str,
    password: Option<&str>,
    identity_id: Option<IdentityId>,
) -> BackendCommand {
    BackendCommand::Connect {
        bookmark_id,
        endpoint,
        username: username.to_owned(),
        password: password.map(str::to_owned),
        identity_id,
    }
}

pub fn make_tofu_challenge(
    endpoint: ServerEndpointKey,
    sha256_hex: &str,
    previous_sha256: Option<&str>,
) -> AppEvent {
    AppEvent::TofuChallenge {
        endpoint,
        cert: TrustedServerCertSummary {
            sha256_hex: sha256_hex.to_owned(),
            sha1_hex: Some("a94a8fe5ccb19ba61c4c0873d391e987982fbbd3".to_owned()),
            subject: Some("CN=voice.example.org".to_owned()),
            issuer: Some("CN=voice.example.org".to_owned()),
            valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
            valid_until: Some("2027-01-01T00:00:00Z".to_owned()),
        },
        previous_sha256: previous_sha256.map(str::to_owned),
    }
}

// ---------------------------------------------------------------------------
// ConfigStore Lifecycle & Save Helpers
// ---------------------------------------------------------------------------

pub fn open_store(paths: AppPaths) -> Result<ConfigStore> {
    ConfigStore::open(paths)
}

pub fn save_all(store: &ConfigStore) -> Result<()> {
    store.save_all()
}

pub fn save_config(store: &ConfigStore) -> Result<()> {
    store.save_config()
}

pub fn save_bookmarks(store: &ConfigStore) -> Result<()> {
    store.save_bookmarks()
}

pub fn save_trusted_certs(store: &ConfigStore) -> Result<()> {
    store.save_trusted_certs()
}

pub fn save_identities(store: &ConfigStore) -> Result<()> {
    store.save_identities()
}

pub fn save_user_overrides(store: &ConfigStore) -> Result<()> {
    store.save_user_overrides()
}
