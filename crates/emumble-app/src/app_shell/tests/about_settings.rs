//! Headless UI tests for the Settings About page.

use emumble_app::state::{AppState, SettingsTab};
use emumble_core::APP_VERSION;
use rune::Runtime;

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
        "settings-about-config-file",
        "settings-about-config-dir",
        "settings-about-data-dir",
        "settings-about-certs-dir",
        "settings-about-logs-dir",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }
    assert_eq!(text_of(&rt, "settings-about-version-value"), APP_VERSION);
    assert_eq!(
        text_of(&rt, "settings-about-platform-value"),
        expected_platform()
    );
    assert!(text_of(&rt, "settings-about-license-value").contains("MIT"));
    assert!(text_of(&rt, "settings-about-build-value").contains("build"));
    assert!(
        text_of(&rt, "settings-about-config-file-value").ends_with("config.toml"),
        "config file path shown"
    );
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
