//! Control bar builders for local preview and remote viewer video stage tiles.

use emumble_core::VdoStreamInfoDto;
use rune::tok;
use rune::{El, row};

use super::super::super::icons;
use super::super::super::widgets::{icon_action_enabled, icon_button, icon_button_enabled, line};
use crate::state::models::StreamControl;
use crate::state::{AppState, StageLayout, UiAction, theme};

const MAX_STREAM_GAIN_MILLIS: u16 = 2_000;

pub(super) fn render_controls(
    s: &AppState,
    stream: &VdoStreamInfoDto,
    sid: &str,
    control: StreamControl,
    is_local: bool,
    show_advanced: bool,
) -> El {
    let mut controls = row()
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .w_full();
    if is_local {
        let paused = s.stage.local_preview_paused;
        controls = controls.child(icon_button(
            &format!("stream-preview-pause-{sid}"),
            &format!("stream-preview-pause-{sid}-icon"),
            if paused {
                "Resume Preview"
            } else {
                "Pause Preview"
            },
            if paused { &icons::PLAY } else { &icons::PAUSE },
            if paused {
                theme::current_accent(4)
            } else {
                theme::current_accent(3)
            },
            UiAction::ToggleLocalPreviewPaused,
        ));
        if stream.has_audio {
            let audio_muted = s.stage.share_audio_muted;
            controls = controls.child(icon_button(
                &format!("stream-share-audio-mute-{sid}"),
                &format!("stream-share-audio-mute-{sid}-icon"),
                if audio_muted {
                    "Unmute Audio"
                } else {
                    "Mute Audio"
                },
                if audio_muted {
                    &icons::VOLUME_OFF
                } else {
                    &icons::VOLUME
                },
                if audio_muted {
                    theme::current_accent(2)
                } else {
                    theme::current_accent(4)
                },
                UiAction::ToggleShareAudioMute,
            ));
        }
        if show_advanced {
            controls = controls.child(icon_button(
                &format!("stream-stats-toggle-{sid}"),
                &format!("stream-stats-toggle-{sid}-icon"),
                "Stats",
                &icons::STATS,
                theme::current_accent(0),
                UiAction::ToggleStreamStats(sid.to_owned()),
            ));
        }
        controls = controls.child(icon_button_enabled(
            &format!("stream-focus-{sid}"),
            &format!("stream-focus-{sid}-icon"),
            "Focus",
            &icons::FOCUS,
            theme::current_accent(0),
            UiAction::FocusStream(sid.to_owned()),
            !is_focused(s, sid),
        ));
        controls = controls.child(icon_button(
            &format!("stream-stop-share-{sid}"),
            &format!("stream-stop-share-{sid}-icon"),
            "Stop Sharing",
            &icons::CLOSE,
            theme::current_accent(2),
            UiAction::StopSharing,
        ));
        return controls;
    }

    let t = theme::current_theme();
    controls = controls.child(icon_button(
        &format!("stream-mute-{sid}"),
        &format!("stream-mute-{sid}-icon"),
        if control.muted { "Unmute" } else { "Mute" },
        if control.muted {
            &icons::MIC_OFF
        } else {
            &icons::MIC
        },
        if control.muted {
            theme::current_accent(2)
        } else {
            theme::current_accent(4)
        },
        UiAction::SetStreamMuted {
            stream_id: sid.to_owned(),
            muted: !control.muted,
        },
    ));
    controls = controls.child(icon_action_enabled(
        &format!("stream-volume-down-{sid}"),
        &format!("stream-volume-down-{sid}-icon"),
        &icons::MINUS,
        t.text_secondary,
        UiAction::SetStreamGain {
            stream_id: sid.to_owned(),
            gain_millis: control.gain_millis.saturating_sub(100),
        },
        control.gain_millis > 0,
    ));
    controls = controls.child(line(
        &format!("stream-volume-{sid}"),
        format!("{}%", u32::from(control.gain_millis) / 10),
        true,
    ));
    controls = controls.child(icon_action_enabled(
        &format!("stream-volume-up-{sid}"),
        &format!("stream-volume-up-{sid}-icon"),
        &icons::PLUS,
        t.text_secondary,
        UiAction::SetStreamGain {
            stream_id: sid.to_owned(),
            gain_millis: control
                .gain_millis
                .saturating_add(100)
                .min(MAX_STREAM_GAIN_MILLIS),
        },
        control.gain_millis < MAX_STREAM_GAIN_MILLIS,
    ));
    if show_advanced {
        controls = controls.child(icon_button(
            &format!("stream-stats-toggle-{sid}"),
            &format!("stream-stats-toggle-{sid}-icon"),
            "Stats",
            &icons::STATS,
            theme::current_accent(0),
            UiAction::ToggleStreamStats(sid.to_owned()),
        ));
    }
    controls = controls.child(icon_button_enabled(
        &format!("stream-focus-{sid}"),
        &format!("stream-focus-{sid}-icon"),
        "Focus",
        &icons::FOCUS,
        theme::current_accent(0),
        UiAction::FocusStream(sid.to_owned()),
        !is_focused(s, sid),
    ));
    controls.child(icon_button(
        &format!("stream-stop-{sid}"),
        &format!("stream-stop-{sid}-icon"),
        "Stop Watching",
        &icons::CLOSE,
        theme::current_accent(2),
        UiAction::StopWatchingStream(sid.to_owned()),
    ))
}

fn is_focused(s: &AppState, sid: &str) -> bool {
    s.stage.layout == StageLayout::Focus && s.stage.focused_stream.as_deref() == Some(sid)
}
