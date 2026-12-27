use serde::{Deserialize, Serialize};

/// Compile-time version of the running application.
///
/// Release CI/CD sets `EMUMBLE_RELEASE_VERSION` from the release tag; local
/// builds fall back to the workspace package version.
pub const APP_VERSION: &str = match option_env!("EMUMBLE_RELEASE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Lifecycle phase of an update check or installation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhaseDto {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Installed,
    Failed,
}

/// User-facing update state shared between the backend and the settings panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatusDto {
    pub phase: UpdatePhaseDto,
    pub current_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Default for UpdateStatusDto {
    fn default() -> Self {
        Self {
            phase: UpdatePhaseDto::Idle,
            current_version: APP_VERSION.to_owned(),
            latest_version: None,
            release_url: None,
            asset_name: None,
            message: None,
        }
    }
}

impl UpdateStatusDto {
    pub fn checking() -> Self {
        Self {
            phase: UpdatePhaseDto::Checking,
            message: Some("Checking GitHub Releases for the latest version...".to_owned()),
            ..Self::default()
        }
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            phase: UpdatePhaseDto::Failed,
            message: Some(message.into()),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_status_defaults_and_roundtrips() {
        let status = UpdateStatusDto::default();
        assert_eq!(status.phase, UpdatePhaseDto::Idle);
        assert_eq!(status.current_version, APP_VERSION);
        assert!(status.latest_version.is_none());

        let checking = UpdateStatusDto::checking();
        assert_eq!(checking.phase, UpdatePhaseDto::Checking);
        assert!(checking.message.is_some());

        let available = UpdateStatusDto {
            phase: UpdatePhaseDto::Available,
            current_version: "0.1.0".to_owned(),
            latest_version: Some("0.2.0".to_owned()),
            release_url: Some(
                "https://github.com/LuizSSampaio/emumble/releases/tag/v0.2.0".to_owned(),
            ),
            asset_name: Some("emumble-linux-x64".to_owned()),
            message: Some("Update available".to_owned()),
        };
        let json = serde_json::to_string(&available).expect("serialize");
        let decoded: UpdateStatusDto = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, available);

        let failed = UpdateStatusDto::failed("network down");
        assert_eq!(failed.phase, UpdatePhaseDto::Failed);
        assert_eq!(failed.message.as_deref(), Some("network down"));
    }
}
