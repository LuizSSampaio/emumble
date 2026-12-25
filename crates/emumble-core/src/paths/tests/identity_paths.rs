use std::path::Component;

use super::super::{AppPaths, TargetPlatform};
use super::env_from;
use crate::error::EmumbleError;
use crate::ids::IdentityId;

#[test]
fn resolve_uses_host_env_without_disk_io() {
    let paths = AppPaths::resolve();
    #[cfg(not(target_os = "windows"))]
    if std::env::var_os("HOME").is_some() {
        let resolved = paths.expect("resolve should succeed when HOME is set");
        assert!(resolved.config_dir.ends_with("emumble"));
        assert!(resolved.certs_dir.ends_with("certs"));
        assert!(resolved.logs_dir.ends_with("logs"));
    } else {
        let _ = paths;
    }
    #[cfg(target_os = "windows")]
    if std::env::var_os("USERPROFILE").is_some()
        || (std::env::var_os("APPDATA").is_some() && std::env::var_os("LOCALAPPDATA").is_some())
    {
        let resolved = paths.expect("resolve should succeed on Windows");
        assert!(resolved.config_dir.ends_with("emumble"));
    } else {
        let _ = paths;
    }

    // Verify resolve_for never creates directories on disk.
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing_home = tmp.path().join("does-not-exist-home");
    #[cfg(not(target_os = "windows"))]
    let resolved = AppPaths::resolve_for(TargetPlatform::Linux, |k| {
        (k == "HOME").then(|| missing_home.clone().into_os_string())
    })
    .expect("resolve_for with missing dir");
    #[cfg(target_os = "windows")]
    let resolved = AppPaths::resolve_for(TargetPlatform::Windows, |k| {
        matches!(k, "APPDATA" | "LOCALAPPDATA").then(|| missing_home.clone().into_os_string())
    })
    .expect("resolve_for with missing dir");
    assert!(!missing_home.exists());
    assert!(!resolved.config_dir.exists());
    assert!(!resolved.data_dir.exists());
    assert!(!resolved.certs_dir.exists());
    assert!(!resolved.logs_dir.exists());
}

#[test]
fn managed_identity_path_valid_and_invalid_extensions() {
    let paths = AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "/home/alice")]))
        .expect("resolve Linux defaults");
    let id = IdentityId::parse("desktop-main_1").expect("valid identity id");

    for (ext, expected_ext) in [
        ("pem", "pem"),
        (".pem", "pem"),
        ("PEM", "pem"),
        ("p12", "p12"),
        (".p12", "p12"),
        ("pfx", "pfx"),
        ("crt", "crt"),
        ("key", "key"),
        ("der", "der"),
        ("pkcs12", "pkcs12"),
        ("1234567890abcdef", "1234567890abcdef"),
    ] {
        let expected = paths
            .certs_dir
            .join(format!("{}.{expected_ext}", id.as_str()));
        assert_eq!(
            paths
                .try_managed_identity_path(&id, ext)
                .expect("valid extension"),
            expected,
            "ext={ext:?}"
        );
        assert_eq!(
            paths.managed_identity_path(&id, ext),
            expected,
            "ext={ext:?}"
        );
    }

    let fallback = paths.certs_dir.join(id.as_str());
    for bad_ext in [
        "",
        ".",
        "..",
        "..pem",
        "pem.bak",
        "pem/../../evil",
        r"pem\..\evil",
        "/etc/passwd",
        "pem ",
        " pem",
        "p em",
        "pem\0",
        "pem\n",
        "café",
        "1234567890abcdefg",
    ] {
        let err = paths
            .try_managed_identity_path(&id, bad_ext)
            .expect_err(&format!("expected invalid ext {bad_ext:?} to fail"));
        assert!(matches!(err, EmumbleError::Validation(_)));

        let safe = paths.managed_identity_path(&id, bad_ext);
        assert_eq!(safe, fallback, "bad_ext={bad_ext:?}");
        assert_eq!(safe.parent(), Some(paths.certs_dir.as_path()));
        assert!(!safe.components().any(|c| matches!(c, Component::ParentDir)));
    }
}
