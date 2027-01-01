//! Channel & user tree sidebar with speaking/status/share badges and context menus.

use super::super::theme;
use std::collections::BTreeSet;

use emumble_core::MumbleChannel;
use emumble_core::permissions::{WRITE, has_permission};
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use super::super::{AppState, ContextTarget, UiAction};
mod users;
use super::icons;
use super::widgets::{icon_badge, icon_button, line};

pub(super) fn render(s: &AppState) -> El {
    let t = theme::current_theme();
    let mut tree = super::context_menu::attach(
        col()
            .key("channel-tree-sidebar")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .padding(theme::current_space(tok::space::S2))
            .radius(tok::radius::MD)
            .clip_rounded(tok::radius::MD)
            .fill(t.card)
            .border(1.0, t.card_border),
        ContextTarget::ChannelTree,
    )
    .child(
        row()
            .key("channel-tree-header")
            .w_full()
            .min_w(0.0)
            .items_center()
            .child(
                row()
                    .gap(theme::current_space(tok::space::S1))
                    .items_center()
                    .child(
                        icon(&icons::USERS, 14.0)
                            .key("channel-tree-icon")
                            .color(theme::current_accent(4)),
                    )
                    .child(
                        text("Channel Tree")
                            .key("channel-tree-title")
                            .font(type_::SECTION)
                            .color(t.text_secondary)
                            .truncate(),
                    ),
            ),
    );

    if s.channels.is_empty() {
        return tree.child(
            text("No channels joined")
                .key("channel-tree-empty")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }

    let mut visited = BTreeSet::new();
    let roots: Vec<&MumbleChannel> = s
        .channels
        .values()
        .filter(|ch| {
            ch.parent_id.is_none()
                || ch
                    .parent_id
                    .is_some_and(|parent| !s.channels.contains_key(&parent))
        })
        .collect();
    for channel in roots {
        tree = tree.child(render_channel(s, channel.id, 0, &mut visited));
    }
    tree
}

fn render_channel(s: &AppState, channel_id: u32, depth: usize, visited: &mut BTreeSet<u32>) -> El {
    let Some(channel) = s.channels.get(&channel_id) else {
        return col().key(format!("channel-missing-{channel_id}"));
    };
    if !visited.insert(channel_id) {
        return col().key(format!("channel-cycle-{channel_id}"));
    }
    let t = theme::current_theme();
    let expanded = s.channel_tree.is_expanded(channel_id) || depth == 0;
    let users_here: Vec<_> = s
        .users
        .values()
        .filter(|user| user.channel_id == channel_id)
        .collect();
    let is_active = s.channel_tree.active_channel == Some(channel_id);
    let is_selected = s.channel_tree.selected_channel == Some(channel_id);
    let border = if is_active {
        theme::current_accent(4)
    } else if is_selected {
        theme::current_accent(0)
    } else {
        t.card_border
    };

    let mut header = super::context_menu::attach(
        row()
            .key(format!("channel-row-{channel_id}"))
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .items_center()
            .padding(theme::current_space(tok::space::S1))
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .border(1.0, border)
            .on_press(move |s: &mut AppState| {
                s.dispatch(UiAction::SelectChannel(channel_id));
            })
            .on_double_press(move |s: &mut AppState| {
                s.dispatch(UiAction::JoinChannel(channel_id));
            }),
        ContextTarget::Channel(channel_id),
    )
    .child(
        text(format!("{}{}", "  ".repeat(depth), channel.name))
            .key(format!("channel-name-{channel_id}"))
            .grow(1.0)
            .min_w(0.0)
            .font(type_::LABEL)
            .color(if is_active {
                theme::current_accent(4)
            } else {
                t.text
            })
            .truncate(),
    );

    if channel.temporary {
        header = header.child(icon_badge(
            &format!("channel-temp-{channel_id}"),
            "temporary",
            &icons::CLOCK,
            theme::current_accent(3),
            t.card,
        ));
    }
    if channel.is_enter_restricted || !channel.can_enter {
        header = header.child(icon_badge(
            &format!("channel-password-{channel_id}"),
            "password",
            &icons::LOCK,
            theme::current_accent(3),
            t.card,
        ));
    }
    header = header.child(icon_badge(
        &format!("channel-users-{channel_id}"),
        format!("{}", users_here.len()),
        &icons::USERS,
        t.text_secondary,
        t.card,
    ));

    let mut section = col()
        .key(format!("channel-node-{channel_id}"))
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .child(header);

    if s.channel_tree.info_channel == Some(channel_id) {
        let description = channel
            .description_spans
            .iter()
            .flat_map(|block| block.spans.iter())
            .map(|span| span.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let desc_text = if description.is_empty() {
            "No channel description".to_owned()
        } else {
            description.clone()
        };
        let desc_el = super::context_menu::attach_copyable_selection_menu(
            line(
                &format!("channel-description-{channel_id}"),
                desc_text,
                true,
            )
            .selectable(true),
            "Copy Channel Description",
            description,
        );
        let mut info = col()
            .key(format!("channel-info-card-{channel_id}"))
            .w_full()
            .min_w(0.0)
            .padding(theme::current_space(tok::space::S2))
            .gap(2.0)
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .selection_group(true)
            .child(desc_el);
        if has_permission(s.channel_permissions(channel_id), WRITE) {
            info = info.child(icon_button(
                &format!("channel-edit-{channel_id}"),
                &format!("channel-edit-{channel_id}-icon"),
                "Edit Channel",
                &icons::EDIT,
                theme::current_accent(0),
                UiAction::OpenChannelEditor(Some(channel_id)),
            ));
        }
        info = info.child(icon_button(
            &format!("channel-info-close-{channel_id}"),
            &format!("channel-info-close-{channel_id}-icon"),
            "Close Info",
            &icons::CLOSE,
            theme::current_accent(2),
            UiAction::CloseChannelInfo,
        ));
        section = section.child(info);
    }

    for user in users_here {
        section = section.child(users::render_user(s, user.session));
    }

    if expanded {
        let children: Vec<u32> = s
            .channels
            .values()
            .filter(|child| child.parent_id == Some(channel_id))
            .map(|child| child.id)
            .collect();
        for child in children {
            section = section.child(render_channel(s, child, depth + 1, visited));
        }
    }
    section
}
