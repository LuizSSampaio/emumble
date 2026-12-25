use emumble_core::config::{
    ClientIdentityMeta, IdentityFormat, IdentityImportRequest, IdentityMaterial,
    managed_relative_path,
};
use emumble_core::{ConfigStore, IdentityId, Result};

use super::env::current_unix_secs;

// ---------------------------------------------------------------------------
// Client Identities Adapter (F14)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityKind {
    Pem,
    P12,
}

impl From<IdentityKind> for IdentityFormat {
    fn from(kind: IdentityKind) -> Self {
        match kind {
            IdentityKind::Pem => IdentityFormat::Pem,
            IdentityKind::P12 => IdentityFormat::Pkcs12,
        }
    }
}

pub fn store_managed_identity(
    store: &mut ConfigStore,
    id: IdentityId,
    label: &str,
    kind: IdentityKind,
    bytes: &[u8],
    passphrase: Option<&str>,
) -> Result<ClientIdentityMeta> {
    let material = IdentityMaterial::new(bytes.to_vec(), passphrase.map(str::to_owned))?;
    store.import_identity(IdentityImportRequest {
        id,
        label: label.to_owned(),
        common_name: None,
        format: kind.into(),
        material,
        created_at_unix: current_unix_secs(),
    })
}

pub fn register_identity_meta(
    store: &mut ConfigStore,
    id: IdentityId,
    label: &str,
    kind: IdentityKind,
    sha1_hex: &str,
    sha256_hex: &str,
) -> Result<()> {
    let format: IdentityFormat = kind.into();
    let relative_path = managed_relative_path(&id, format);
    store.register_identity(ClientIdentityMeta {
        id,
        label: label.to_owned(),
        common_name: None,
        sha1_hex: sha1_hex.to_owned(),
        sha256_hex: sha256_hex.to_owned(),
        format,
        relative_path,
        created_at_unix: current_unix_secs(),
        has_passphrase: false,
    })
}

pub fn list_identities(store: &ConfigStore) -> &[ClientIdentityMeta] {
    store.identities()
}

pub fn get_identity<'a>(store: &'a ConfigStore, id: &IdentityId) -> Option<&'a ClientIdentityMeta> {
    store.identities().iter().find(|meta| &meta.id == id)
}

pub fn read_identity_bytes(store: &ConfigStore, id: &IdentityId) -> Result<Vec<u8>> {
    store.read_identity_bytes(id)
}

pub fn update_identity_label(
    store: &mut ConfigStore,
    id: &IdentityId,
    new_label: &str,
) -> Result<()> {
    store.rename_identity(id, new_label)
}

pub fn delete_identity(store: &mut ConfigStore, id: &IdentityId) -> Result<()> {
    store.remove_identity(id).map(|_| ())
}
