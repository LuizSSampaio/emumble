//! Headless Rune tests for custom JSON themes, live hover preview, and the theme editor.

use emumble_app::state::AppState;
use emumble_core::BackendCommand;
use emumble_core::config::{CustomTheme, ThemeAppearance, ThemeChoice, UiTheme};
use rune::Runtime;

use super::helpers::{click_key, element_keys, shell_runtime};
use support::*;

mod support;

#[test]
fn custom_theme_renders_palette_and_accent_and_persists_native_scheme() {
    let mut state = AppState {
        custom_themes: vec![custom_theme(
            "ocean",
            "Ocean",
            ThemeAppearance::Light,
            "#010203",
        )],
        ..Default::default()
    };
    state.settings.ui.custom_theme = Some("ocean".to_owned());
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex("#010203").unwrap());
    let icon = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("self-mute-icon"))
        .expect("mute icon");
    assert_eq!(icon.text_color, Some(rune::hex("#a1b2c3").unwrap()));

    crate::app_shell::install_runtime(
        None,
        std::sync::Arc::new(std::sync::Mutex::new(
            emumble_app::tray::TrayController::new(),
        )),
        std::sync::Arc::new(std::sync::OnceLock::new()),
    );
    let mut state = AppState {
        custom_themes: vec![custom_theme(
            "ocean",
            "Ocean",
            ThemeAppearance::Light,
            "#010203",
        )],
        ..Default::default()
    };
    state.settings.ui.custom_theme = Some("ocean".to_owned());
    let mut rt = Runtime::new(
        state,
        crate::app_shell::view_shell,
        (1120.0, 720.0),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(crate::app_shell::poll_shell);
    rt.frame(0.0);
    assert_eq!(
        rt.host.window_color_scheme.take(),
        Some(rune::ColorScheme::Light)
    );
}

#[test]
fn hovering_theme_options_live_previews_and_leaving_reverts() {
    let mut state = AppState {
        custom_themes: vec![
            custom_theme("ocean", "Ocean", ThemeAppearance::Dark, "#010203"),
            custom_theme("sunset", "Sunset", ThemeAppearance::Light, "#fedcba"),
        ],
        ..Default::default()
    };
    state.settings.ui.custom_theme = Some("ocean".to_owned());
    let mut rt = shell_runtime(state);
    open_interface(&mut rt);

    scroll_to_key(&mut rt, "settings-theme-custom-sunset");
    let rect = element_rect(&rt, "settings-theme-custom-sunset");
    rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(
        rt.state.theme_preview,
        Some(ThemeChoice::Custom("sunset".to_owned()))
    );
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex("#fedcba").unwrap());

    rt.pointer_move(4.0, 4.0);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rt.state.theme_preview, None);
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex("#010203").unwrap());

    scroll_to_key(&mut rt, "settings-theme-light");
    let rect = element_rect(&rt, "settings-theme-light");
    rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(
        rt.state.theme_preview,
        Some(ThemeChoice::Builtin(UiTheme::Light))
    );
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::tok::theme(false).bg);
    assert!(
        !rt.state.settings_panel.dirty,
        "hover preview must not dirty settings"
    );
}

