use std::fs;

use emumble_core::{ConfigStore, ServerEndpointKey};

use crate::support_core::{
    TofuCertInput, TofuOutcome, audio_settings, get_user_override, list_dir_names, save_config,
    save_trusted_certs, save_user_overrides, set_audio_settings, set_user_override, temp_paths,
    tofu_get, tofu_trust_first, tofu_verify, user_key_name, user_override_key,
};

const SHA256_1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const SHA256_2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const SHA1_1: &str = "1111111111111111111111111111111111111111";

#[test]
fn e2e_t3_19_tofu_mismatch_preserves_atomic_cert_file() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("atomic-tofu.example.org", 64738).expect("ep");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: SHA256_1,
                sha1_hex: Some(SHA1_1),
                subject: Some("CN=original"),
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
        )
        .expect("trust original");
        save_trusted_certs(&store).expect("save");
    }

    let disk_before = fs::read(paths.trusted_certs_file()).expect("read disk before");

    let mut reopened = ConfigStore::open(paths.clone()).expect("reopen");
    let outcome = tofu_verify(&mut reopened, &ep, SHA256_2).expect("verify mismatch");
    assert_eq!(
        outcome,
        TofuOutcome::Mismatch {
            expected_sha256: SHA256_1.to_owned()
        }
    );

    save_trusted_certs(&reopened).expect("save");
    let disk_after = fs::read(paths.trusted_certs_file()).expect("read disk after");
    assert_eq!(
        disk_before, disk_after,
        "TOFU mismatch must never modify persisted trusted certs file"
    );

    let data_dir = paths.trusted_certs_file().parent().unwrap().to_path_buf();
    for name in list_dir_names(&data_dir) {
        assert!(!name.contains(".tmp"), "stray temp file {name} found");
    }

    let reloaded = ConfigStore::open(paths).expect("reload");
    assert_eq!(
        tofu_get(&reloaded, &ep).expect("still original").sha256_hex,
        SHA256_1
    );
}

#[test]
fn e2e_t3_20_audio_master_gain_and_user_overrides_independent() {
    let (_dir, paths) = temp_paths();
    let srv = emumble_core::ServerId::new_v4();
    let k1 = user_override_key(srv.clone(), user_key_name("speaker_one").expect("s1"));
    let k2 = user_override_key(srv, user_key_name("speaker_two").expect("s2"));

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let mut audio = audio_settings(&store).clone();
    audio.master_output_gain = 1.65;
    set_audio_settings(&mut store, audio).expect("set master gain");
    set_user_override(&mut store, k1.clone(), 0.25, false).expect("set k1");
    set_user_override(&mut store, k2.clone(), 2.0, true).expect("set k2");

    // Out-of-bounds enforcement on both simultaneously
    let mut bad_audio = audio_settings(&store).clone();
    bad_audio.master_output_gain = 4.5;
    let res_audio = set_audio_settings(&mut store, bad_audio);
    let stored_master = audio_settings(&store).master_output_gain;
    assert!(
        res_audio.is_err() || ((0.0..=2.0).contains(&stored_master) && stored_master.is_finite())
    );

    let res_ovr = set_user_override(&mut store, k1.clone(), -0.5, false);
    let (stored_k1, _) = get_user_override(&store, &k1);
    assert!(res_ovr.is_err() || ((0.0..=2.0).contains(&stored_k1) && stored_k1.is_finite()));

    // Restore valid master gain if clamped during bad attempt, re-verify independence
    if res_audio.is_ok() {
        let mut reset_audio = audio_settings(&store).clone();
        reset_audio.master_output_gain = 1.65;
        set_audio_settings(&mut store, reset_audio).expect("restore 1.65");
    }
    if res_ovr.is_ok() {
        set_user_override(&mut store, k1.clone(), 0.25, false).expect("restore 0.25");
    }

    save_config(&store).expect("save config");
    save_user_overrides(&store).expect("save overrides");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert!((audio_settings(&reopened).master_output_gain - 1.65).abs() < 1e-6);
    assert_eq!(get_user_override(&reopened, &k1), (0.25, false));
    assert_eq!(get_user_override(&reopened, &k2), (2.0, true));
}
