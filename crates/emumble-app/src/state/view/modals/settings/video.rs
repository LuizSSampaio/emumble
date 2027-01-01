//! Screen Share sections for the Settings popup.

mod advanced;

use emumble_core::config::VdoPreset;
use rune::tok;
use rune::{El, row};

use super::super::super::super::AppState;
use super::controls::{Filter, section, setting_row, space, toggle_control, update_choice};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let show_advanced = draft.ui.show_advanced_screen_share;
    let mut out = Vec::new();
    if let Some(quality) = section(
        "settings-vdo-quality-section",
        "Screen Share Quality",
        quality_rows(&draft, filter, show_advanced),
    ) {
        out.push(quality);
    }
    if show_advanced
        && let Some(encoder) = section(
            "settings-vdo-encoder-section",
            "Video Encoder",
            advanced::encoder_rows(&draft, filter),
        )
    {
        out.push(encoder);
    }
    if let Some(audio) = section(
        "settings-vdo-audio-section",
        "Preview & Desktop Audio",
        preview_and_audio_rows(&draft, filter),
    ) {
        out.push(audio);
    }
    if show_advanced
        && let Some(network) = section(
            "settings-vdo-network-section",
            "Network & Relays",
            advanced::network_rows(&draft, filter),
        )
    {
        out.push(network);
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

fn quality_rows(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
    show_advanced: bool,
) -> Vec<Option<El>> {
    let current = &draft.vdo.default_preset;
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
    if show_advanced {
        let custom_bitrate = advanced::effective_custom_bitrate(draft);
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
    }
    let mut rows = vec![setting_row(
        "settings-vdo-default-quality",
        filter,
        "Default quality preset",
        &format!(
            "Used when starting a screen share: {}",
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
    )];
    if show_advanced {
        rows.push(advanced::custom_bitrate_row(draft, filter));
    }
    rows
}

fn preview_and_audio_rows(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    let mut auto_pause_next = draft.clone();
    auto_pause_next.vdo.auto_pause_preview_in_background =
        !draft.vdo.auto_pause_preview_in_background;
    let mut audio_next = draft.clone();
    audio_next.vdo.include_system_audio = !draft.vdo.include_system_audio;
    let mut advanced_next = draft.clone();
    advanced_next.ui.show_advanced_screen_share = !draft.ui.show_advanced_screen_share;
    vec![
        setting_row(
            "settings-vdo-auto-pause-preview",
            filter,
            "Auto-pause preview in background",
            "Pause your local share preview when emumble is unfocused or hidden; viewers still see your stream.",
            &[
                "screen share",
                "preview",
                "pause",
                "background",
                "focus",
                "tray",
            ],
            toggle_control(
                "settings-vdo-auto-pause-preview-toggle",
                "Auto-pause preview",
                draft.vdo.auto_pause_preview_in_background,
                auto_pause_next,
            ),
        ),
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
            "settings-vdo-show-advanced",
            filter,
            "Show advanced screen share options",
            "Show encoder, custom bitrate, relay, password, and stream stats controls.",
            &[
                "vdo",
                "screen share",
                "advanced",
                "encoder",
                "bitrate",
                "stats",
                "relay",
            ],
            toggle_control(
                "settings-vdo-show-advanced-toggle",
                "Advanced screen share options",
                draft.ui.show_advanced_screen_share,
                advanced_next,
            ),
        ),
    ]
}
