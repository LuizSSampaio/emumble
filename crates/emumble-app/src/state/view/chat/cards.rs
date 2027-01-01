//! Interactive VDO.ninja stream cards and "Live in Channel" strip.
//! Copy Browser Link uses `rune::clipboard` through `Tx::copy` in the shell.

use super::super::super::theme;
use emumble_core::VdoChannelStreamDto;
use rune::tok::{self, type_};
use rune::{El, icon, row};

use super::super::super::{AppState, ContextTarget, UiAction};
use super::super::icons;
use super::super::widgets::{badge, card, icon_badge, icon_button, line, text_field};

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
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .flex_wrap()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(t.control_track)
        .child(
            row()
                .gap(4.0)
                .items_center()
                .child(
                    icon(&icons::BROADCAST, 12.0)
                        .key("live-in-channel-icon")
                        .color(theme::current_accent(4)),
                )
                .child(
                    rune::text("Live in Channel")
                        .font(type_::LABEL)
                        .color(theme::current_accent(4)),
                ),
        );
    for stream in streams {
        strip = strip.child(super::super::context_menu::attach(
            icon_badge(
                &format!("live-badge-{}", stream.stream_id),
                stream.label.clone(),
                &icons::BROADCAST,
                t.text,
                t.card,
            ),
            ContextTarget::StreamCard(stream.stream_id.clone()),
        ));
    }
    Some(strip)
}

pub(super) fn render_stream_card(s: &AppState, stream: &VdoChannelStreamDto) -> El {
    let t = theme::current_theme();
    let sid = stream.stream_id.clone();
    let watched = s.chat.watched_streams.contains(&sid);
    let show_advanced = s.settings.ui.show_advanced_screen_share;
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
    if show_advanced && let Some(m) = metrics {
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
        children.push(icon_badge(
            &format!("stream-card-audio-{sid}"),
            "Desktop Audio",
            &icons::VOLUME,
            t.text_secondary,
            t.card,
        ));
    }
    if stream.password_protected {
        children.push(icon_badge(
            &format!("stream-card-lock-{sid}"),
            if stream.unlocked {
                "Unlocked"
            } else {
                "Locked (password required)"
            },
            if stream.unlocked {
                &icons::UNLOCK
            } else {
                &icons::LOCK
            },
            theme::current_accent(3),
            t.card,
        ));
    }
    let ended = s
        .vdo_streams
        .get(&sid)
        .is_some_and(|info| info.state == emumble_core::VdoStreamStateDto::Stopped);
    children.push(icon_badge(
        &format!("stream-card-state-{sid}"),
        if ended {
            "Ended"
        } else if stream.local_owned {
            "Sharing"
        } else if stream.subscribed {
            "Watching / Live"
        } else if stream.unlocked || !stream.password_protected {
            "Live"
        } else {
            "Password required"
        },
        if ended {
            &icons::CLOSE
        } else if stream.local_owned
            || stream.subscribed
            || stream.unlocked
            || !stream.password_protected
        {
            &icons::BROADCAST
        } else {
            &icons::LOCK
        },
        if ended {
            theme::current_accent(2)
        } else {
            theme::current_accent(4)
        },
        t.card,
    ));

    let mut actions = row()
        .key(format!("stream-card-actions-{sid}"))
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .flex_wrap();
    if stream.local_owned {
        actions = actions.child(icon_button(
            &format!("stream-card-stop-share-{sid}"),
            &format!("stream-card-stop-share-{sid}-icon"),
            "Stop Sharing",
            &icons::CLOSE,
            theme::current_accent(2),
            UiAction::StopSharing,
        ));
    } else {
        actions = actions.child(icon_button(
            &format!("stream-card-watch-{sid}"),
            &format!("stream-card-watch-{sid}-icon"),
            if watched { "Stop Watching" } else { "Watch" },
            if watched { &icons::CLOSE } else { &icons::EYE },
            if watched {
                theme::current_accent(2)
            } else {
                theme::current_accent(4)
            },
            if watched {
                UiAction::StopWatchingStream(sid.clone())
            } else {
                UiAction::WatchStream {
                    stream_id: sid.clone(),
                    password: None,
                }
            },
        ));
    }
    if show_advanced {
        actions = actions.child(icon_button(
            &format!("stream-card-copy-{sid}"),
            &format!("stream-card-copy-{sid}-icon"),
            "Copy Browser Link",
            &icons::LINK,
            theme::current_accent(0),
            UiAction::CopyStreamLink(sid.clone()),
        ));
    }
    if !stream.local_owned && stream.password_protected && !stream.unlocked {
        let sid_edit = sid.clone();
        let sid_change = sid.clone();
        let sid_submit = sid.clone();
        let draft = s
            .chat
            .password_drafts
            .get(&sid)
            .cloned()
            .unwrap_or_default();
        let sid_menu = sid.clone();
        let sid_sync = sid.clone();
        let pw_input = super::super::context_menu::attach_text_edit_menu(
            text_field(
                &format!("stream-card-password-field-{sid}"),
                s.chat.password_edit(&sid),
                "Stream password",
                "Password",
                false,
            )
            .w(150.0)
            .max_w_full()
            .on_edit(move |s: &mut AppState| s.chat.password_edit_mut(&sid_edit))
            .on_input_change(move |s: &mut AppState, _tx| {
                s.chat.sync_password_from_edit(&sid_change);
            })
            .on_submit(move |s: &mut AppState, _tx| {
                s.chat.sync_password_from_edit(&sid_submit);
                let password = s
                    .chat
                    .password_drafts
                    .get(&sid_submit)
                    .cloned()
                    .unwrap_or_default();
                s.dispatch(UiAction::SubmitStreamPassword {
                    stream_id: sid_submit.clone(),
                    password,
                });
            }),
            move |s| Some(s.chat.password_edit_mut(&sid_menu)),
            move |s| s.chat.sync_password_from_edit(&sid_sync),
        );
        actions = actions.child(
            row()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(pw_input)
                .child(icon_button(
                    &format!("stream-card-password-submit-{sid}"),
                    &format!("stream-card-password-submit-{sid}-icon"),
                    "Unlock",
                    &icons::UNLOCK,
                    theme::current_accent(4),
                    UiAction::SubmitStreamPassword {
                        stream_id: sid.clone(),
                        password: draft,
                    },
                )),
        );
    }
    children.push(actions);
    super::super::context_menu::attach(
        card(
            &format!("vdo-stream-card-{sid}"),
            if show_advanced {
                "VDO.ninja Screen Share"
            } else {
                "Screen Share"
            },
            children,
        ),
        ContextTarget::StreamCard(sid),
    )
}
