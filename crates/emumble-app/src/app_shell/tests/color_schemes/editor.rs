//! Headless Rune tests for the color scheme editor and startup hydration.

use emumble_app::state::AppState;
use emumble_core::BackendCommand;
use emumble_core::config::{ColorScheme, ThemeVariantKind, UiTheme};

use super::super::helpers::{click_key, element_keys, shell_runtime};
use super::support::*;

#[test]
fn editor_creates_edits_both_variants_validates_and_deletes_scheme() {
    let mut rt = shell_runtime(AppState::default());
    open_appearance(&mut rt);
    scroll_to_key(&mut rt, "settings-color-scheme-new");
    click_key(&mut rt, "settings-color-scheme-new");
    assert!(rt.state.color_scheme_editor.is_some());
    assert!(element_keys(&rt).contains("settings-color-scheme-editor-section"));

    replace_text(&mut rt, "color-scheme-editor-name", "Ocean");
    replace_text(&mut rt, "color-scheme-editor-color-bg", "#010203");
    replace_text(&mut rt, "color-scheme-editor-accent-4", "#a1b2c3");
    scroll_to_key(&mut rt, "color-scheme-editor-variant-light");
    click_key(&mut rt, "color-scheme-editor-variant-light");
    replace_text(&mut rt, "color-scheme-editor-color-bg", "#fefefe");
    replace_text(&mut rt, "color-scheme-editor-accent-4", "#c3b2a1");
    scroll_to_key(&mut rt, "color-scheme-editor-save");
    click_key(&mut rt, "color-scheme-editor-save");

    assert!(rt.state.color_scheme_editor.is_none());
    assert_eq!(rt.state.color_schemes.len(), 1);
    let saved = rt.state.color_schemes[0].clone();
    assert_eq!(saved.id, "ocean");
    assert_eq!(saved.name, "Ocean");
    assert_eq!(saved.dark.colors.bg, "#010203");
    assert_eq!(saved.dark.accents[4], "#a1b2c3");
    assert_eq!(saved.light.colors.bg, "#fefefe");
    assert_eq!(saved.light.accents[4], "#c3b2a1");
    assert_eq!(
        rt.state.settings_panel.draft.ui.color_scheme.as_deref(),
        Some("ocean")
    );
    assert_eq!(
        rt.state.settings_panel.draft.ui.theme,
        UiTheme::Dark,
        "saving a color scheme must not override the chosen theme"
    );
    assert!(rt.state.settings_panel.dirty);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::SaveColorScheme(scheme) if **scheme == saved)),
        "missing SaveColorScheme command: {commands:?}"
    );
    let json = saved.to_json_string().expect("scheme json");
    assert_eq!(
        ColorScheme::from_json_str(&json, std::path::Path::new("ocean.json")).expect("json"),
        saved
    );

    click_key(&mut rt, "settings-save-button");
    assert_eq!(rt.state.settings.ui.color_scheme.as_deref(), Some("ocean"));
    assert_eq!(rt.state.settings.ui.theme, UiTheme::Dark);
    assert!(rt.state.take_pending_commands().iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot)
            if snapshot.ui.color_scheme.as_deref() == Some("ocean")
    )));

    scroll_to_key(&mut rt, "settings-color-scheme-edit-ocean");
    click_key(&mut rt, "settings-color-scheme-edit-ocean");
    assert_eq!(
        rt.state
            .color_scheme_editor
            .as_ref()
            .and_then(|editor| editor.original_id.as_deref()),
        Some("ocean")
    );
    scroll_to_key(&mut rt, "color-scheme-editor-variant-light");
    click_key(&mut rt, "color-scheme-editor-variant-light");
    replace_text(&mut rt, "color-scheme-editor-color-bg", "#0a0b0c");
    scroll_to_key(&mut rt, "color-scheme-editor-save");
    click_key(&mut rt, "color-scheme-editor-save");
    assert_eq!(rt.state.color_schemes.len(), 1);
    assert_eq!(rt.state.color_schemes[0].id, "ocean");
    assert_eq!(rt.state.color_schemes[0].dark.colors.bg, "#010203");
    assert_eq!(rt.state.color_schemes[0].light.colors.bg, "#0a0b0c");

    scroll_to_key(&mut rt, "settings-color-scheme-edit-ocean");
    click_key(&mut rt, "settings-color-scheme-edit-ocean");
    scroll_to_key(&mut rt, "color-scheme-editor-delete");
    click_key(&mut rt, "color-scheme-editor-delete");
    assert!(rt.state.color_scheme_editor.is_none());
    assert!(rt.state.color_schemes.is_empty());
    assert_eq!(rt.state.settings.ui.color_scheme, None);
    assert_eq!(rt.state.settings_panel.draft.ui.color_scheme, None);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::DeleteColorScheme { id } if id == "ocean"))
    );
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot) if snapshot.ui.color_scheme.is_none()
    )));

    scroll_to_key(&mut rt, "settings-color-scheme-new");
    click_key(&mut rt, "settings-color-scheme-new");
    replace_text(&mut rt, "color-scheme-editor-color-bg", "not-a-color");
    scroll_to_key(&mut rt, "color-scheme-editor-save");
    click_key(&mut rt, "color-scheme-editor-save");
    let editor = rt
        .state
        .color_scheme_editor
        .as_ref()
        .expect("editor stays open");
    assert!(
        editor
            .error
            .as_deref()
            .is_some_and(|message| message.contains("dark.colors.bg")),
        "unexpected error: {:?}",
        editor.error
    );
    assert!(element_keys(&rt).contains("color-scheme-editor-error"));
    assert!(rt.state.color_schemes.is_empty());

    replace_text(&mut rt, "color-scheme-editor-color-bg", "#010203");
    scroll_to_key(&mut rt, "color-scheme-editor-variant-light");
    click_key(&mut rt, "color-scheme-editor-variant-light");
    replace_text(&mut rt, "color-scheme-editor-color-bg", "not-a-color");
    scroll_to_key(&mut rt, "color-scheme-editor-save");
    click_key(&mut rt, "color-scheme-editor-save");
    let editor = rt
        .state
        .color_scheme_editor
        .as_ref()
        .expect("editor stays open");
    assert!(
        editor
            .error
            .as_deref()
            .is_some_and(|message| message.contains("light.colors.bg")),
        "unexpected error: {:?}",
        editor.error
    );
}

