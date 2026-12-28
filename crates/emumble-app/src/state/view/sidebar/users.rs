//! User rows and status/share badges for the channel tree.

use super::super::super::theme;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::icon_badge;

pub(super) fn render_user(s: &AppState, session: u32) -> El {
    let Some(user) = s.users.get(&session) else {
        return row().key(format!("user-missing-{session}"));
    };
    let t = theme::current_theme();
    let speaking = s.speaking_sessions.contains(&session);
    let local = s
        .local_user_controls
        .get(&session)
        .copied()
        .unwrap_or_default();
    let sharing = is_user_sharing(s, session, &user.name, user.channel_id);

    let mut row_el = row()
        .key(format!("user-row-{session}"))
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .padding(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(if speaking { t.control_track } else { t.card })
        .border(
            1.0,
            if speaking {
                theme::current_accent(4)
            } else {
                t.card_border
            },
        )
        .on_secondary_press(
            move |s: &mut AppState, press: rune::PointerPress, _tx: &mut rune::Tx| {
                s.dispatch(UiAction::OpenContextMenuAt {
                    target: super::super::super::ContextTarget::User(session),
                    position: [press.x, press.y],
                });
            },
        )
        .on_double_press(move |s: &mut AppState| {
            s.dispatch(UiAction::OpenPrivateChat(session));
        })
        .child(
            text(format!("  {}", user.name))
                .key(format!("user-name-{session}"))
                .font(type_::LABEL)
                .color(if speaking {
                    theme::current_accent(4)
                } else if local.muted {
                    t.text_secondary
                } else {
                    t.text
                }),
        );

    if speaking {
        row_el = row_el.child(icon_badge(
            &format!("user-speaking-{session}"),
            "Speaking",
            &icons::SPEAKING,
            theme::current_accent(4),
            t.card,
        ));
    }
    if user.self_mute || user.mute {
        row_el = row_el.child(icon_badge(
            &format!("user-muted-{session}"),
            if user.mute { "Server Muted" } else { "Muted" },
            &icons::MIC_OFF,
            theme::current_accent(2),
            t.card,
        ));
    }
    if user.self_deaf || user.deaf {
        row_el = row_el.child(icon_badge(
            &format!("user-deafened-{session}"),
            "Deafened",
            &icons::HEADPHONES_OFF,
            theme::current_accent(2),
            t.card,
        ));
    }
    if user.suppress {
        row_el = row_el.child(icon_badge(
            &format!("user-suppressed-{session}"),
            "Suppressed",
            &icons::VOLUME_OFF,
            theme::current_accent(2),
            t.card,
        ));
    }
    if user.priority_speaker {
        row_el = row_el.child(icon_badge(
            &format!("user-priority-{session}"),
            "Priority",
            &icons::STAR,
            theme::current_accent(0),
            t.card,
        ));
    }
    if user.user_id.is_some() {
        row_el = row_el.child(icon_badge(
            &format!("user-registered-{session}"),
            "Registered",
            &icons::CERTIFICATE,
            theme::current_accent(4),
            t.card,
        ));
    }
    if local.muted {
        row_el = row_el.child(icon_badge(
            &format!("user-local-muted-{session}"),
            "Local Muted",
            &icons::VOLUME_OFF,
            theme::current_accent(2),
            t.card,
        ));
    }
    if sharing {
        row_el = row_el.child(icon_badge(
            &format!("user-sharing-{session}"),
            "Sharing Screen",
            &icons::SCREEN_SHARE,
            theme::current_accent(4),
            t.card,
        ));
    }
    row_el
}

fn is_user_sharing(s: &AppState, session: u32, name: &str, channel_id: u32) -> bool {
    let own_name = s
        .server_snapshot
        .as_ref()
        .and_then(|snap| s.users.get(&snap.own_session))
        .map(|u| u.name.as_str());
    let is_own = own_name == Some(name);
    s.vdo_channel_streams
        .get(&channel_id)
        .is_some_and(|streams| {
            streams.iter().any(|stream| {
                stream.publisher_session == Some(session)
                    || (is_own && stream.local_owned)
                    || stream.publisher_name.as_deref() == Some(name)
            })
        })
}