#[test]
fn theme_editor_creates_edits_validates_and_deletes_custom_theme() {
    let mut rt = shell_runtime(AppState::default());
    open_interface(&mut rt);
    scroll_to_key(&mut rt, "settings-theme-new");
    click_key(&mut rt, "settings-theme-new");
    assert!(rt.state.theme_editor.is_some());
    assert!(element_keys(&rt).contains("settings-theme-editor-section"));

    replace_text(&mut rt, "theme-editor-name", "Ocean");
    replace_text(&mut rt, "theme-editor-color-bg", "#010203");
    replace_text(&mut rt, "theme-editor-accent-4", "#a1b2c3");
    scroll_to_key(&mut rt, "theme-editor-appearance-light");
    click_key(&mut rt, "theme-editor-appearance-light");
    scroll_to_key(&mut rt, "theme-editor-save");
    click_key(&mut rt, "theme-editor-save");

    assert!(rt.state.theme_editor.is_none());
    assert_eq!(rt.state.custom_themes.len(), 1);
    let saved = rt.state.custom_themes[0].clone();
    assert_eq!(saved.id, "ocean");
    assert_eq!(saved.name, "Ocean");
    assert_eq!(saved.appearance, ThemeAppearance::Light);
    assert_eq!(saved.colors.bg, "#010203");
    assert_eq!(saved.accents[4], "#a1b2c3");
    assert_eq!(
        rt.state.settings_panel.draft.ui.custom_theme.as_deref(),
        Some("ocean")
    );
    assert!(rt.state.settings_panel.dirty);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::SaveCustomTheme(theme) if *theme == saved)),
        "missing SaveCustomTheme command: {commands:?}"
    );
    let json = saved.to_json_string().expect("theme json");
    assert_eq!(
        CustomTheme::from_json_str(&json, std::path::Path::new("ocean.json")).expect("json"),
        saved
    );

    click_key(&mut rt, "settings-save-button");
    assert_eq!(rt.state.settings.ui.custom_theme.as_deref(), Some("ocean"));
    assert!(rt.state.take_pending_commands().iter().any(
        |cmd| matches!(cmd, BackendCommand::ApplySettings(snapshot) if snapshot.ui.custom_theme.as_deref() == Some("ocean"))
    ));

    scroll_to_key(&mut rt, "settings-theme-edit-ocean");
    click_key(&mut rt, "settings-theme-edit-ocean");
    assert_eq!(
        rt.state
            .theme_editor
            .as_ref()
            .and_then(|editor| editor.original_id.as_deref()),
        Some("ocean")
    );
    replace_text(&mut rt, "theme-editor-color-bg", "#0a0b0c");
    scroll_to_key(&mut rt, "theme-editor-save");
    click_key(&mut rt, "theme-editor-save");
    assert_eq!(rt.state.custom_themes.len(), 1);
    assert_eq!(rt.state.custom_themes[0].id, "ocean");
    assert_eq!(rt.state.custom_themes[0].colors.bg, "#0a0b0c");

    scroll_to_key(&mut rt, "settings-theme-edit-ocean");
    click_key(&mut rt, "settings-theme-edit-ocean");
    scroll_to_key(&mut rt, "theme-editor-delete");
    click_key(&mut rt, "theme-editor-delete");
    assert!(rt.state.theme_editor.is_none());
    assert!(rt.state.custom_themes.is_empty());
    assert_eq!(rt.state.settings.ui.custom_theme, None);
    assert_eq!(rt.state.settings_panel.draft.ui.custom_theme, None);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::DeleteCustomTheme { id } if id == "ocean"))
    );
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot) if snapshot.ui.custom_theme.is_none()
    )));

    scroll_to_key(&mut rt, "settings-theme-new");
    click_key(&mut rt, "settings-theme-new");
    replace_text(&mut rt, "theme-editor-color-bg", "not-a-color");
    scroll_to_key(&mut rt, "theme-editor-save");
    click_key(&mut rt, "theme-editor-save");
    let editor = rt.state.theme_editor.as_ref().expect("editor stays open");
    assert!(
        editor
            .error
            .as_deref()
            .is_some_and(|message| message.contains("colors.bg")),
        "unexpected error: {:?}",
        editor.error
    );
    assert!(element_keys(&rt).contains("theme-editor-error"));
    assert!(rt.state.custom_themes.is_empty());
}

#[test]
fn startup_hydrates_custom_themes_from_config_store() {
    let dir = std::env::temp_dir().join(format!(
        "emumble-theme-startup-{}-{}",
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
    let theme = custom_theme("ocean", "Ocean", ThemeAppearance::Dark, "#010203");
    store.save_custom_theme(theme.clone()).expect("save theme");
    let mut ui_settings = store.ui_settings().clone();
    ui_settings.custom_theme = Some("ocean".to_owned());
    store.set_ui_settings(ui_settings).expect("save selection");
    let startup = emumble_app::services::StartupConfig {
        paths: Some(paths),
        store: Some(store),
        notices: Vec::new(),
    };
    let ui = crate::shell_init::initial_ui_from_startup(&startup);
    assert_eq!(ui.custom_themes, vec![theme]);
    assert_eq!(ui.settings.ui.custom_theme.as_deref(), Some("ocean"));
    let _ = std::fs::remove_dir_all(&dir);
}