#[test]
fn scheme_picker_shows_default_and_editor_variant_switches() {
    let mut state = AppState {
        color_schemes: vec![custom_scheme("ocean", "Ocean", "#010203", "#fefefe")],
        ..Default::default()
    };
    state.settings.ui.color_scheme = Some("ocean".to_owned());
    let mut rt = shell_runtime(state);
    open_appearance(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-color-scheme-default"));
    assert!(keys.contains("settings-color-scheme-ocean"));

    scroll_to_key(&mut rt, "settings-color-scheme-default");
    click_key(&mut rt, "settings-color-scheme-default");
    assert_eq!(rt.state.settings_panel.draft.ui.color_scheme, None);

    scroll_to_key(&mut rt, "settings-color-scheme-edit-ocean");
    click_key(&mut rt, "settings-color-scheme-edit-ocean");
    let editor = rt.state.color_scheme_editor.as_ref().expect("editor");
    assert_eq!(editor.variant, ThemeVariantKind::Dark);
    scroll_to_key(&mut rt, "color-scheme-editor-variant-light");
    click_key(&mut rt, "color-scheme-editor-variant-light");
    let editor = rt.state.color_scheme_editor.as_ref().expect("editor");
    assert_eq!(editor.variant, ThemeVariantKind::Light);
}

#[test]
fn startup_hydrates_color_schemes_from_config_store() {
    let dir = std::env::temp_dir().join(format!(
        "emumble-scheme-startup-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let paths = emumble_core::AppPaths {
        config_dir: dir.join("config"),
        data_dir: dir.join("data"),
        certs_dir: dir.join("certs"),
        logs_dir: dir.join("logs"),
    };
    let mut store = emumble_core::ConfigStore::open(paths.clone()).expect("open store");
    let scheme = custom_scheme("ocean", "Ocean", "#010203", "#fefefe");
    store
        .save_color_scheme(scheme.clone())
        .expect("save scheme");
    let mut ui_settings = store.ui_settings().clone();
    ui_settings.color_scheme = Some("ocean".to_owned());
    ui_settings.theme = UiTheme::Light;
    store.set_ui_settings(ui_settings).expect("save selection");
    let startup = emumble_app::services::StartupConfig {
        paths: Some(paths),
        store: Some(store),
        notices: Vec::new(),
    };
    let ui = crate::shell_init::initial_ui_from_startup(&startup);
    assert_eq!(ui.color_schemes, vec![scheme]);
    assert_eq!(ui.settings.ui.color_scheme.as_deref(), Some("ocean"));
    assert_eq!(ui.settings.ui.theme, UiTheme::Light);
    let _ = std::fs::remove_dir_all(&dir);
}
