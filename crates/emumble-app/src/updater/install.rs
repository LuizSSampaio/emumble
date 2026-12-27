use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::UpdateError;

/// Operating systems supported by the in-app updater.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePlatform {
    Linux,
    Windows,
}

impl UpdatePlatform {
    pub fn current() -> Result<Self, UpdateError> {
        #[cfg(target_os = "linux")]
        {
            Ok(Self::Linux)
        }
        #[cfg(target_os = "windows")]
        {
            Ok(Self::Windows)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            Err(UpdateError::UnsupportedPlatform(
                "only Linux and Windows are supported".to_owned(),
            ))
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }
}

/// Replaces `target` with `bytes` using a platform-appropriate swap strategy.
pub fn install_update_bytes(
    target: &Path,
    bytes: &[u8],
    platform: UpdatePlatform,
) -> Result<(), UpdateError> {
    if bytes.is_empty() {
        return Err(UpdateError::Io("downloaded update is empty".to_owned()));
    }
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| UpdateError::Io("target executable path has no file name".to_owned()))?;
    let staged = staged_path(target, file_name);
    write_staged(&staged, bytes, platform)?;
    let result = match platform {
        UpdatePlatform::Linux => swap_unix(&staged, target),
        UpdatePlatform::Windows => swap_windows(&staged, target),
    };
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

fn staged_path(target: &Path, file_name: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    target.with_file_name(format!(".{file_name}.update-{pid}-{nanos}-{seq}"))
}

fn write_staged(path: &Path, bytes: &[u8], platform: UpdatePlatform) -> Result<(), UpdateError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| UpdateError::Io(format!("create staged update: {e}")))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| UpdateError::Io(format!("write staged update: {e}")))?;
    drop(file);
    if platform == UpdatePlatform::Linux {
        set_linux_executable(path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_linux_executable(path: &Path) -> Result<(), UpdateError> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| UpdateError::Io(format!("chmod staged update: {e}")))
}

#[cfg(not(unix))]
fn set_linux_executable(_path: &Path) -> Result<(), UpdateError> {
    Ok(())
}

fn swap_unix(staged: &Path, target: &Path) -> Result<(), UpdateError> {
    fs::rename(staged, target).map_err(|e| UpdateError::Io(format!("replace executable: {e}")))
}

fn swap_windows(staged: &Path, target: &Path) -> Result<(), UpdateError> {
    let backup = if target.exists() {
        let backup = backup_path(target);
        fs::rename(target, &backup)
            .map_err(|e| UpdateError::Io(format!("prepare existing executable: {e}")))?;
        Some(backup)
    } else {
        None
    };
    if let Err(err) = fs::rename(staged, target) {
        if let Some(backup) = &backup {
            let _ = fs::rename(backup, target);
        }
        return Err(UpdateError::Io(format!("replace executable: {err}")));
    }
    if let Some(backup) = backup {
        let _ = fs::remove_file(backup);
    }
    Ok(())
}

fn backup_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("emumble");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    target.with_file_name(format!("{file_name}.old-{}-{nanos}", std::process::id()))
}
