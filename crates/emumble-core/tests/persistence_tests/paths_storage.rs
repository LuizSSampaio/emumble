use std::fs;
use std::path::PathBuf;

use emumble_core::{
    AppPaths, FileSensitivity, IdentityId, TargetPlatform, read_optional_bytes,
    read_optional_string, write_atomic,
};
use tempfile::TempDir;

use crate::helpers::env_from;
#[cfg(unix)]
use crate::helpers::unix_mode;

#[test]
fn f9_cross_platform_path_resolution_and_pure_separators() {
    let linux = AppPaths::resolve_for(
        TargetPlatform::Linux,
        env_from([
            ("HOME", "/home/alice/"),
            ("XDG_CONFIG_HOME", "relative/cfg"),
            ("XDG_DATA_HOME", ""),
            ("XDG_STATE_HOME", "   "),
        ]),
    )
    .expect("linux fallback");
    assert_eq!(
        linux.config_dir,
        PathBuf::from("/home/alice/.config/emumble")
    );
    assert_eq!(
        linux.data_dir,
        PathBuf::from("/home/alice/.local/share/emumble")
    );
    assert_eq!(
        linux.certs_dir,
        PathBuf::from("/home/alice/.local/share/emumble/certs")
    );
    assert_eq!(
        linux.logs_dir,
        PathBuf::from("/home/alice/.local/state/emumble/logs")
    );
    for dir in [
        &linux.config_dir,
        &linux.data_dir,
        &linux.certs_dir,
        &linux.logs_dir,
    ] {
        let s = dir.to_string_lossy();
        assert!(!s.contains('\\'), "unexpected backslash in {s}");
        assert!(!s.contains("//"), "double slash in {s}");
    }

    let windows = AppPaths::resolve_for(
        TargetPlatform::Windows,
        env_from([
            ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
            ("LOCALAPPDATA", r"C:\Users\alice\AppData\Local"),
        ]),
    )
    .expect("windows resolve");
    assert_eq!(
        windows.config_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Roaming\emumble")
    );
    assert_eq!(
        windows.data_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Local\emumble")
    );
    assert_eq!(
        windows.certs_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Local\emumble\certs")
    );
    assert_eq!(
        windows.logs_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Local\emumble\logs")
    );

    let win_fallback = AppPaths::resolve_for(
        TargetPlatform::Windows,
        env_from([("USERPROFILE", r"D:\Users\bob")]),
    )
    .expect("windows userprofile fallback");
    assert_eq!(
        win_fallback.config_dir,
        PathBuf::from(r"D:\Users\bob\AppData\Roaming\emumble")
    );
    assert_eq!(
        win_fallback.data_dir,
        PathBuf::from(r"D:\Users\bob\AppData\Local\emumble")
    );

    let id = IdentityId::parse("desktop_1").expect("id");
    assert_eq!(
        linux.try_managed_identity_path(&id, ".PEM").expect("ext"),
        linux.certs_dir.join("desktop_1.pem")
    );
    assert!(linux.try_managed_identity_path(&id, "../evil").is_err());
}

#[test]
fn f10_atomic_storage_permissions_and_cleanup() {
    let dir = TempDir::new().expect("tempdir");
    let secret_dir = dir.path().join("restricted");
    let secret_file = secret_dir.join("client.pem");

    assert_eq!(read_optional_bytes(&secret_file).expect("missing"), None);
    assert_eq!(read_optional_string(&secret_file).expect("missing"), None);

    write_atomic(
        &secret_file,
        b"first-long-secret-payload",
        FileSensitivity::Secret,
    )
    .expect("write secret");
    #[cfg(unix)]
    {
        assert_eq!(unix_mode(&secret_dir), 0o700);
        assert_eq!(unix_mode(&secret_file), 0o600);
    }

    write_atomic(&secret_file, b"short", FileSensitivity::Secret).expect("overwrite shorter");
    assert_eq!(
        read_optional_string(&secret_file).expect("read"),
        Some("short".to_owned())
    );

    let entries: Vec<_> = fs::read_dir(&secret_dir)
        .expect("read_dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["client.pem"]);
}
