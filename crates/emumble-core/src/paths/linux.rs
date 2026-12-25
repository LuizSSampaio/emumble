use std::ffi::OsString;

use super::validation::{env_path, join_platform};
use super::{APP_DIR_NAME, AppPaths, TargetPlatform};
use crate::error::{EmumbleError, Result};

pub(super) fn resolve_linux(env: impl Fn(&str) -> Option<OsString>) -> Result<AppPaths> {
    let home = env_path(&env, "HOME", TargetPlatform::Linux);
    let config_base = env_path(&env, "XDG_CONFIG_HOME", TargetPlatform::Linux)
        .or_else(|| {
            home.as_ref()
                .map(|h| join_platform(TargetPlatform::Linux, h, ".config"))
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Linux config_dir: neither XDG_CONFIG_HOME nor HOME is a valid absolute path"
                    .to_owned(),
            )
        })?;
    let data_base = env_path(&env, "XDG_DATA_HOME", TargetPlatform::Linux)
        .or_else(|| {
            home.as_ref().map(|h| {
                let local = join_platform(TargetPlatform::Linux, h, ".local");
                join_platform(TargetPlatform::Linux, &local, "share")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Linux data_dir: neither XDG_DATA_HOME nor HOME is a valid absolute path"
                    .to_owned(),
            )
        })?;
    let state_base = env_path(&env, "XDG_STATE_HOME", TargetPlatform::Linux)
        .or_else(|| {
            home.as_ref().map(|h| {
                let local = join_platform(TargetPlatform::Linux, h, ".local");
                join_platform(TargetPlatform::Linux, &local, "state")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Linux logs_dir: neither XDG_STATE_HOME nor HOME is a valid absolute path"
                    .to_owned(),
            )
        })?;

    let config_dir = join_platform(TargetPlatform::Linux, &config_base, APP_DIR_NAME);
    let data_dir = join_platform(TargetPlatform::Linux, &data_base, APP_DIR_NAME);
    let certs_dir = join_platform(TargetPlatform::Linux, &data_dir, "certs");
    let logs_dir = join_platform(
        TargetPlatform::Linux,
        &join_platform(TargetPlatform::Linux, &state_base, APP_DIR_NAME),
        "logs",
    );

    Ok(AppPaths {
        config_dir,
        data_dir,
        certs_dir,
        logs_dir,
    })
}
