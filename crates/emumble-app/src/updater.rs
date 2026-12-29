//! GitHub Releases update checks and self-update installation for Linux and Windows.

mod error;
mod http;
mod install;
mod release;
mod service;
mod version;

#[cfg(test)]
mod tests;

pub use error::UpdateError;
pub use http::{HttpResponse, HttpsHttpClient, UpdateHttp, parse_http_response};
pub use install::{
    APPLY_UPDATE_FLAG, ApplyUpdateArgs, UpdatePlatform, apply_update_from_file,
    install_update_bytes, parse_apply_update_args,
};
pub use release::{ReleaseAsset, ReleaseInfo, parse_github_release, select_asset};
pub use service::{
    ASSET_MAX_BYTES, GITHUB_LATEST_RELEASE_URL, RELEASE_JSON_MAX_BYTES, UpdateCheck, UpdateService,
};
pub use version::ReleaseVersion;
