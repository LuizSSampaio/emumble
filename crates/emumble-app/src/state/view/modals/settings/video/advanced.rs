//! Advanced encoder, custom bitrate, and network relay controls for Screen Share settings.

use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::super::theme;
use super::super::controls::{Filter, setting_row, space, update_button_enabled, update_choice};

pub(super) fn effective_custom_bitrate(draft: &emumble_core::AppSettingsSnapshot) -> u32 {
    match &draft.vdo.default_preset {
        VdoPreset::Custom { bitrate_kbps } => *bitrate_kbps,
        _ => draft.vdo.custom_bitrate_kbps.unwrap_or(4_000).max(100),
    }
}

pub(super) fn custom_bitrate_row(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Option<El> {
    let current = &draft.vdo.default_preset;
    let custom_bitrate = effective_custom_bitrate(draft);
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
    setting_row(
        "settings-vdo-custom-bitrate",
        filter,
        "Custom bitrate",
        "Bitrate cap in kbps for custom or fixed presets.",
        &["vdo", "screen share", "bitrate", "custom", "quality"],
        row()
            .gap(space(tok::space::S1))
            .items_center()
            .child(update_button_enabled(
                "settings-vdo-bitrate-down",
                "−",
                lower,
                custom_bitrate > 100,
            ))
            .child(
                text(format!("{custom_bitrate} kbps"))
                    .key("settings-vdo-bitrate-value")
                    .font(type_::MONO_CAPTION.mono())
                    .color(t.text),
            )
            .child(update_button_enabled(
                "settings-vdo-bitrate-up",
                "+",
                higher,
                custom_bitrate < 100_000,
            )),
    )
}

pub(super) fn encoder_rows(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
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

pub(super) fn network_rows(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    let t = theme::current_theme();
    vec![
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
