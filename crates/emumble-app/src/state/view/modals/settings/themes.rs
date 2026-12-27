//! Theme selection menu with live hover previews and custom theme management buttons.

use emumble_core::AppSettingsSnapshot;
use emumble_core::config::{CustomTheme, ThemeAppearance, ThemeChoice, UiTheme};
use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{secondary_button, space};

pub(super) fn picker(s: &AppState, draft: &AppSettingsSnapshot) -> El {
    let mut builtins = row()
        .key("settings-theme-options")
        .gap(space(tok::space::S1));
    for (theme_value, label, key) in [
        (UiTheme::Dark, "Dark", "dark"),
        (UiTheme::Light, "Light", "light"),
        (UiTheme::System, "System", "system"),
    ] {
        let mut next = draft.clone();
        next.ui.theme = theme_value;
        next.ui.custom_theme = None;
        let selected = draft.ui.custom_theme.is_none() && draft.ui.theme == theme_value;
        builtins = builtins.child(theme_option(
            &format!("settings-theme-{key}"),
            label,
            selected,
            UiAction::UpdateSettingsDraft(Box::new(next)),
            ThemeChoice::Builtin(theme_value),
        ));
    }

    let mut list = col()
        .key("settings-custom-themes")
        .w_full()
        .gap(space(tok::space::S1));
    if s.custom_themes.is_empty() {
        list = list.child(
            text("No custom themes yet. Create one from a built-in template.")
                .key("settings-custom-themes-empty")
                .font(type_::LABEL)
                .color(theme::current_theme().text_secondary)
                .wrap(),
        );
    }
    for custom in &s.custom_themes {
        list = list.child(custom_theme_row(draft, custom));
    }

    col()
        .key("settings-theme-picker")
        .w(360.0)
        .gap(space(tok::space::S2))
        .child(builtins)
        .child(list)
        .child(row().child(secondary_button(
            "settings-theme-new",
            "New Theme",
            UiAction::OpenNewThemeEditor,
        )))
}

fn custom_theme_row(draft: &AppSettingsSnapshot, custom: &CustomTheme) -> El {
    let mut next = draft.clone();
    next.ui.custom_theme = Some(custom.id.clone());
    next.ui.theme = match custom.appearance {
        ThemeAppearance::Dark => UiTheme::Dark,
        ThemeAppearance::Light => UiTheme::Light,
    };
    let selected = draft.ui.custom_theme.as_deref() == Some(custom.id.as_str());
    let mut row_el = row()
        .key(format!("settings-theme-row-{}", custom.id))
        .w_full()
        .gap(space(tok::space::S1))
        .items_center()
        .child(theme_option(
            &format!("settings-theme-custom-{}", custom.id),
            format!("{} ({})", custom.name, appearance_label(custom.appearance)),
            selected,
            UiAction::UpdateSettingsDraft(Box::new(next)),
            ThemeChoice::Custom(custom.id.clone()),
        ))
        .child(secondary_button(
            &format!("settings-theme-edit-{}", custom.id),
            "Edit",
            UiAction::OpenThemeEditor(custom.id.clone()),
        ));
    for color in std::iter::once(custom.colors.bg.as_str())
        .chain(custom.accents.iter().take(2).map(String::as_str))
    {
        if let Some(parsed) = rune::hex(color) {
            row_el = row_el.child(el().size(12.0, 12.0).radius(6.0).fill(parsed));
        }
    }
    row_el
}

fn appearance_label(appearance: ThemeAppearance) -> &'static str {
    match appearance {
        ThemeAppearance::Dark => "dark",
        ThemeAppearance::Light => "light",
    }
}

fn theme_option(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
    choice: ThemeChoice,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let label = label.into();
    let enter = choice.clone();
    let leave = choice;
    el().key(key.to_owned())
        .role("button")
        .label(label.clone())
        .px(space(tok::space::S3))
        .py(space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(if selected { accent } else { t.control_track })
        .border(1.0, if selected { accent } else { t.card_border })
        .hover(if selected { accent } else { t.hover })
        .press(t.press)
        .on_hover_change(move |s: &mut AppState, inside, _| {
            let action = if inside {
                UiAction::PreviewTheme(enter.clone())
            } else {
                UiAction::ClearThemePreview(leave.clone())
            };
            s.dispatch(action);
        })
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if selected { Color::WHITE } else { t.text }),
        )
}
