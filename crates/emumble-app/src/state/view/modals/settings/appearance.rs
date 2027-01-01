//! Appearance section: theme mode, color scheme picker, and layout density.

use emumble_core::AppSettingsSnapshot;
use emumble_core::config::{
    ColorScheme, UiDensity, UiTheme, builtin_color_scheme, builtin_color_schemes,
};
use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use super::super::super::super::theme;
use super::super::super::super::theme::AppearanceChoice;
use super::super::super::super::{AppState, UiAction};
use super::controls::{Filter, secondary_button, section, setting_row, space, update_choice};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(appearance) = section(
        "settings-appearance-section",
        "Theme & Layout",
        rows(s, &draft, filter),
    ) {
        out.push(appearance);
    }
    if let Some(editor) = super::color_scheme_editor::section(s, filter) {
        out.push(editor);
    }
    out
}

fn rows(s: &AppState, draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let themes = theme_picker(draft);
    let color_schemes = color_scheme_picker(s, draft);
    let mut densities = row()
        .key("settings-density-options")
        .gap(space(tok::space::S1));
    for (density, label, key) in [
        (UiDensity::Compact, "Compact", "compact"),
        (UiDensity::Standard, "Standard", "standard"),
    ] {
        let mut next = draft.clone();
        next.ui.density = density;
        densities = densities.child(update_choice(
            &format!("settings-density-{key}"),
            label,
            draft.ui.density == density,
            next,
        ));
    }
    let current_scheme = draft
        .ui
        .color_scheme
        .as_deref()
        .and_then(|id| {
            s.color_schemes
                .iter()
                .find(|scheme| scheme.id == id)
                .or_else(|| builtin_color_scheme(id))
        })
        .map(|scheme| scheme.name.clone())
        .unwrap_or_else(|| "Default".to_owned());
    vec![
        setting_row(
            "settings-ui-theme",
            filter,
            "Theme",
            &format!(
                "Current: {:?}. Light, dark, or system mode; color schemes supply both variants.",
                draft.ui.theme
            ),
            &["theme", "appearance", "dark", "light", "system", "mode"],
            themes,
        ),
        setting_row(
            "settings-ui-color-scheme",
            filter,
            "Color scheme",
            &format!(
                "Current: {current_scheme}. Each scheme defines dark and light palettes; hover to preview live. Schemes are stored as JSON."
            ),
            &[
                "color", "colour", "scheme", "palette", "custom", "json", "hover", "preview",
            ],
            color_schemes,
        ),
        setting_row(
            "settings-ui-density",
            filter,
            "Layout density",
            &format!(
                "Current: {:?}. Compact reduces padding and gaps throughout the shell.",
                draft.ui.density
            ),
            &["density", "spacing", "compact", "layout", "appearance"],
            densities,
        ),
    ]
}

fn theme_picker(draft: &AppSettingsSnapshot) -> El {
    let mut options = row()
        .key("settings-theme-options")
        .gap(space(tok::space::S1));
    for (theme_value, label, key) in [
        (UiTheme::Dark, "Dark", "dark"),
        (UiTheme::Light, "Light", "light"),
        (UiTheme::System, "System", "system"),
    ] {
        let mut next = draft.clone();
        next.ui.theme = theme_value;
        let selected = draft.ui.theme == theme_value;
        let preview = AppearanceChoice {
            theme: theme_value,
            color_scheme: draft.ui.color_scheme.clone(),
        };
        options = options.child(theme_option(
            &format!("settings-theme-{key}"),
            label,
            selected,
            UiAction::UpdateSettingsDraft(Box::new(next)),
            preview,
        ));
    }
    options
}

fn color_scheme_picker(s: &AppState, draft: &AppSettingsSnapshot) -> El {
    let mut list = col()
        .key("settings-color-scheme-options")
        .w_full()
        .gap(space(tok::space::S1));
    let mut default_next = draft.clone();
    default_next.ui.color_scheme = None;
    list = list.child(theme_option(
        "settings-color-scheme-default",
        "Default",
        draft.ui.color_scheme.is_none(),
        UiAction::UpdateSettingsDraft(Box::new(default_next)),
        AppearanceChoice {
            theme: draft.ui.theme,
            color_scheme: None,
        },
    ));
    if s.color_schemes.is_empty() {
        list = list.child(
            text("No custom color schemes yet. Create one from the built-in palettes.")
                .key("settings-color-schemes-empty")
                .font(type_::LABEL)
                .color(theme::current_theme().text_secondary)
                .wrap_anywhere(),
        );
    }
    for scheme in builtin_color_schemes() {
        if s.color_schemes.iter().any(|custom| custom.id == scheme.id) {
            continue;
        }
        list = list.child(color_scheme_row(draft, scheme, true));
    }
    for scheme in &s.color_schemes {
        list = list.child(color_scheme_row(draft, scheme, false));
    }
    col()
        .key("settings-color-scheme-picker")
        .w(360.0)
        .max_w_full()
        .min_w(0.0)
        .gap(space(tok::space::S2))
        .child(list)
        .child(row().child(secondary_button(
            "settings-color-scheme-new",
            "New Color Scheme",
            UiAction::OpenNewColorSchemeEditor,
        )))
}

fn color_scheme_row(draft: &AppSettingsSnapshot, scheme: &ColorScheme, builtin: bool) -> El {
    let mut next = draft.clone();
    next.ui.color_scheme = Some(scheme.id.clone());
    let selected = draft.ui.color_scheme.as_deref() == Some(scheme.id.as_str());
    let preview = AppearanceChoice {
        theme: draft.ui.theme,
        color_scheme: Some(scheme.id.clone()),
    };
    let mut row_el = super::super::super::context_menu::attach(
        row()
            .key(format!("settings-color-scheme-row-{}", scheme.id))
            .w_full()
            .gap(space(tok::space::S1))
            .items_center(),
        super::super::super::super::ContextTarget::ColorScheme {
            id: scheme.id.clone(),
            builtin,
        },
    )
    .child(theme_option(
        &format!("settings-color-scheme-{}", scheme.id),
        scheme.name.clone(),
        selected,
        UiAction::UpdateSettingsDraft(Box::new(next)),
        preview,
    ));
    if !builtin {
        row_el = row_el.child(secondary_button(
            &format!("settings-color-scheme-edit-{}", scheme.id),
            "Edit",
            UiAction::OpenColorSchemeEditor(scheme.id.clone()),
        ));
    }
    for color in [
        scheme.dark.colors.bg.as_str(),
        scheme
            .dark
            .accents
            .first()
            .map(String::as_str)
            .unwrap_or(""),
        scheme.light.colors.bg.as_str(),
        scheme
            .light
            .accents
            .first()
            .map(String::as_str)
            .unwrap_or(""),
    ] {
        if let Some(parsed) = rune::hex(color) {
            row_el = row_el.child(el().size(12.0, 12.0).radius(6.0).fill(parsed));
        }
    }
    row_el
}

fn theme_option(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
    preview: AppearanceChoice,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let label = label.into();
    let enter = preview.clone();
    let leave = preview;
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
                UiAction::PreviewAppearance(enter.clone())
            } else {
                UiAction::ClearAppearancePreview(leave.clone())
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
