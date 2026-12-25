use std::collections::HashMap;
use std::ffi::OsString;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::Path;

use emumble_core::{AppPaths, TargetPlatform};
use tempfile::TempDir;

pub(crate) const SHA256_A: &str =
    "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
pub(crate) const SHA256_B: &str =
    "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
pub(crate) const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";

pub(crate) fn temp_host_paths() -> (TempDir, AppPaths) {
    let dir = TempDir::new().expect("create temp dir");
    #[cfg(target_os = "windows")]
    let paths = {
        let cfg = dir.path().join("appdata");
        let data = dir.path().join("localappdata");
        AppPaths::resolve_for(TargetPlatform::Windows, |key| match key {
            "APPDATA" => Some(cfg.as_os_str().to_os_string()),
            "LOCALAPPDATA" => Some(data.as_os_str().to_os_string()),
            _ => None,
        })
        .expect("resolve isolated Windows AppPaths")
    };
    #[cfg(not(target_os = "windows"))]
    let paths = {
        let cfg = dir.path().join("xdg_config");
        let data = dir.path().join("xdg_data");
        let state = dir.path().join("xdg_state");
        let home = dir.path().join("home");

        AppPaths::resolve_for(TargetPlatform::Linux, |key| match key {
            "XDG_CONFIG_HOME" => Some(cfg.as_os_str().to_os_string()),
            "XDG_DATA_HOME" => Some(data.as_os_str().to_os_string()),
            "XDG_STATE_HOME" => Some(state.as_os_str().to_os_string()),
            "HOME" => Some(home.as_os_str().to_os_string()),
            _ => None,
        })
        .expect("resolve isolated Linux AppPaths")
    };

    (dir, paths)
}

pub(crate) fn env_from<'a>(
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, OsString> = pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), OsString::from(v)))
        .collect();
    move |key| map.get(key).cloned()
}

pub(crate) fn colon_upper(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .expect("ascii hex")
                .to_ascii_uppercase()
        })
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(unix)]
pub(crate) fn unix_mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .unwrap_or_else(|e| panic!("stat {} failed: {e}", path.display()))
        .permissions()
        .mode()
        & 0o777
}
