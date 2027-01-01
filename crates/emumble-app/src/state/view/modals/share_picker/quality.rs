//! Quality preset selector and custom bitrate controls for the Start Screen Share popup.

use emumble_core::config::VdoPreset;
use emumble_media::{MAX_BITRATE_KBPS, MIN_BITRATE_KBPS};
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::super::super::widgets::{button_enabled, choice_button, line};

const BITRATE_STEP_KBPS: u32 = 500;

fn preset_summary(preset: &VdoPreset, bitrate_cap_kbps: Option<u32>) -> String {
    let cap_suffix = |default_kbps: u32| match bitrate_cap_kbps {
        Some(cap) => format!("{cap} kbps (cap)"),
        None => format!("{default_kbps} kbps"),
    };
    match preset {
        VdoPreset::P720_30 => format!("720p30 · 1280x720 · 30 fps · {}", cap_suffix(2_500)),
        VdoPreset::P720_60 => format!("720p60 · 1280x720 · 60 fps · {}", cap_suffix(4_000)),
        VdoPreset::P1080_30 => format!("1080p30 · 1920x1080 · 30 fps · {}", cap_suffix(4_500)),
        VdoPreset::P1080_60 => format!("1080p60 · 1920x1080 · 60 fps · {}", cap_suffix(6_500)),
        VdoPreset::Source => format!("Source · Native · 60 fps · {}", cap_suffix(6_000)),
        VdoPreset::Custom { bitrate_kbps } => {
            format!("Custom · Native · 30 fps · {bitrate_kbps} kbps")
        }
    }
}

pub(super) fn render_quality(s: &AppState, body: &mut Vec<El>) {
    let picker = &s.share_picker;
    let current = &picker.preset;
    let mut presets = row()
        .key("share-picker-presets")
        .gap(theme::current_space(tok::space::S1))
        .flex_wrap();
    for (preset, label, key) in [
        (VdoPreset::P720_30, "720p30", "720p30"),
        (VdoPreset::P720_60, "720p60", "720p60"),
        (VdoPreset::P1080_30, "1080p30", "1080p30"),
        (VdoPreset::P1080_60, "1080p60", "1080p60"),
        (VdoPreset::Source, "Source", "source"),
    ] {
        presets = presets.child(choice_button(
            &format!("share-preset-{key}"),
            label,
            *current == preset,
            UiAction::SetSharePreset(preset),
        ));
    }
    presets = presets.child(choice_button(
        "share-preset-custom",
        "Custom",
        matches!(current, VdoPreset::Custom { .. }),
        UiAction::SetSharePreset(VdoPreset::Custom {
            bitrate_kbps: picker.custom_bitrate_kbps,
        }),
    ));
    body.push(line(
        "share-picker-quality",
        format!(
            "Quality: {}",
            preset_summary(current, s.settings.vdo.custom_bitrate_kbps)
        ),
        true,
    ));
    body.push(presets);

    if let VdoPreset::Custom { bitrate_kbps } = *current {
        let lower = bitrate_kbps
            .saturating_sub(BITRATE_STEP_KBPS)
            .max(MIN_BITRATE_KBPS);
        let higher = bitrate_kbps
            .saturating_add(BITRATE_STEP_KBPS)
            .min(MAX_BITRATE_KBPS);
        let t = theme::current_theme();
        body.push(
            row()
                .key("share-picker-custom-bitrate")
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(
                    text("Target Bitrate")
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                )
                .child(button_enabled(
                    "share-picker-bitrate-down",
                    "−",
                    UiAction::SetSharePreset(VdoPreset::Custom {
                        bitrate_kbps: lower,
                    }),
                    bitrate_kbps > MIN_BITRATE_KBPS,
                ))
                .child(
                    text(format!("{bitrate_kbps} kbps"))
                        .key("share-picker-bitrate-value")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text),
                )
                .child(button_enabled(
                    "share-picker-bitrate-up",
                    "+",
                    UiAction::SetSharePreset(VdoPreset::Custom {
                        bitrate_kbps: higher,
                    }),
                    bitrate_kbps < MAX_BITRATE_KBPS,
                )),
        );
    }
}
