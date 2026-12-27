use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::updater::{UpdateError, UpdatePlatform, install_update_bytes};

fn temp_target(name: &str) -> (PathBuf, PathBuf) {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "emumble-updater-install-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        seq
    ));
    fs::create_dir_all(&dir).expect("mkdir");
    let target = dir.join(name);
    (dir, target)
}

#[test]
fn linux_install_replaces_binary_and_marks_executable() {
    let (dir, target) = temp_target("emumble");
    fs::write(&target, b"old-binary").expect("old");
    install_update_bytes(&target, b"new-binary", UpdatePlatform::Linux).expect("install");
    assert_eq!(fs::read(&target).expect("read"), b"new-binary");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&target).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".update-"))
        .collect();
    assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn windows_install_replaces_running_executable_via_backup_swap() {
    let (dir, target) = temp_target("emumble.exe");
    fs::write(&target, b"old-windows-exe").expect("old");
    install_update_bytes(&target, b"new-windows-exe", UpdatePlatform::Windows).expect("install");
    assert_eq!(fs::read(&target).expect("read"), b"new-windows-exe");
    let old_leftovers: Vec<_> = fs::read_dir(&dir)
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".old-") || name.contains(".update-"))
        .collect();
    assert!(old_leftovers.is_empty(), "leftovers: {old_leftovers:?}");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn windows_install_works_when_target_is_missing() {
    let (dir, target) = temp_target("emumble.exe");
    install_update_bytes(&target, b"fresh", UpdatePlatform::Windows).expect("install");
    assert_eq!(fs::read(&target).expect("read"), b"fresh");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn install_rejects_empty_payload_and_invalid_targets() {
    let (dir, target) = temp_target("emumble");
    assert!(matches!(
        install_update_bytes(&target, b"", UpdatePlatform::Linux),
        Err(UpdateError::Io(_))
    ));
    assert!(!target.exists());
    assert!(matches!(
        install_update_bytes(&dir, b"data", UpdatePlatform::Linux),
        Err(UpdateError::Io(_))
    ));
    fs::remove_dir_all(dir).expect("cleanup");
}
