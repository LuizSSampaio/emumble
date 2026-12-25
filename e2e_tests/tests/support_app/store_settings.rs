use emumble_core::config::audio::{AudioSettings, TransmissionMode};
use emumble_core::config::ui::{UiDensity, UiSettings, UiTheme};
use emumble_core::config::vdo::{VdoEncoderPreference, VdoPreset, VdoSettings};
use emumble_core::error::EmumbleError;
use emumble_core::ids::{ServerId, UserKey, UserOverrideKey};
use emumble_core::store::ConfigStore;

// ---------------------------------------------------------------------------
// ConfigStore Audio, Override, VDO, and UI Settings Adapters
// ---------------------------------------------------------------------------

pub fn store_audio_settings(store: &ConfigStore) -> AudioSettings {
    store.audio_settings().clone()
}

pub fn store_save_audio_settings(
    store: &mut ConfigStore,
    settings: AudioSettings,
) -> Result<(), EmumbleError> {
    store.set_audio_settings(settings)?;
    store.save_config()
}

pub fn configure_ptt_audio(
    settings: &mut AudioSettings,
    shortcut: &str,
    release_delay_ms: u32,
    aec: bool,
    ns: bool,
    agc: bool,
    master_gain: f32,
    opus_frame_ms: u16,
    opus_bitrate_bps: u32,
) {
    settings.transmission_mode = TransmissionMode::PushToTalk;
    settings.ptt_shortcut = Some(shortcut.to_string());
    settings.ptt_release_delay_ms = release_delay_ms;
    settings.aec_enabled = aec;
    settings.noise_suppression_enabled = ns;
    settings.agc_enabled = agc;
    settings.master_output_gain = master_gain;
    settings.opus_frame_ms = opus_frame_ms;
    settings.opus_bitrate_bps = opus_bitrate_bps;
}

pub fn make_user_override_key(server_id: ServerId, user: UserKey) -> UserOverrideKey {
    UserOverrideKey { server_id, user }
}

pub fn store_set_user_override(
    store: &mut ConfigStore,
    key: UserOverrideKey,
    volume: f32,
    muted: bool,
) -> Result<(), EmumbleError> {
    store.set_user_override_values(key, volume, muted)?;
    store.save_user_overrides()
}

pub fn store_get_user_override(store: &ConfigStore, key: &UserOverrideKey) -> (f32, bool) {
    store.effective_user_override(key)
}

pub fn store_remove_user_override(
    store: &mut ConfigStore,
    key: &UserOverrideKey,
) -> Result<(), EmumbleError> {
    store
        .remove_user_override(key)
        .ok_or_else(|| EmumbleError::not_found(format!("user override '{key}'")))?;
    store.save_user_overrides()
}

pub fn store_vdo_settings(store: &ConfigStore) -> VdoSettings {
    store.vdo_settings().clone()
}

pub fn store_save_vdo_settings(
    store: &mut ConfigStore,
    settings: VdoSettings,
) -> Result<(), EmumbleError> {
    store.set_vdo_settings(settings)?;
    store.save_config()
}

pub fn store_ui_settings(store: &ConfigStore) -> UiSettings {
    store.ui_settings().clone()
}

pub fn store_save_ui_settings(
    store: &mut ConfigStore,
    settings: UiSettings,
) -> Result<(), EmumbleError> {
    store.set_ui_settings(settings)?;
    store.save_config()
}

pub fn new_vdo_default() -> VdoSettings {
    VdoSettings::default()
}

pub fn new_ui_default() -> UiSettings {
    UiSettings::default()
}

pub fn configure_vad_audio(settings: &mut AudioSettings, vad_hold_ms: u32, master_gain: f32) {
    settings.transmission_mode = TransmissionMode::Vad;
    settings.vad_hold_ms = vad_hold_ms;
    settings.master_output_gain = master_gain;
}

