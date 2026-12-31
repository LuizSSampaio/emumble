//! Headless UI tests for the Settings About page.

use emumble_app::state::{AppState, SettingsTab};
use emumble_core::{APP_VERSION, AppPaths};
use rune::{Env, Runtime};

use super::helpers::{click_key, element_keys, open_settings, scroll_settings, shell_runtime};

fn text_of(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .and_then(|el| el.text)
        .unwrap_or_default()
}

fn expected_platform() -> String {
    let os = match std::env::consts::OS {
        "linux" => "Linux",
        "windows" => "Windows",
        "macos" => "macOS",
        other => other,
    };
    format!("{os} {}", std::env::consts::ARCH)
}

fn scroll_sidebar_to_key(rt: &mut Runtime<AppState>, key: &str) {
    for _ in 0..20 {
        let Some(sidebar) = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("settings-sidebar"))
        else {
            return;
        };
        let Some(target) = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(key))
        else {
            return;
        };
        let [cx, cy, cw, ch] = sidebar.rect;
        let [_, y, _, h] = target.rect;
        let delta = if y + h > cy + ch - 8.0 {
            -(y + h - (cy + ch - 8.0)).max(24.0)
        } else if y < cy + 8.0 {
            (cy + 8.0 - y).max(24.0)
        } else {
            return;
        };
        rt.wheel(cx + cw * 0.5, cy + ch * 0.5, delta);
        rt.frame(0.016);
        rt.settle_all();
        rt.frame(0.0);
    }
}

#[test]
fn about_page_shows_version_build_links_and_data_locations() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-about");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::About);
    assert_eq!(text_of(&rt, "settings-page-title"), "About");
    assert_eq!(
        text_of(&rt, "settings-page-subtitle"),
        SettingsTab::About.description()
    );

    scroll_settings(&mut rt, -4_000.0);
    let keys = element_keys(&rt);
    for expected in [
        "settings-about-app-section",
        "settings-about-build-section",
        "settings-about-links-section",
        "settings-about-data-section",
        "settings-about-version",
        "settings-about-build",
        "settings-about-platform",
        "settings-about-ui",
        "settings-about-license",
        "settings-about-link-repository",
        "settings-about-link-releases",
        "settings-about-link-issues",
        "settings-about-schema",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }
    let path_keys = [
        "settings-about-config-file",
        "settings-about-config-dir",
        "settings-about-data-dir",
        "settings-about-certs-dir",
        "settings-about-logs-dir",
    ];
    if AppPaths::resolve().is_ok() {
        for key in path_keys {
            assert!(keys.contains(key), "missing {key}");
        }
        assert!(!keys.contains("settings-about-data-unavailable"));
        assert!(
            text_of(&rt, "settings-about-config-file-value").ends_with("config.toml"),
            "config file path shown"
        );
    } else {
        for key in path_keys {
            assert!(!keys.contains(key), "resolved path row {key} unexpected");
        }
        assert!(keys.contains("settings-about-data-unavailable"));
    }
    assert_eq!(text_of(&rt, "settings-about-version-value"), APP_VERSION);
    assert_eq!(
        text_of(&rt, "settings-about-platform-value"),
        expected_platform()
    );
    assert!(text_of(&rt, "settings-about-license-value").contains("MIT"));
    assert!(text_of(&rt, "settings-about-build-value").contains("build"));
}

#[test]
fn about_page_is_searchable_and_links_are_exposed() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    rt.update(|state, _| state.settings_panel.search.set("license"));
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-search-group-about"));
    assert!(keys.contains("settings-search-open-about"));
    assert!(keys.contains("settings-about-license"));
    assert!(keys.contains("settings-page-title"));

    click_key(&mut rt, "settings-search-open-about");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::About);

    let link = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-about-link-repository-button"))
        .expect("repository link button");
    assert_eq!(link.role, "link");
    assert_eq!(link.label.as_deref(), Some("Open"));
}

#[test]
fn short_window_can_scroll_sidebar_and_open_about() {
    let mut rt = Runtime::new(
        AppState::default(),
        crate::shell_app_spec().view,
        (1120.0, 400.0),
        Env::new(true, 1.0),
    );
    open_settings(&mut rt);
    scroll_sidebar_to_key(&mut rt, "settings-tab-about");
    let offset = rt
        .scroll_offset_f64("settings-sidebar")
        .unwrap_or((0.0, 0.0));
    assert!(offset.1 > 0.0, "sidebar should scroll: {offset:?}");
    let dialog = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-dialog"))
        .expect("settings dialog");
    let about = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-tab-about"))
        .expect("about tab");
    assert!(
        about.rect[1] >= dialog.rect[1]
            && about.rect[1] + about.rect[3] <= dialog.rect[1] + dialog.rect[3] + 0.5,
        "about tab should be inside dialog: {:?} vs {:?}",
        about.rect,
        dialog.rect
    );
    click_key(&mut rt, "settings-tab-about");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::About);
}
