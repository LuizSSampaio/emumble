use std::ffi::OsString;

use super::validation::{env_path, join_platform};
use super::{APP_DIR_NAME, AppPaths, TargetPlatform};
use crate::error::{EmumbleError, Result};

pub(super) fn resolve_windows(env: impl Fn(&str) -> Option<OsString>) -> Result<AppPaths> {
    let userprofile = env_path(&env, "USERPROFILE", TargetPlatform::Windows);
    let roaming_base = env_path(&env, "APPDATA", TargetPlatform::Windows)
        .or_else(|| {
            userprofile.as_ref().map(|u| {
                let app_data = join_platform(TargetPlatform::Windows, u, "AppData");
                join_platform(TargetPlatform::Windows, &app_data, "Roaming")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Windows config_dir: neither APPDATA nor USERPROFILE is a valid absolute path"
                    .to_owned(),
            )
        })?;
    let local_base = env_path(&env, "LOCALAPPDATA", TargetPlatform::Windows)
        .or_else(|| {
            userprofile.as_ref().map(|u| {
                let app_data = join_platform(TargetPlatform::Windows, u, "AppData");
                join_platform(TargetPlatform::Windows, &app_data, "Local")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Windows data_dir: neither LOCALAPPDATA nor USERPROFILE is a valid absolute path"
                    .to_owned(),
            )
        })?;

    let config_dir = join_platform(TargetPlatform::Windows, &roaming_base, APP_DIR_NAME);
    let data_dir = join_platform(TargetPlatform::Windows, &local_base, APP_DIR_NAME);
    let certs_dir = join_platform(TargetPlatform::Windows, &data_dir, "certs");
    let logs_dir = join_platform(TargetPlatform::Windows, &data_dir, "logs");

    Ok(AppPaths {
        config_dir,
        data_dir,
        certs_dir,
        logs_dir,
    })
}
