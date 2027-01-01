//! Quick Connect server form embedded inside the Bookmarks modal.

use rune::tok::{self, type_};
use rune::{El, col, text};

use crate::state::view::context_menu::attach_text_edit_menu;
use crate::state::view::icons;
use crate::state::view::widgets::{input_row, line, primary_icon_button_enabled, text_field};
use crate::state::{AppState, UiAction, theme};

pub(super) fn render(s: &AppState) -> El {
    let t = theme::current_theme();
    let form = &s.quick_connect;
    let host = attach_text_edit_menu(
        text_field(
            "quick-connect-host",
            &form.host_buf.edit,
            "Server address",
            "voice.example.com or IP",
            false,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.quick_connect.host_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_host())
        .on_submit(|s: &mut AppState, _| {
            s.dispatch(UiAction::ConnectQuick);
        }),
        |s| Some(&mut s.quick_connect.host_buf.edit),
        |s| s.quick_connect.sync_host(),
    );
    let port = attach_text_edit_menu(
        text_field(
            "quick-connect-port",
            &form.port_buf.edit,
            "Port",
            "64738",
            false,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.quick_connect.port_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_port())
        .on_submit(|s: &mut AppState, _| {
            s.dispatch(UiAction::ConnectQuick);
        }),
        |s| Some(&mut s.quick_connect.port_buf.edit),
        |s| s.quick_connect.sync_port(),
    );
    let username = attach_text_edit_menu(
        text_field(
            "quick-connect-username",
            &form.username_buf.edit,
            "Username",
            "alice",
            false,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.quick_connect.username_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_username())
        .on_submit(|s: &mut AppState, _| {
            s.dispatch(UiAction::ConnectQuick);
        }),
        |s| Some(&mut s.quick_connect.username_buf.edit),
        |s| s.quick_connect.sync_username(),
    );
    let password = attach_text_edit_menu(
        text_field(
            "quick-connect-password",
            &form.password_buf.edit,
            "Password",
            "Optional server password",
            false,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.quick_connect.password_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_password())
        .on_submit(|s: &mut AppState, _| {
            s.dispatch(UiAction::ConnectQuick);
        }),
        |s| Some(&mut s.quick_connect.password_buf.edit),
        |s| s.quick_connect.sync_password(),
    );

    let mut quick = col()
        .key("quick-connect-form")
        .w_full()
        .gap(4.0)
        .padding(theme::current_space(tok::space::S3))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .child(text("Quick Connect").font(type_::SECTION).color(t.text))
        .child(input_row("quick-connect-host", "Server Address / IP", host))
        .child(input_row("quick-connect-port", "Port", port))
        .child(input_row("quick-connect-username", "Username", username))
        .child(input_row("quick-connect-password", "Password", password));
    if let Some(err) = &form.error {
        quick = quick.child(line("quick-connect-error", err.clone(), false));
    }
    let port_ok = form
        .port_buf
        .edit
        .text
        .trim()
        .parse::<u16>()
        .is_ok_and(|port| port > 0);
    let can_connect = !form.host.trim().is_empty() && !form.username.trim().is_empty() && port_ok;
    quick.child(primary_icon_button_enabled(
        "quick-connect-button",
        "quick-connect-button-icon",
        "Connect",
        &icons::CONNECT,
        UiAction::ConnectQuick,
        can_connect,
    ))
}
