use serde::Deserialize;

use super::{ReleaseVersion, UpdateError, UpdatePlatform};

/// One downloadable asset attached to a GitHub release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: Option<u64>,
    pub digest: Option<String>,
}

impl ReleaseAsset {
    pub fn expected_sha256(&self) -> Result<Option<Vec<u8>>, UpdateError> {
        let Some(digest) = self.digest.as_deref().filter(|d| !d.is_empty()) else {
            return Ok(None);
        };
        let Some(hex_part) = digest.strip_prefix("sha256:") else {
            return Err(UpdateError::Parse(format!(
                "unsupported asset digest for {}",
                self.name
            )));
        };
        let bytes = hex::decode(hex_part)
            .map_err(|_| UpdateError::Parse(format!("invalid SHA-256 digest for {}", self.name)))?;
        if bytes.len() != 32 {
            return Err(UpdateError::Parse(format!(
                "invalid SHA-256 digest length for {}",
                self.name
            )));
        }
        Ok(Some(bytes))
    }
}

/// Parsed GitHub latest-release metadata relevant to updating.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub version_parsed: ReleaseVersion,
    pub html_url: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    digest: Option<String>,
}

/// Parses the GitHub `/releases/latest` JSON response.
pub fn parse_github_release(json: &str) -> Result<ReleaseInfo, UpdateError> {
    let release: GithubRelease =
        serde_json::from_str(json).map_err(|e| UpdateError::Parse(e.to_string()))?;
    let tag_name = release.tag_name.trim().to_owned();
    if tag_name.is_empty() {
        return Err(UpdateError::Parse("release tag_name is empty".to_owned()));
    }
    let version_parsed = ReleaseVersion::parse(&tag_name)?;
    let version = tag_name
        .strip_prefix('v')
        .or_else(|| tag_name.strip_prefix('V'))
        .unwrap_or(&tag_name)
        .to_owned();
    let assets = release
        .assets
        .into_iter()
        .filter(|asset| {
            !asset.name.trim().is_empty() && !asset.browser_download_url.trim().is_empty()
        })
        .map(|asset| ReleaseAsset {
            name: asset.name,
            download_url: asset.browser_download_url,
            size: asset.size,
            digest: asset.digest.filter(|d| !d.trim().is_empty()),
        })
        .collect();
    Ok(ReleaseInfo {
        tag_name,
        version,
        version_parsed,
        html_url: release.html_url.filter(|u| !u.trim().is_empty()),
        assets,
    })
}

/// Selects the raw executable asset for the target platform.
pub fn select_asset(
    assets: &[ReleaseAsset],
    platform: UpdatePlatform,
) -> Result<&ReleaseAsset, UpdateError> {
    let selected = assets.iter().find(|asset| match platform {
        UpdatePlatform::Linux => is_linux_raw_asset(&asset.name),
        UpdatePlatform::Windows => is_windows_raw_asset(&asset.name),
    });
    selected.ok_or_else(|| {
        UpdateError::NoAsset(format!(
            "no raw {} executable in release assets",
            platform.label()
        ))
    })
}

pub(super) fn is_linux_raw_asset(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if !(lower.contains("linux") && (lower.contains("x64") || lower.contains("x86_64"))) {
        return false;
    }
    !(lower.ends_with(".appimage")
        || lower.ends_with(".deb")
        || lower.ends_with(".rpm")
        || lower.ends_with(".zip")
        || lower.ends_with(".tar.gz")
        || lower.ends_with(".sha256"))
}

pub(super) fn is_windows_raw_asset(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.ends_with(".exe")
        && !lower.contains("setup")
        && lower.contains("windows")
        && (lower.contains("x64") || lower.contains("x86_64"))
}
