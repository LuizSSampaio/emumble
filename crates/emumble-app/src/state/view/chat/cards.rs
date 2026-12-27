//! Interactive VDO.ninja stream cards and "Live in Channel" strip.
//! Copy Browser Link uses `rune::clipboard` through `Tx::copy` in the shell.

use super::super::super::theme;
use emumble_core::VdoChannelStreamDto;
use rune::tok::{self, type_};
use rune::{El, row};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{badge, button, card, line};

pub(super) fn current_channel_streams(s: &AppState) -> Vec<&VdoChannelStreamDto> {
    let Some(channel_id) = s.current_channel_id() else {
        return Vec::new();
    };
    s.vdo_channel_streams
        .get(&channel_id)
        .map(|streams| streams.iter().collect())
        .unwrap_or_default()
}

pub(super) fn live_stream_strip(s: &AppState) -> Option<El> {
    let streams = current_channel_streams(s);
    if streams.is_empty() {
        return None;
    }
    let t = theme::current_theme();
    let mut strip = row()
        .key("live-in-channel-strip")
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .child(
            rune::text("Live in Channel")
                .font(type_::LABEL)
                .color(theme::current_accent(4)),
        );
    for stream in streams {
        strip = strip.child(badge(
            &format!("live-badge-{}", stream.stream_id),
            stream.label.clone(),
            t.text,
            t.card,
        ));
    }
    Some(strip)
}

pub(super) fn render_stream_card(s: &AppState, stream: &VdoChannelStreamDto) -> El {
    let t = theme::current_theme();
    let sid = stream.stream_id.clone();
    let watched = s.chat.watched_streams.contains(&sid);
    let metrics = s.vdo_metrics.get(&sid);
    let mut children = vec![
        line(
            &format!("stream-card-sharer-{sid}"),
            format!(
                "Sharer: {}",
                stream.publisher_name.as_deref().unwrap_or("Unknown")
            ),
            false,
        ),
        line(
            &format!("stream-card-title-{sid}"),
            format!("Stream: {}", stream.label),
            true,
        ),
        line(
            &format!("stream-card-quality-{sid}"),
            format!("Quality: {}", stream.quality_summary),
            true,
        ),
    ];
    if let Some(m) = metrics {
        children.push(badge(
            &format!("stream-card-stats-{sid}"),
            format!(
                "{}x{} @ {:.0}fps | {} kbps | RTT {} ms",
                m.width,
                m.height,
                m.fps_centi as f32 / 100.0,
                m.bitrate_kbps,
                m.rtt_ms
            ),
            t.text_secondary,
            t.card,
        ));
    }
    if stream.has_audio {
        children.push(badge(
            &format!("stream-card-audio-{sid}"),
            "Desktop Audio",
            t.text_secondary,
            t.card,
        ));
    }
    if stream.password_protected {
        children.push(badge(
            &format!("stream-card-lock-{sid}"),
            if stream.unlocked {
                "Unlocked"
            } else {
                "Locked (password required)"
            },
            theme::current_accent(3),
            t.card,
        ));
    }
    let ended = s
        .vdo_streams
        .get(&sid)
        .is_some_and(|info| info.state == emumble_core::VdoStreamStateDto::Stopped);
    children.push(badge(
        &format!("stream-card-state-{sid}"),
        if ended {
            "Ended"
        } else if stream.subscribed {
            "Watching / Live"
        } else if stream.unlocked || !stream.password_protected {
            "Live"
        } else {
            "Password required"
        },
        theme::current_accent(4),
        t.card,
    ));

    let mut actions = row()
        .key(format!("stream-card-actions-{sid}"))
        .gap(theme::current_space(tok::space::S1));
    actions = actions.child(button(
        &format!("stream-card-watch-{sid}"),
        if watched { "Stop Watching" } else { "Watch" },
        if watched {
            UiAction::StopWatchingStream(sid.clone())
        } else {
            UiAction::WatchStream {
                stream_id: sid.clone(),
                password: None,
            }
        },
    ));
    actions = actions.child(button(
        &format!("stream-card-copy-{sid}"),
        "Copy Browser Link",
        UiAction::CopyStreamLink(sid.clone()),
    ));
    if stream.password_protected && !stream.unlocked {
        let draft = s
            .chat
            .password_drafts
            .get(&sid)
            .cloned()
            .unwrap_or_default();
        actions = actions.child(
            row()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(
                    rune::text(format!("Password: {}", "*".repeat(draft.chars().count())))
                        .key(format!("stream-card-password-field-{sid}"))
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                )
                .child(button(
                    &format!("stream-card-password-submit-{sid}"),
                    "Unlock",
                    UiAction::SubmitStreamPassword {
                        stream_id: sid.clone(),
                        password: draft,
                    },
                )),
        );
    }
    children.push(actions);
    card(
        &format!("vdo-stream-card-{sid}"),
        "VDO.ninja Screen Share",
        children,
    )
}
