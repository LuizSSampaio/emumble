use serde::{Deserialize, Serialize};

use crate::config::IdentityFormat;
use crate::ids::IdentityId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientCertAlgorithmDto {
    EcdsaP256,
    Rsa2048,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityFormatDto {
    Pem,
    Pkcs12,
}

impl From<IdentityFormat> for IdentityFormatDto {
    fn from(fmt: IdentityFormat) -> Self {
        match fmt {
            IdentityFormat::Pem => Self::Pem,
            IdentityFormat::Pkcs12 => Self::Pkcs12,
        }
    }
}

impl From<IdentityFormatDto> for IdentityFormat {
    fn from(fmt: IdentityFormatDto) -> Self {
        match fmt {
            IdentityFormatDto::Pem => Self::Pem,
            IdentityFormatDto::Pkcs12 => Self::Pkcs12,
        }
    }
}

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
