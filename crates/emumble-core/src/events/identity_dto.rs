use serde::{Deserialize, Serialize};

use crate::config::{ClientIdentityMeta, IdentityFormat};
use crate::ids::IdentityId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientCertAlgorithmDto {
    EcdsaP256,
    Rsa2048,
}

/// Alias for [`IdentityFormat`] eliminating the redundant mirror enum.
pub type IdentityFormatDto = IdentityFormat;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientIdentitySummary {
    pub id: IdentityId,
    pub label: String,
    pub common_name: Option<String>,
    pub sha1_hex: String,
    pub sha256_hex: String,
    pub format: IdentityFormatDto,
    pub has_passphrase: bool,
}

impl From<&ClientIdentityMeta> for ClientIdentitySummary {
    fn from(meta: &ClientIdentityMeta) -> Self {
        Self {
            id: meta.id.clone(),
            label: meta.label.clone(),
            common_name: meta.common_name.clone(),
            sha1_hex: meta.sha1_hex.clone(),
            sha256_hex: meta.sha256_hex.clone(),
            format: meta.format,
            has_passphrase: meta.has_passphrase,
        }
    }
}
