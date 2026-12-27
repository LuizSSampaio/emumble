//! Screen Share/VDO.ninja and Interface tabs of the Settings modal.

use emumble_core::config::{UiDensity, UiTheme, VdoEncoderPreference, VdoPreset};
use rune::tok::{self, type_};
use rune::{El, col, text};

use super::super::super::super::AppState;
use super::super::super::widgets::line;
use super::update_button;

pub(super) fn screen_tab(s: &AppState) -> El {
    let draft = s.settings_panel.draft.clone();
    let t = tok::theme(true);
    let mut tab = col().key("settings-screen-share-tab").gap(2.0);
    let preset_label = format!("{:?}", draft.vdo.default_preset);
    tab = tab.child(line(
        "settings-vdo-default-quality",
        format!("Default Quality Preset: {preset_label}"),
        false,
    ));
    for (preset, label, key) in [
        (VdoPreset::P720_30, "720p30", "720p30"),
        (VdoPreset::P720_60, "720p60", "720p60"),
        (VdoPreset::P1080_30, "1080p30", "1080p30"),
        (VdoPreset::P1080_60, "1080p60", "1080p60"),
        (VdoPreset::Source, "Source", "source"),
    ] {
        let mut next = draft.clone();
        next.vdo.default_preset = preset;
        tab = tab.child(update_button(
            &format!("settings-vdo-preset-{key}"),
            label,
            next,
        ));
    }
    tab = tab.child(line(
        "settings-vdo-encoder",
        format!(
            "Preferred Encoder: {:?} | Capability check: {}",
            draft.vdo.preferred_encoder,
            encoder_capability_readout()
        ),
        false,
    ));
    for (encoder, label, key) in [
        (VdoEncoderPreference::Auto, "Auto HW", "auto"),
        (VdoEncoderPreference::Nvenc, "NVENC", "nvenc"),
        (VdoEncoderPreference::Vaapi, "VAAPI", "vaapi"),
        (
            VdoEncoderPreference::MediaFoundation,
            "MediaFoundation",
            "mediafoundation",
        ),
        (VdoEncoderPreference::Software, "Software", "software"),
    ] {
        let mut next = draft.clone();
        next.vdo.preferred_encoder = encoder;
        tab = tab.child(update_button(
            &format!("settings-vdo-encoder-{key}"),
            label,
            next,
        ));
    }
    tab = tab.child(line(
        "settings-vdo-signaling-url",
        format!("Signaling WebSocket URL: {}", draft.vdo.signaling_url),
        true,
    ));
    tab = tab.child(line(
        "settings-vdo-stun",
        format!(
            "STUN servers: {} | TURN servers: {}",
            draft.vdo.stun_servers.len(),
            draft.vdo.turn_servers.len()
        ),
        true,
    ));
    let mut audio_next = draft.clone();
    audio_next.vdo.include_system_audio = !draft.vdo.include_system_audio;
    tab.child(line(
        "settings-vdo-system-audio",
        format!(
            "Default Desktop Audio: {}",
            if draft.vdo.include_system_audio {
                "ON"
            } else {
                "OFF"
            }
        ),
        false,
    ))
    .child(update_button(
        "settings-vdo-system-audio-toggle",
        "Toggle Default Desktop Audio",
        audio_next,
    ))
    .child(
        text(format!(
            "Encoder backend: {}",
            if cfg!(target_os = "windows") {
                "MediaFoundation"
            } else {
                "VAAPI / Software"
            }
        ))
        .font(type_::LABEL)
        .color(t.text_secondary),
    )
}

pub(super) fn interface_tab(s: &AppState) -> El {
    let draft = s.settings_panel.draft.clone();
    let mut tab = col().key("settings-interface-tab").gap(2.0);
    tab = tab.child(line(
        "settings-ui-theme",
        format!("Theme: {:?}", draft.ui.theme),
        false,
    ));
    for (theme, label, key) in [
        (UiTheme::Dark, "Dark", "dark"),
        (UiTheme::Light, "Light", "light"),
        (UiTheme::System, "System", "system"),
    ] {
        let mut next = draft.clone();
        next.ui.theme = theme;
        tab = tab.child(update_button(&format!("settings-theme-{key}"), label, next));
    }
    tab = tab.child(line(
        "settings-ui-density",
        format!("Density: {:?}", draft.ui.density),
        false,
    ));
    for (density, label, key) in [
        (UiDensity::Compact, "Compact", "compact"),
        (UiDensity::Standard, "Standard", "standard"),
    ] {
        let mut next = draft.clone();
        next.ui.density = density;
        tab = tab.child(update_button(
            &format!("settings-density-{key}"),
            label,
            next,
        ));
    }
    tab = tab.child(line(
        "settings-ui-shortcuts",
        format!(
            "Mute Shortcut: {} | Deafen Shortcut: {}",
            draft.ui.mute_shortcut.as_deref().unwrap_or("unbound"),
            draft.ui.deafen_shortcut.as_deref().unwrap_or("unbound")
        ),
        true,
    ));
    let mut mute_next = draft.clone();
    mute_next.ui.mute_shortcut = Some("Ctrl+M".to_owned());
    let mut deafen_next = draft.clone();
    deafen_next.ui.deafen_shortcut = Some("Ctrl+D".to_owned());
    tab = tab
        .child(update_button(
            "settings-ui-mute-shortcut-bind",
            "Bind Mute Shortcut (Ctrl+M)",
            mute_next,
        ))
        .child(update_button(
            "settings-ui-deafen-shortcut-bind",
            "Bind Deafen Shortcut (Ctrl+D)",
            deafen_next,
        ));
    let mut tray_next = draft.clone();
    tray_next.ui.minimize_to_tray_on_close = !draft.ui.minimize_to_tray_on_close;
    tab.child(line(
        "settings-ui-minimize-tray",
        format!(
            "Minimize to tray on close: {}",
            if draft.ui.minimize_to_tray_on_close {
                "ON"
            } else {
                "OFF"
            }
        ),
        false,
    ))
    .child(update_button(
        "settings-ui-minimize-tray-toggle",
        "Toggle Minimize to Tray",
        tray_next,
    ))
}

pub(super) fn t_accent() -> rune::Color {
    tok::accent(4, true)
}

fn encoder_capability_readout() -> &'static str {
    if cfg!(target_os = "windows") {
        "NVENC / MediaFoundation / Software (probed at capture)"
    } else if cfg!(target_os = "linux") {
        "VAAPI / Software (probed at capture)"
    } else {
        "Auto / Software"
    }
}
