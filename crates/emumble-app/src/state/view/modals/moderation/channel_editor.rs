//! Create and edit channel dialog with Rune-bound text fields.

use rune::tok::{self, type_};
use rune::{El, col, row, text};

use crate::state::theme;
use crate::state::view::context_menu::attach_text_edit_menu;
use crate::state::view::widgets::{button, input_row, line, modal_shell, text_field};
use crate::state::{AppState, ChannelEditorState, UiAction};

pub(super) fn render(editor: &ChannelEditorState) -> El {
    let invalid = editor.error.is_some();
    let name = attach_text_edit_menu(
        text_field(
            "channel-editor-name",
            &editor.name_buf.edit,
            "Name",
            "Channel name",
            invalid,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.moderation.channel_editor.as_mut()?.name_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_name();
            }
        }),
        |s| Some(&mut s.moderation.channel_editor.as_mut()?.name_buf.edit),
        |s| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_name();
            }
        },
    );
    let description = attach_text_edit_menu(
        text_field(
            "channel-editor-description",
            &editor.description_buf.edit,
            "Description",
            "Optional channel description",
            false,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.moderation.channel_editor.as_mut()?.description_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_description();
            }
        }),
        |s| Some(&mut s.moderation.channel_editor.as_mut()?.description_buf.edit),
        |s| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_description();
            }
        },
    );
    let position = attach_text_edit_menu(
        text_field(
            "channel-editor-position",
            &editor.position_buf.edit,
            "Position",
            "0",
            invalid,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.moderation.channel_editor.as_mut()?.position_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_position();
            }
        }),
        |s| Some(&mut s.moderation.channel_editor.as_mut()?.position_buf.edit),
        |s| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_position();
            }
        },
    );
    let max_users = attach_text_edit_menu(
        text_field(
            "channel-editor-max-users",
            &editor.max_users_buf.edit,
            "Max Users",
            "Unlimited",
            invalid,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.moderation.channel_editor.as_mut()?.max_users_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_max_users();
            }
        }),
        |s| Some(&mut s.moderation.channel_editor.as_mut()?.max_users_buf.edit),
        |s| {
            if let Some(editor) = s.moderation.channel_editor.as_mut() {
                editor.sync_max_users();
            }
        },
    );
    let title = if editor.editing_channel.is_some() {
        "Edit Channel"
    } else {
        "Create Channel"
    };
    let mut body = vec![
        col()
            .key("channel-editor-form")
            .w_full()
            .gap(4.0)
            .child(input_row("channel-editor-name", "Name", name))
            .child(input_row(
                "channel-editor-description",
                "Description",
                description,
            ))
            .child(input_row("channel-editor-position", "Position", position))
            .child(input_row(
                "channel-editor-max-users",
                "Max Users",
                max_users,
            ))
            .child(line(
                "channel-editor-parent",
                format!("Parent Channel ID: {}", editor.parent_id),
                true,
            ))
            .child(button(
                "channel-editor-temporary",
                format!("Temporary: {}", editor.temporary),
                UiAction::ToggleChannelEditorTemporary,
            )),
    ];
    if let Some(err) = &editor.error {
        body.push(
            text(err.clone())
                .key("channel-editor-error")
                .font(type_::LABEL)
                .color(theme::current_accent(2)),
        );
    }
    body.push(
        row()
            .key("channel-editor-actions")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
            .child(button(
                "channel-editor-save",
                if editor.editing_channel.is_some() {
                    "Save Channel"
                } else {
                    "Create Channel"
                },
                UiAction::SubmitChannelEditor,
            ))
            .child(button(
                "channel-editor-cancel",
                "Cancel",
                UiAction::CloseChannelEditor,
            )),
    );
    modal_shell(
        "channel-editor-modal",
        title,
        body,
        UiAction::CloseChannelEditor,
    )
}
