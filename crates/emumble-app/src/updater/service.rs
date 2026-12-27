use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use emumble_core::APP_VERSION;
use sha2::{Digest, Sha256};

use super::{
    HttpResponse, HttpsHttpClient, ReleaseAsset, ReleaseVersion, UpdateError, UpdateHttp,
    UpdatePlatform, install_update_bytes, parse_github_release, select_asset,
};

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/LuizSSampaio/emumble/releases/latest";
pub const RELEASE_JSON_MAX_BYTES: usize = 1024 * 1024;
pub const ASSET_MAX_BYTES: usize = 256 * 1024 * 1024;

/// Result of comparing the running version against the latest GitHub release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateCheck {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: Option<String>,
    pub asset: Option<ReleaseAsset>,
}

/// Checks GitHub Releases and installs newer Linux/Windows executables.
pub struct UpdateService {
    current_version: String,
    platform: Option<UpdatePlatform>,
    platform_error: Option<String>,
    executable_path: PathBuf,
    http: Arc<dyn UpdateHttp>,
    api_url: String,
    busy: AtomicBool,
}

impl UpdateService {
    pub fn new(
        current_version: impl Into<String>,
        platform: UpdatePlatform,
        executable_path: impl Into<PathBuf>,
        http: Arc<dyn UpdateHttp>,
        api_url: impl Into<String>,
    ) -> Self {
        Self {
            current_version: current_version.into(),
            platform: Some(platform),
            platform_error: None,
            executable_path: executable_path.into(),
            http,
            api_url: api_url.into(),
            busy: AtomicBool::new(false),
        }
    }

    pub fn live() -> Self {
        let executable_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("emumble"));
        match UpdatePlatform::current() {
            Ok(platform) => Self::new(
                APP_VERSION,
                platform,
                executable_path,
                Arc::new(HttpsHttpClient),
                GITHUB_LATEST_RELEASE_URL,
            ),
            Err(err) => Self {
                current_version: APP_VERSION.to_owned(),
                platform: None,
                platform_error: Some(err.to_string()),
                executable_path,
                http: Arc::new(HttpsHttpClient),
                api_url: GITHUB_LATEST_RELEASE_URL.to_owned(),
                busy: AtomicBool::new(false),
            },
        }
    }

    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    pub fn try_acquire(&self) -> bool {
        self.busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn release(&self) {
        self.busy.store(false, Ordering::Release);
    }

    fn platform(&self) -> Result<UpdatePlatform, UpdateError> {
        self.platform.ok_or_else(|| {
            UpdateError::UnsupportedPlatform(
                self.platform_error
                    .clone()
                    .unwrap_or_else(|| "only Linux and Windows are supported".to_owned()),
            )
        })
    }

    async fn get_checked(&self, url: &str, max_bytes: usize) -> Result<HttpResponse, UpdateError> {
        let response = self.http.get(url.to_owned(), max_bytes).await?;
        if !(200..300).contains(&response.status) {
            return Err(UpdateError::Http(format!(
                "server returned HTTP {}",
                response.status
            )));
        }
        Ok(response)
    }

    pub async fn check(&self) -> Result<UpdateCheck, UpdateError> {
        let platform = self.platform()?;
        let current = ReleaseVersion::parse(&self.current_version)?;
        let response = self
            .get_checked(&self.api_url, RELEASE_JSON_MAX_BYTES)
            .await?;
        let text = String::from_utf8(response.body)
            .map_err(|_| UpdateError::Parse("release response is not UTF-8".to_owned()))?;
        let release = parse_github_release(&text)?;
        let update_available = release.version_parsed.is_newer_than(&current);
        let asset = if update_available {
            Some(select_asset(&release.assets, platform)?.clone())
        } else {
            None
        };
        Ok(UpdateCheck {
            current_version: self.current_version.clone(),
            latest_version: release.version,
            update_available,
            release_url: release.html_url,
            asset,
        })
    }

    pub async fn install(&self, check: &UpdateCheck) -> Result<String, UpdateError> {
        let platform = self.platform()?;
        let asset = check
            .asset
            .as_ref()
            .ok_or_else(|| UpdateError::NoAsset("no update asset available".to_owned()))?;
        ensure_https_url(&asset.download_url)?;
        if asset.size.is_some_and(|size| size > ASSET_MAX_BYTES as u64) {
            return Err(UpdateError::Http(
                "release asset exceeds size limit".to_owned(),
            ));
        }
        let response = self
            .get_checked(&asset.download_url, ASSET_MAX_BYTES)
            .await?;
        if response.body.is_empty() {
            return Err(UpdateError::Io("downloaded update is empty".to_owned()));
        }
        if let Some(expected_size) = asset.size
            && response.body.len() as u64 != expected_size
        {
            return Err(UpdateError::Http(format!(
                "downloaded size {} does not match expected {expected_size}",
                response.body.len()
            )));
        }
        if let Some(expected) = asset.expected_sha256()? {
            let actual = Sha256::digest(&response.body);
            if actual.as_slice() != expected.as_slice() {
                return Err(UpdateError::Checksum("SHA-256 digest mismatch".to_owned()));
            }
        }
        install_update_bytes(&self.executable_path, &response.body, platform)?;
        Ok(check.latest_version.clone())
    }
}

fn ensure_https_url(raw: &str) -> Result<(), UpdateError> {
    let parsed =
        url::Url::parse(raw).map_err(|e| UpdateError::Http(format!("invalid release URL: {e}")))?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(UpdateError::Http(
            "release URLs must use https://".to_owned(),
        ));
    }
    Ok(())
}
