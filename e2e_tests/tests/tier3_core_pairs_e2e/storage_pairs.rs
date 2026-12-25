use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use emumble_core::{
    AppPaths, CURRENT_SCHEMA_VERSION, ConfigStore, EmumbleError, FileSensitivity, TargetPlatform,
    write_atomic,
};
use tempfile::TempDir;

use crate::support_core::{
    IdentityKind, add_bookmark, assert_unix_mode, audio_settings, bookmark_with_fields,
    list_dir_names, managed_identity_path, parse_identity_id, read_schema_version, save_all,
    save_config, set_audio_settings, set_schema_version_u64, store_managed_identity, temp_paths,
    write_corrupt_polyglot,
};

#[test]
fn e2e_t3_11_paths_and_atomic_storage_routing_perms() {
    let dir = TempDir::new().expect("temp dir");
    let cfg_home = dir.path().join("cfg_home");
    let data_home = dir.path().join("data_home");
    let state_home = dir.path().join("state_home");

    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "XDG_CONFIG_HOME" => Some(OsString::from(&cfg_home)),
        "XDG_DATA_HOME" => Some(OsString::from(&data_home)),
        "XDG_STATE_HOME" => Some(OsString::from(&state_home)),
        _ => None,
    })
    .expect("resolve_for");

    assert_eq!(
        paths.config_file().parent(),
        Some(paths.config_dir.as_path())
    );
    assert_eq!(
        paths.bookmarks_file().parent(),
        Some(paths.config_dir.as_path())
    );
    assert_eq!(
        paths.trusted_certs_file().parent(),
        Some(paths.data_dir.as_path())
    );
    assert_eq!(
        paths.identities_file().parent(),
        Some(paths.data_dir.as_path())
    );
    assert_eq!(
        paths.user_overrides_file().parent(),
        Some(paths.data_dir.as_path())
    );

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let bmk = bookmark_with_fields(
        "Secret Guild",
        "guild.example.org",
        64738,
        "alice",
        Some("GuildSecretPassword!"),
        &["TokA"],
        None,
        false,
        None,
    )
    .expect("bmk");
    add_bookmark(&mut store, bmk).expect("add");
    store_managed_identity(
        &mut store,
        parse_identity_id("key-1").expect("id"),
        "Key 1",
        IdentityKind::Pem,
        b"PRIVATE-KEY-DATA",
        None,
    )
    .expect("add ident");
    save_all(&store).expect("save all");

    assert_unix_mode(&paths.bookmarks_file(), 0o600);
    assert_unix_mode(&paths.identities_file(), 0o600);
    assert_unix_mode(&paths.certs_dir, 0o700);
    assert_unix_mode(
        &managed_identity_path(&paths, &parse_identity_id("key-1").expect("id"), "pem")
            .expect("path"),
        0o600,
    );

    // Ensure no stray .tmp files exist in either config_dir or data_dir
    for d in [&paths.config_dir, &paths.data_dir, &paths.certs_dir] {
        for name in list_dir_names(d) {
            assert!(
                !name.contains(".tmp"),
                "unexpected temp file {name} in {}",
                d.display()
            );
        }
    }
}

#[test]
fn e2e_t3_12_paths_and_managed_identity_certs_dir_0600() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("managed_client-01").expect("id");
    let pem_payload = b"-----BEGIN CERTIFICATE-----\nCERT\n-----END CERTIFICATE-----\n";

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    store_managed_identity(
        &mut store,
        id.clone(),
        "Managed 01",
        IdentityKind::Pem,
        pem_payload,
        None,
    )
    .expect("store managed identity");
    save_all(&store).expect("save");

    let resolved_path: PathBuf = managed_identity_path(&paths, &id, ".pem").expect("managed path");
    assert_eq!(resolved_path.parent(), Some(paths.certs_dir.as_path()));
    assert_eq!(
        resolved_path.file_name().and_then(|s| s.to_str()),
        Some("managed_client-01.pem")
    );
    assert_eq!(fs::read(&resolved_path).expect("read cert"), pem_payload);
    assert_unix_mode(&paths.certs_dir, 0o700);
    assert_unix_mode(&resolved_path, 0o600);
}

#[test]
fn e2e_t3_13_atomic_storage_and_migration_corrupt_durability() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 1.7;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    // Write v0 payload atomically via write_atomic, then migrate via ConfigStore::open
    set_schema_version_u64(&paths.config_file(), 0);
    let v0_bytes = fs::read(paths.config_file()).expect("read v0");
    write_atomic(&paths.config_file(), &v0_bytes, FileSensitivity::Standard)
        .expect("atomic v0 write");

    let migrated = ConfigStore::open(paths.clone()).expect("migrate v0");
    assert!((audio_settings(&migrated).master_output_gain - 1.7).abs() < 1e-6);
    save_config(&migrated).expect("persist v1");
    assert_eq!(
        read_schema_version(&paths.config_file()),
        u64::from(CURRENT_SCHEMA_VERSION)
    );

    // Now overwrite atomically with corrupt polyglot bytes and verify non-panic + preservation/error
    write_corrupt_polyglot(&paths.config_file());
    let corrupt_bytes = fs::read(paths.config_file()).expect("read corrupt");
    match ConfigStore::open(paths.clone()) {
        Err(EmumbleError::ConfigParse { .. }) => {
            assert_eq!(
                fs::read(paths.config_file()).expect("intact"),
                corrupt_bytes
            );
        }
        Ok(_) => {
            let cfg_dir = paths.config_file().parent().unwrap().to_path_buf();
            let preserved = list_dir_names(&cfg_dir).into_iter().any(|n| {
                let p = cfg_dir.join(n);
                p.is_file() && fs::read(&p).ok().as_deref() == Some(corrupt_bytes.as_slice())
            });
            assert!(preserved, "corrupt payload must be preserved if recovered");
        }
        Err(other) => panic!("unexpected error on corrupt payload: {other:?}"),
    }
}
