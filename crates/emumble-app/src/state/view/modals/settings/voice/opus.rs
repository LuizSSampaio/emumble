//! Opus bitrate, frame-size, and VBR rows for the Settings popup.

use rune::tok;
use rune::{El, row};

use super::super::controls::{Filter, setting_row, space, toggle_control, update_choice};

pub(super) fn opus_rows(
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    let mut bitrates = row()
        .key("settings-opus-bitrates")
        .gap(space(tok::space::S1));
    for (bps, label, key) in [
        (24_000u32, "24 kbps", "24"),
        (40_000, "40 kbps", "40"),
        (64_000, "64 kbps", "64"),
        (96_000, "96 kbps", "96"),
    ] {
        let mut next = draft.clone();
        next.audio.opus_bitrate_bps = bps;
        bitrates = bitrates.child(update_choice(
            &format!("settings-opus-bitrate-{key}"),
            label,
            draft.audio.opus_bitrate_bps == bps,
            next,
        ));
    }
    let mut frames = row().key("settings-opus-frames").gap(space(tok::space::S1));
    for (ms, label, key) in [(10u16, "10 ms", "10"), (20, "20 ms", "20")] {
        let mut next = draft.clone();
        next.audio.opus_frame_ms = ms;
        frames = frames.child(update_choice(
            &format!("settings-opus-frame-{key}"),
            label,
            draft.audio.opus_frame_ms == ms,
            next,
        ));
    }
    let mut vbr_next = draft.clone();
    vbr_next.audio.opus_vbr = !draft.audio.opus_vbr;
    vec![
        setting_row(
            "settings-opus-bitrate",
            filter,
            "Opus bitrate",
            &format!("Current target: {} bps", draft.audio.opus_bitrate_bps),
            &["opus", "bitrate", "quality", "encoding"],
            bitrates,
        ),
        setting_row(
            "settings-opus-frame",
            filter,
            "Opus frame size",
            "Latency versus packet efficiency.",
            &["opus", "frame", "latency", "encoding"],
            frames,
        ),
        setting_row(
            "settings-opus-vbr",
            filter,
            "Variable bitrate (VBR)",
            "Use fewer bits during silence and simple audio.",
            &["opus", "vbr", "variable", "bitrate", "encoding"],
            toggle_control(
                "settings-opus-vbr-control",
                "VBR",
                draft.audio.opus_vbr,
                vbr_next,
            ),
        ),
    ]
}
