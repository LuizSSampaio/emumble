use emumble_core::{ConfigStore, EmumbleError};

use crate::support_core::{
    audio_settings, replace_doc_str_field, save_config, set_audio_settings, temp_paths,
};

#[test]
fn e2e_t2_f15_01_audio_gain_nan_inf_rejected_or_sanitized() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = bad;

        let res = set_audio_settings(&mut store, audio);
        let stored = audio_settings(&store).master_output_gain;
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&stored) && stored.is_finite()),
            "gain {bad:?} must be rejected or sanitized to finite 0.0..=2.0, got res={res:?}, stored={stored}"
        );

        if res.is_ok() {
            save_config(&store).expect("save sanitized");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let reloaded = audio_settings(&reopened).master_output_gain;
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f15_02_audio_gain_out_of_bounds_clamped_or_rejected() {
    for out_of_range in [-0.5f32, -10.0, 2.01, 5.0] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = out_of_range;

        let res = set_audio_settings(&mut store, audio);
        let v = audio_settings(&store).master_output_gain;
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&v) && v.is_finite()),
            "out-of-range gain {out_of_range} must be rejected or clamped into 0.0..=2.0, got res={res:?}, v={v}"
        );

        if res.is_ok() {
            save_config(&store).expect("save clamped");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let reloaded = audio_settings(&reopened).master_output_gain;
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f15_03_vad_threshold_nan_inf_handled() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.vad_threshold_db = bad;

        let res = set_audio_settings(&mut store, audio);
        let stored = audio_settings(&store).vad_threshold_db;
        assert!(
            res.is_err() || stored.is_finite(),
            "vad_threshold_db={bad:?} must be rejected or sanitized to finite, got res={res:?}, stored={stored}"
        );

        if res.is_ok() {
            save_config(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            assert!(audio_settings(&reopened).vad_threshold_db.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f15_04_invalid_opus_frame_or_bitrate_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    for bad_frame_ms in [0u16, 15, 999] {
        let mut audio = audio_settings(&store).clone();
        audio.opus_frame_ms = bad_frame_ms;
        let res = set_audio_settings(&mut store, audio);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "unsupported opus_frame_ms={bad_frame_ms} must return Err(Validation), got {res:?}"
        );
    }

    let mut zero_bitrate = audio_settings(&store).clone();
    zero_bitrate.opus_bitrate_bps = 0;
    let res = set_audio_settings(&mut store, zero_bitrate);
    assert!(
        matches!(res, Err(EmumbleError::Validation(_))),
        "opus_bitrate_bps=0 must return Err(Validation), got {res:?}"
    );
}

#[test]
fn e2e_t2_f15_05_invalid_transmission_mode_in_file_errors() {
    let (_dir, paths) = temp_paths();
    {
        let store = ConfigStore::open(paths.clone()).expect("open");
        save_config(&store).expect("save");
    }

    replace_doc_str_field(
        &paths.config_file(),
        &["transmission_mode", "mode"],
        "INVALID_TRANSMISSION_MODE_999",
    );

    let err = ConfigStore::open(paths);
    assert!(
        matches!(err, Err(EmumbleError::ConfigParse { .. })),
        "invalid TransmissionMode in persisted file must fail with ConfigParse, got {err:?}"
    );
}
