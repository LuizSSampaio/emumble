use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::UpdateError;

mod elevation;

pub const APPLY_UPDATE_FLAG: &str = "--apply-update";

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

/// Arguments passed to the elevated helper mode of the `emumble` executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyUpdateArgs {
    pub source: PathBuf,
    pub target: PathBuf,
}

/// Replaces `target` with `bytes` using a platform-appropriate swap strategy.
pub fn install_update_bytes(
    target: &Path,
    bytes: &[u8],
    platform: UpdatePlatform,
) -> Result<(), UpdateError> {
    install_update_bytes_with(target, bytes, platform, elevation::install_elevated)
}

pub(crate) fn install_update_bytes_with<F>(
    target: &Path,
    bytes: &[u8],
    platform: UpdatePlatform,
    elevate: F,
) -> Result<(), UpdateError>
where
    F: FnOnce(&Path, &[u8]) -> Result<(), UpdateError>,
{
    let file_name = validate_payload(target, bytes)?.to_owned();
    let result = try_install(target, &file_name, bytes, platform);
    complete_install(result, platform, target, bytes, elevate)
}

pub(super) fn complete_install<F>(
    result: Result<(), InstallFailure>,
    platform: UpdatePlatform,
    target: &Path,
    bytes: &[u8],
    elevate: F,
) -> Result<(), UpdateError>
where
    F: FnOnce(&Path, &[u8]) -> Result<(), UpdateError>,
{
    match result {
        Ok(()) => Ok(()),
        Err(failure)
            if platform == UpdatePlatform::Windows
                && failure.kind == Some(io::ErrorKind::PermissionDenied) =>
        {
            elevate(target, bytes)
        }
        Err(failure) => Err(failure.error),
    }
}

/// Parses arguments for the elevated update helper process.
pub fn parse_apply_update_args<I>(args: I) -> Option<Result<ApplyUpdateArgs, UpdateError>>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    args.next()?;
    let flag = args.next()?;
    if flag != OsStr::new(APPLY_UPDATE_FLAG) {
        return None;
    }
    let source = args.next();
    let target = args.next();
    if args.next().is_some() {
        return Some(Err(UpdateError::Io(
            "unexpected update helper arguments".to_owned(),
        )));
    }
    match (source, target) {
        (Some(source), Some(target)) => Some(Ok(ApplyUpdateArgs {
            source: PathBuf::from(source),
            target: PathBuf::from(target),
        })),
        _ => Some(Err(UpdateError::Io(
            "update helper requires source and target paths".to_owned(),
        ))),
    }
}

/// Applies a staged update file to `target` without attempting elevation again.
pub fn apply_update_from_file(source: &Path, target: &Path) -> Result<(), UpdateError> {
    let bytes =
        fs::read(source).map_err(|e| UpdateError::Io(format!("read staged update: {e}")))?;
    let platform = UpdatePlatform::current()?;
    let file_name = validate_payload(target, &bytes)?.to_owned();
    try_install(target, &file_name, &bytes, platform).map_err(|failure| failure.error)
}

fn validate_payload<'a>(target: &'a Path, bytes: &[u8]) -> Result<&'a str, UpdateError> {
    if bytes.is_empty() {
        return Err(UpdateError::Io("downloaded update is empty".to_owned()));
    }
    target
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| UpdateError::Io("target executable path has no file name".to_owned()))
}

pub(super) struct InstallFailure {
    pub(super) error: UpdateError,
    pub(super) kind: Option<io::ErrorKind>,
}

impl InstallFailure {
    fn io(action: &str, err: io::Error) -> Self {
        Self {
            error: UpdateError::Io(format!("{action}: {err}")),
            kind: Some(err.kind()),
        }
    }
}

fn try_install(
    target: &Path,
    file_name: &str,
    bytes: &[u8],
    platform: UpdatePlatform,
) -> Result<(), InstallFailure> {
    let staged = staged_path(target, file_name);
    if let Err(failure) = write_staged(&staged, bytes, platform) {
        let _ = fs::remove_file(&staged);
        return Err(failure);
    }
    let result = match platform {
        UpdatePlatform::Linux => swap_unix(&staged, target),
        UpdatePlatform::Windows => swap_windows(&staged, target),
    };
    if let Err(failure) = result {
        let _ = fs::remove_file(&staged);
        return Err(failure);
    }
    Ok(())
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

fn write_staged(path: &Path, bytes: &[u8], platform: UpdatePlatform) -> Result<(), InstallFailure> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| InstallFailure::io("create staged update", e))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| InstallFailure::io("write staged update", e))?;
    drop(file);
    if platform == UpdatePlatform::Linux {
        set_linux_executable(path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_linux_executable(path: &Path) -> Result<(), InstallFailure> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| InstallFailure::io("chmod staged update", e))
}

#[cfg(not(unix))]
fn set_linux_executable(_path: &Path) -> Result<(), InstallFailure> {
    Ok(())
}

fn swap_unix(staged: &Path, target: &Path) -> Result<(), InstallFailure> {
    fs::rename(staged, target).map_err(|e| InstallFailure::io("replace executable", e))
}

fn swap_windows(staged: &Path, target: &Path) -> Result<(), InstallFailure> {
    let backup = if target.exists() {
        let backup = backup_path(target);
        fs::rename(target, &backup)
            .map_err(|e| InstallFailure::io("prepare existing executable", e))?;
        Some(backup)
    } else {
        None
    };
    if let Err(err) = fs::rename(staged, target) {
        if let Some(backup) = &backup {
            let _ = fs::rename(backup, target);
        }
        return Err(InstallFailure::io("replace executable", err));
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
