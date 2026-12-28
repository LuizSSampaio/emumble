//! Screen Share/VDO.ninja sections for the Settings popup.

use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::AppState;
use super::super::super::super::theme;
use super::controls::{
    Filter, section, setting_row, space, toggle_control, update_button, update_choice,
};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(quality) = section(
        "settings-vdo-quality-section",
        "Screen Share Quality",
        quality_rows(&draft, filter),
    ) {
        out.push(quality);
    }
    if let Some(encoder) = section(
        "settings-vdo-encoder-section",
        "Video Encoder",
        encoder_rows(&draft, filter),
    ) {
        out.push(encoder);
    }
    if let Some(audio) = section(
        "settings-vdo-audio-section",
        "Desktop Audio & Network",
        audio_network_rows(&draft, filter),
    ) {
        out.push(audio);
    }
    out
}

fn preset_label(preset: &VdoPreset) -> String {
    match preset {
        VdoPreset::P720_30 => "720p30".to_owned(),
        VdoPreset::P720_60 => "720p60".to_owned(),
        VdoPreset::P1080_30 => "1080p30".to_owned(),
        VdoPreset::P1080_60 => "1080p60".to_owned(),
        VdoPreset::Source => "Source".to_owned(),
        VdoPreset::Custom { bitrate_kbps } => format!("Custom ({bitrate_kbps} kbps)"),
    }
}

fn quality_rows(draft: &emumble_core::AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let current = &draft.vdo.default_preset;
    let custom_bitrate = match current {
        VdoPreset::Custom { bitrate_kbps } => *bitrate_kbps,
        _ => draft.vdo.custom_bitrate_kbps.unwrap_or(4_000).max(100),
    };
    let mut presets = row()
        .key("settings-vdo-presets")
        .gap(space(tok::space::S1))
        .flex_wrap();
    for (preset, label, key) in [
        (VdoPreset::P720_30, "720p30", "720p30"),
        (VdoPreset::P720_60, "720p60", "720p60"),
        (VdoPreset::P1080_30, "1080p30", "1080p30"),
        (VdoPreset::P1080_60, "1080p60", "1080p60"),
        (VdoPreset::Source, "Source", "source"),
    ] {
        let mut next = draft.clone();
        next.vdo.default_preset = preset.clone();
        presets = presets.child(update_choice(
            &format!("settings-vdo-preset-{key}"),
            label,
            *current == preset,
            next,
        ));
    }
    let mut custom_next = draft.clone();
    custom_next.vdo.default_preset = VdoPreset::Custom {
        bitrate_kbps: custom_bitrate,
    };
    custom_next.vdo.custom_bitrate_kbps = Some(custom_bitrate);
    presets = presets.child(update_choice(
        "settings-vdo-preset-custom",
        "Custom",
        matches!(current, VdoPreset::Custom { .. }),
        custom_next,
    ));
    let lower = {
        let mut next = draft.clone();
        let value = custom_bitrate.saturating_sub(500).max(100);
        next.vdo.custom_bitrate_kbps = Some(value);
        if matches!(current, VdoPreset::Custom { .. }) {
            next.vdo.default_preset = VdoPreset::Custom {
                bitrate_kbps: value,
            };
        }
        next
    };
    let higher = {
        let mut next = draft.clone();
        let value = custom_bitrate.saturating_add(500).min(100_000);
        next.vdo.custom_bitrate_kbps = Some(value);
        if matches!(current, VdoPreset::Custom { .. }) {
            next.vdo.default_preset = VdoPreset::Custom {
                bitrate_kbps: value,
            };
        }
        next
    };
    let t = theme::current_theme();
    vec![
        setting_row(
            "settings-vdo-default-quality",
            filter,
            "Default quality preset",
            &format!(
                "Used when opening the screen share picker: {}",
                preset_label(current)
            ),
            &[
                "vdo",
                "screen share",
                "quality",
                "preset",
                "resolution",
                "fps",
            ],
            presets,
        ),
        setting_row(
            "settings-vdo-custom-bitrate",
            filter,
            "Custom bitrate",
            "Bitrate cap in kbps for custom or fixed presets.",
            &["vdo", "screen share", "bitrate", "custom", "quality"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(update_button("settings-vdo-bitrate-down", "−", lower))
                .child(
                    text(format!("{custom_bitrate} kbps"))
                        .key("settings-vdo-bitrate-value")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text),
                )
                .child(update_button("settings-vdo-bitrate-up", "+", higher)),
        ),
    ]
}

fn encoder_rows(draft: &emumble_core::AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let current = draft.vdo.preferred_encoder;
    let mut encoders = row()
        .key("settings-vdo-encoders")
        .gap(space(tok::space::S1))
        .flex_wrap();
    for (encoder, label, key) in [
        (VdoEncoderPreference::Auto, "Auto", "auto"),
        (VdoEncoderPreference::Nvenc, "NVENC", "nvenc"),
        (VdoEncoderPreference::Vaapi, "VAAPI", "vaapi"),
        (VdoEncoderPreference::Qsv, "QSV", "qsv"),
        (VdoEncoderPreference::Amf, "AMF", "amf"),
        (
            VdoEncoderPreference::MediaFoundation,
            "MediaFoundation",
            "mediafoundation",
        ),
        (VdoEncoderPreference::Software, "Software", "software"),
    ] {
        let mut next = draft.clone();
        next.vdo.preferred_encoder = encoder;
        encoders = encoders.child(update_choice(
            &format!("settings-vdo-encoder-{key}"),
            label,
            current == encoder,
            next,
        ));
    }
    vec![setting_row(
        "settings-vdo-encoder",
        filter,
        "Preferred encoder",
        &format!("Current: {:?} · {}", current, encoder_capability_readout()),
        &[
            "vdo",
            "screen share",
            "encoder",
            "hardware",
            "nvenc",
            "vaapi",
            "software",
        ],
        encoders,
    )]
}

fn audio_network_rows(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    let mut audio_next = draft.clone();
    audio_next.vdo.include_system_audio = !draft.vdo.include_system_audio;
    let t = theme::current_theme();
    vec![
        setting_row(
            "settings-vdo-system-audio",
            filter,
            "Include desktop audio by default",
            "Start screen shares with system audio capture enabled.",
            &[
                "vdo",
                "screen share",
                "audio",
                "desktop",
                "system audio",
                "loopback",
            ],
            toggle_control(
                "settings-vdo-system-audio-toggle",
                "Desktop audio",
                draft.vdo.include_system_audio,
                audio_next,
            ),
        ),
        setting_row(
            "settings-vdo-signaling-url",
            filter,
            "Signaling WebSocket URL",
            &draft.vdo.signaling_url,
            &[
                "vdo",
                "ninja",
                "signaling",
                "websocket",
                "url",
                "server",
                "network",
            ],
            text(draft.vdo.signaling_url.clone())
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary),
        ),
        setting_row(
            "settings-vdo-stun",
            filter,
            "STUN / TURN relays",
            &format!(
                "{} STUN server(s) · {} TURN server(s)",
                draft.vdo.stun_servers.len(),
                draft.vdo.turn_servers.len()
            ),
            &["vdo", "ninja", "stun", "turn", "relay", "ice", "network"],
            text(format!(
                "{} STUN · {} TURN",
                draft.vdo.stun_servers.len(),
                draft.vdo.turn_servers.len()
            ))
            .font(type_::MONO_CAPTION.mono())
            .color(t.text_secondary),
        ),
    ]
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
