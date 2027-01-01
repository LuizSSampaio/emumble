//! Context menus for the video stage and local/remote stream tiles.

use emumble_core::VdoRoleDto;
use rune::{row, tok};

use super::super::super::models::StageLayout;
use super::super::super::{AppState, UiAction, theme};
use super::super::icons;
use super::super::widgets::icon_action_enabled;
use super::{ContextMenuEntry, FloatingContextMenu};

mod viewer;

pub(in crate::state::view) use viewer::attach_image_viewer_menu;

pub(super) fn populate_video_tile(s: &AppState, stream_id: &str, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let info = s.vdo_streams.get(stream_id);
    let discovered = s
        .vdo_channel_streams
        .values()
        .flatten()
        .find(|st| st.stream_id == stream_id);
    let is_local = info.is_some_and(|st| st.role == VdoRoleDto::Publish)
        || discovered.is_some_and(|st| st.local_owned);
    let has_audio =
        info.is_some_and(|st| st.has_audio) || discovered.is_some_and(|st| st.has_audio);
    let invite = discovered
        .map(|st| st.invite_url.clone())
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| format!("https://vdo.ninja/?view={stream_id}"));
    let control = s.stage.control(stream_id);

    menu.push(ContextMenuEntry::header(
        "context-video-tile-title",
        info.map(|st| st.label.clone())
            .or_else(|| discovered.map(|st| st.label.clone()))
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| format!("Stream {stream_id}")),
    ));

    if is_local {
        let paused = s.stage.local_preview_paused;
        menu.push(ContextMenuEntry::action(
            "context-tile-pause-preview",
            if paused {
                "Resume Preview"
            } else {
                "Pause Preview"
            },
            if paused { &icons::PLAY } else { &icons::PAUSE },
            if paused {
                green
            } else {
                theme::current_accent(3)
            },
            UiAction::ToggleLocalPreviewPaused,
        ));
        if has_audio {
            let muted = s.stage.share_audio_muted;
            menu.push(ContextMenuEntry::action(
                "context-tile-audio-mute",
                if muted { "Unmute Audio" } else { "Mute Audio" },
                if muted {
                    &icons::VOLUME
                } else {
                    &icons::VOLUME_OFF
                },
                if muted { green } else { red },
                UiAction::ToggleShareAudioMute,
            ));
        }
    } else {
        menu.push(ContextMenuEntry::action(
            "context-tile-mute",
            if control.muted {
                "Unmute Stream"
            } else {
                "Mute Stream"
            },
            if control.muted {
                &icons::VOLUME
            } else {
                &icons::VOLUME_OFF
            },
            if control.muted { green } else { red },
            UiAction::SetStreamMuted {
                stream_id: stream_id.to_owned(),
                muted: !control.muted,
            },
        ));
        menu.push(ContextMenuEntry::secondary(
            "context-tile-volume-label",
            format!("Volume: {}% (0%-200%)", u32::from(control.gain_millis) / 10),
        ));
        menu.push(ContextMenuEntry::custom(
            row()
                .gap(theme::current_space(tok::space::S1))
                .child(icon_action_enabled(
                    "context-tile-volume-down",
                    "context-tile-volume-down-icon",
                    &icons::MINUS,
                    blue,
                    UiAction::SetStreamGain {
                        stream_id: stream_id.to_owned(),
                        gain_millis: control.gain_millis.saturating_sub(100),
                    },
                    control.gain_millis > 0,
                ))
                .child(icon_action_enabled(
                    "context-tile-volume-up",
                    "context-tile-volume-up-icon",
                    &icons::PLUS,
                    blue,
                    UiAction::SetStreamGain {
                        stream_id: stream_id.to_owned(),
                        gain_millis: control.gain_millis.saturating_add(100).min(2000),
                    },
                    control.gain_millis < 2000,
                )),
        ));
        if control.gain_millis != 1_000 {
            menu.push(ContextMenuEntry::action(
                "context-tile-volume-reset",
                "Reset Volume (100%)",
                &icons::REFRESH,
                blue,
                UiAction::SetStreamGain {
                    stream_id: stream_id.to_owned(),
                    gain_millis: 1_000,
                },
            ));
        }
    }

    let is_focused = s.stage.layout == StageLayout::Focus
        && s.stage.focused_stream.as_deref() == Some(stream_id);
    menu.push(ContextMenuEntry::action(
        "context-tile-focus",
        if is_focused {
            "Grid View"
        } else {
            "Focus Stream"
        },
        if is_focused {
            &icons::GRID
        } else {
            &icons::FOCUS
        },
        blue,
        if is_focused {
            UiAction::SetStageLayout(StageLayout::Grid)
        } else {
            UiAction::FocusStream(stream_id.to_owned())
        },
    ));
    menu.push(ContextMenuEntry::action(
        "context-tile-fullscreen",
        if s.stage.layout == StageLayout::Fullscreen {
            "Exit Fullscreen"
        } else {
            "Fullscreen"
        },
        if s.stage.layout == StageLayout::Fullscreen {
            &icons::COLLAPSE
        } else {
            &icons::FULLSCREEN
        },
        blue,
        UiAction::ToggleStageFullscreen,
    ));
    menu.push(ContextMenuEntry::action(
        "context-tile-stats",
        if control.stats_overlay {
            "Hide Stats Overlay"
        } else {
            "Show Stats Overlay"
        },
        &icons::STATS,
        blue,
        UiAction::ToggleStreamStats(stream_id.to_owned()),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-tile-copy-link",
        "Copy Browser Link",
        invite,
    ));
    menu.push(ContextMenuEntry::divider("context-tile-divider"));
    menu.push(ContextMenuEntry::action(
        "context-tile-stop",
        if is_local {
            "Stop Sharing"
        } else {
            "Stop Watching"
        },
        &icons::CLOSE,
        red,
        if is_local {
            UiAction::StopSharing
        } else {
            UiAction::StopWatchingStream(stream_id.to_owned())
        },
    ));
}

pub(super) fn populate_video_stage(s: &AppState, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    menu.push(ContextMenuEntry::header(
        "context-stage-title",
        "Video Stage",
    ));
    menu.push(ContextMenuEntry::action(
        "context-stage-grid",
        "Grid View",
        &icons::GRID,
        green,
        UiAction::SetStageLayout(StageLayout::Grid),
    ));
    menu.push(ContextMenuEntry::action(
        "context-stage-focus",
        "Focus View",
        &icons::FOCUS,
        blue,
        UiAction::SetStageLayout(StageLayout::Focus),
    ));
    menu.push(ContextMenuEntry::action(
        "context-stage-fullscreen",
        if s.stage.layout == StageLayout::Fullscreen {
            "Exit Fullscreen"
        } else {
            "Fullscreen"
        },
        if s.stage.layout == StageLayout::Fullscreen {
            &icons::COLLAPSE
        } else {
            &icons::FULLSCREEN
        },
        blue,
        UiAction::ToggleStageFullscreen,
    ));
    menu.push(ContextMenuEntry::divider("context-stage-divider"));
    if s.has_active_local_share() {
        menu.push(ContextMenuEntry::action(
            "context-stage-stop-share",
            "Stop Sharing",
            &icons::CLOSE,
            red,
            UiAction::StopSharing,
        ));
    } else {
        menu.push(ContextMenuEntry::action(
            "context-stage-share",
            "Share Screen",
            &icons::SCREEN_SHARE,
            green,
            UiAction::BeginScreenShare,
        ));
    }
}
