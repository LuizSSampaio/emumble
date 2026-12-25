use std::io::{self, Write};
use std::path::Path;

use super::FileSensitivity;
use super::retry::persist_temp_file;
use crate::error::{EmumbleError, Result};

/// Atomically writes `bytes` to `path` via a sibling temporary file in the same
/// directory, calling `flush` and `sync_all` before renaming into place.
///
/// On Unix, when `sensitivity` is [`FileSensitivity::Secret`], newly created parent
/// directories use mode `0o700` and the sibling temporary file is explicitly set to
/// mode `0o600` before any secret bytes are written. Pre-existing parent directories
/// are not chmodded so shared ancestors keep their original permissions.
pub fn write_atomic(path: &Path, bytes: &[u8], sensitivity: FileSensitivity) -> Result<()> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        return Err(EmumbleError::storage_io(
            path,
            io::Error::new(io::ErrorKind::InvalidInput, "target path must name a file"),
        ));
    }

    let parent = normalize_parent_dir(path);
    ensure_parent_dir(parent, sensitivity)?;

    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|err| EmumbleError::storage_io(path, err))?;

    #[cfg(unix)]
    if sensitivity == FileSensitivity::Secret {
        use std::os::unix::fs::PermissionsExt;

        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|err| EmumbleError::storage_io(path, err))?;
    }

    tmp.write_all(bytes)
        .map_err(|err| EmumbleError::storage_io(path, err))?;
    tmp.flush()
        .map_err(|err| EmumbleError::storage_io(path, err))?;
    tmp.as_file()
        .sync_all()
        .map_err(|err| EmumbleError::storage_io(path, err))?;

    persist_temp_file(tmp, path)
}

pub(super) fn normalize_parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn ensure_parent_dir(parent: &Path, sensitivity: FileSensitivity) -> Result<()> {
    #[cfg(unix)]
    if sensitivity == FileSensitivity::Secret {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

        let existed = std::fs::symlink_metadata(parent).is_ok();
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|err| EmumbleError::storage_io(parent, err))?;
        if !existed {
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                .map_err(|err| EmumbleError::storage_io(parent, err))?;
        }
        return Ok(());
    }

    let _ = sensitivity;
    std::fs::create_dir_all(parent).map_err(|err| EmumbleError::storage_io(parent, err))
}
