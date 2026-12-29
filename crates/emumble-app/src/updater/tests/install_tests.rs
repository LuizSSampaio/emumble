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

#[test]
fn windows_permission_denied_requests_elevation_but_other_failures_do_not() {
    use std::io;

    use crate::updater::install::{InstallFailure, complete_install, install_update_bytes_with};

    let (dir, target) = temp_target("emumble.exe");
    let bytes = b"new-binary";

    let permission = InstallFailure {
        error: UpdateError::Io("create staged update: access denied".to_owned()),
        kind: Some(io::ErrorKind::PermissionDenied),
    };
    let mut elevated_target = None;
    let result = complete_install(
        Err(InstallFailure {
            error: permission.error.clone(),
            kind: permission.kind,
        }),
        UpdatePlatform::Windows,
        &target,
        bytes,
        |target, bytes| {
            elevated_target = Some((target.to_path_buf(), bytes.to_vec()));
            Ok(())
        },
    );
    assert!(result.is_ok());
    assert_eq!(elevated_target, Some((target.clone(), bytes.to_vec())));

    let mut elevated = false;
    let result = complete_install(
        Err(InstallFailure {
            error: permission.error,
            kind: permission.kind,
        }),
        UpdatePlatform::Linux,
        &target,
        bytes,
        |_, _| {
            elevated = true;
            Ok(())
        },
    );
    assert!(matches!(result, Err(UpdateError::Io(_))));
    assert!(!elevated);

    let mut elevated = false;
    let result = complete_install(
        Err(InstallFailure {
            error: UpdateError::Io("replace executable: already exists".to_owned()),
            kind: Some(io::ErrorKind::AlreadyExists),
        }),
        UpdatePlatform::Windows,
        &target,
        bytes,
        |_, _| {
            elevated = true;
            Ok(())
        },
    );
    assert!(matches!(result, Err(UpdateError::Io(_))));
    assert!(!elevated);

    let mut elevated = false;
    install_update_bytes_with(
        &target,
        b"written-directly",
        UpdatePlatform::Windows,
        |_, _| {
            elevated = true;
            Ok(())
        },
    )
    .expect("direct install");
    assert!(!elevated);
    assert_eq!(fs::read(&target).expect("read"), b"written-directly");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn helper_args_parse_and_apply_staged_file() {
    use std::ffi::OsString;

    use crate::updater::{APPLY_UPDATE_FLAG, apply_update_from_file, parse_apply_update_args};

    let (dir, target) = temp_target("emumble");
    let source = dir.join("staged.bin");
    fs::write(&target, b"old-binary").expect("old");
    fs::write(&source, b"helper-binary").expect("source");

    let args = vec![
        OsString::from("emumble"),
        OsString::from(APPLY_UPDATE_FLAG),
        source.clone().into_os_string(),
        target.clone().into_os_string(),
    ];
    let parsed = parse_apply_update_args(args)
        .expect("helper flag recognized")
        .expect("valid helper args");
    assert_eq!(parsed.source, source);
    assert_eq!(parsed.target, target);

    assert!(
        parse_apply_update_args([OsString::from("emumble"), OsString::from("--other")]).is_none()
    );
    assert!(
        parse_apply_update_args([OsString::from("emumble"), OsString::from(APPLY_UPDATE_FLAG),])
            .expect("flag recognized")
            .is_err()
    );

    apply_update_from_file(&parsed.source, &parsed.target).expect("apply helper update");
    assert_eq!(fs::read(&target).expect("read"), b"helper-binary");
    fs::remove_dir_all(dir).expect("cleanup");
}