pub fn assert_ptt_audio_matches(
    settings: &AudioSettings,
    expected_shortcut: &str,
    expected_release_delay_ms: u32,
    expected_gain: f32,
    expected_opus_frame_ms: u16,
    expected_opus_bitrate_bps: u32,
) {
    assert_eq!(settings.transmission_mode, TransmissionMode::PushToTalk);
    assert_eq!(settings.ptt_shortcut.as_deref(), Some(expected_shortcut));
    assert_eq!(settings.ptt_release_delay_ms, expected_release_delay_ms);
    assert!(settings.aec_enabled);
    assert!(settings.noise_suppression_enabled);
    assert!(settings.agc_enabled);
    assert!((settings.master_output_gain - expected_gain).abs() < 1e-5);
    assert_eq!(settings.opus_frame_ms, expected_opus_frame_ms);
    assert_eq!(settings.opus_bitrate_bps, expected_opus_bitrate_bps);
}

pub fn assert_vad_audio_matches(
    settings: &AudioSettings,
    expected_vad_hold_ms: u32,
    expected_gain: f32,
) {
    assert_eq!(settings.transmission_mode, TransmissionMode::Vad);
    assert_eq!(settings.vad_hold_ms, expected_vad_hold_ms);
    assert!((settings.master_output_gain - expected_gain).abs() < 1e-5);
}

pub fn audio_master_gain(settings: &AudioSettings) -> f32 {
    settings.master_output_gain
}

pub fn vdo_signaling_url(settings: &VdoSettings) -> &str {
    &settings.signaling_url
}

pub fn vdo_set_signaling_url(settings: &mut VdoSettings, url: &str) {
    settings.signaling_url = url.to_string();
}

pub fn assert_custom_vdo_and_ui_persisted(
    reloaded_vdo: &VdoSettings,
    expected_vdo: &VdoSettings,
    reloaded_ui: &UiSettings,
    expected_ui: &UiSettings,
) {
    assert_eq!(reloaded_vdo.signaling_url, expected_vdo.signaling_url);
    assert_eq!(
        reloaded_vdo.include_system_audio,
        expected_vdo.include_system_audio
    );
    assert_eq!(reloaded_vdo.default_preset, expected_vdo.default_preset);
    assert_eq!(
        reloaded_vdo.preferred_encoder,
        expected_vdo.preferred_encoder
    );
    assert_eq!(reloaded_ui.theme, expected_ui.theme);
    assert_eq!(reloaded_ui.density, expected_ui.density);
    assert_eq!(
        reloaded_ui.minimize_to_tray_on_close,
        expected_ui.minimize_to_tray_on_close
    );
    assert_eq!(reloaded_ui.mute_shortcut, expected_ui.mute_shortcut);
    assert_eq!(reloaded_ui.deafen_shortcut, expected_ui.deafen_shortcut);
}

pub fn configure_custom_vdo_and_ui(
    vdo: &mut VdoSettings,
    ui: &mut UiSettings,
    signaling_url: &str,
    turn_credential: &str,
) {
    vdo.signaling_url = signaling_url.to_string();
    vdo.stun_servers = vec!["stun:stun.l.google.com:19302".to_string()];
    vdo.turn_servers = vec![emumble_core::config::vdo::TurnServerConfig {
        url: "turn:turn.example.org:3478".to_string(),
        username: Some("emumble_turn".to_string()),
        credential: Some(turn_credential.to_string()),
    }];
    vdo.default_preset = VdoPreset::P1080_60;
    vdo.preferred_encoder = VdoEncoderPreference::Vaapi;
    vdo.include_system_audio = true;

    ui.theme = UiTheme::Dark;
    ui.density = UiDensity::Compact;
    ui.minimize_to_tray_on_close = true;
    ui.mute_shortcut = Some("Ctrl+Shift+M".to_string());
    ui.deafen_shortcut = Some("Ctrl+Shift+D".to_string());
}
