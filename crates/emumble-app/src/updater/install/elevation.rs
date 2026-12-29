use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::updater::UpdateError;

#[cfg(windows)]
mod windows;

pub(super) fn install_elevated(target: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    #[cfg(windows)]
    {
        let staged = temp_stage_path();
        let write_result = write_temp_stage(&staged, bytes);
        let result = match write_result {
            Ok(()) => windows::run_elevated_helper(&staged, target),
            Err(err) => Err(err),
        };
        let _ = std::fs::remove_file(&staged);
        result
    }
    #[cfg(not(windows))]
    {
        let _ = (target, bytes);
        Err(UpdateError::Io(
            "administrator approval is required to update this installation".to_owned(),
        ))
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn temp_stage_path() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    std::env::temp_dir().join(format!("emumble-update-{pid}-{nanos}-{seq}.bin"))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn write_temp_stage(path: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    let result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    result.map_err(|e| UpdateError::Io(format!("stage temporary update: {e}")))
}
