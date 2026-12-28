//! Headless tests for the grouped Settings navigation and cross-page search.

use std::collections::BTreeSet;

use emumble_app::state::{AppState, SettingsGroup, SettingsTab};
use rune::{ElementInfo, Runtime};

use super::helpers::{click_key, element_keys, open_settings, scroll_settings, shell_runtime};

fn text_of(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .and_then(|el| el.text)
        .unwrap_or_default()
}

fn rect_of(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .map(|el| el.rect)
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn element<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements
        .iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn assert_unique_live_keys(rt: &Runtime<AppState>, context: &str) {
    let mut seen = BTreeSet::new();
    for el in rt.elements().into_iter().filter(|el| !el.exiting) {
        if let Some(key) = el.key {
            assert!(
                seen.insert(key.clone()),
                "duplicate live key {key} while rendering {context}"
            );
        }
    }
}

#[test]
fn every_settings_page_has_grouped_nav_and_descriptive_header() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    let keys = element_keys(&rt);
    for group in SettingsGroup::ALL {
        let group_key = format!("settings-nav-group-{}", group.key());
        assert!(keys.contains(&group_key), "missing {group_key}");
        let label = format!("{group_key}-label");
        assert_eq!(text_of(&rt, &label), group.label());
    }
    for tab in SettingsTab::ALL {
        let key = format!("settings-tab-{}", tab.key());
        assert!(keys.contains(&key), "missing {key}");
        click_key(&mut rt, &key);
        assert_eq!(rt.state.settings_panel.tab, tab);
        assert_eq!(text_of(&rt, "settings-page-title"), tab.label());
        assert_eq!(text_of(&rt, "settings-page-subtitle"), tab.description());
        let elements = rt.elements();
        let tab_el = element(&elements, &key);
        assert_eq!(tab_el.role, "tab");
        assert_eq!(tab_el.label.as_deref(), Some(tab.label()));
        assert_unique_live_keys(&rt, tab.label());
    }
}

#[test]
fn search_results_show_page_context_counts_and_open_action() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    rt.update(|state, _| state.settings_panel.search.set("toast"));
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(
        keys.contains("settings-search-group-notifications"),
        "keys={keys:?}"
    );
    assert!(keys.contains("settings-search-group-notifications-title"));
    assert!(keys.contains("settings-search-open-notifications"));
    assert!(keys.contains("settings-tab-notifications-match-count"));
    assert!(keys.contains("settings-ui-toast-notifications"));
    assert!(!keys.contains("settings-search-group-voice-audio"));
    assert_eq!(text_of(&rt, "settings-page-title"), "Search results");
    assert_eq!(
        text_of(&rt, "settings-search-group-notifications-count"),
        "2 settings"
    );

    click_key(&mut rt, "settings-search-open-notifications");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::Notifications);
    assert!(rt.state.settings_panel.search.is_empty());
    assert_eq!(text_of(&rt, "settings-page-title"), "Notifications");
    assert_eq!(
        text_of(&rt, "settings-page-subtitle"),
        SettingsTab::Notifications.description()
    );
    assert!(
        !rt.elements().into_iter().any(|el| el.key.as_deref()
            == Some("settings-search-group-notifications")
            && !el.exiting)
    );

    rt.update(|state, _| state.settings_panel.search.set("no-such-setting-unique"));
    rt.frame(0.0);
    assert!(element_keys(&rt).contains("settings-search-empty"));
    assert_unique_live_keys(&rt, "empty search");
}

#[test]
fn grouped_sidebar_and_page_header_fit_inside_the_dialog() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    let dialog = rect_of(&rt, "settings-dialog");
    let sidebar = rect_of(&rt, "settings-sidebar");
    let content = rect_of(&rt, "settings-content-column");
    let header = rect_of(&rt, "settings-page-header");
    let scroll = rect_of(&rt, "settings-content");

    assert!(sidebar[0] >= dialog[0]);
    assert!(sidebar[0] + sidebar[2] <= content[0] + 0.5);
    assert!(content[0] + content[2] <= dialog[0] + dialog[2] + 0.5);
    assert!(header[1] + header[3] <= scroll[1] + 0.5);
    assert!(content[2] > 500.0, "content width {}", content[2]);
    for tab in SettingsTab::ALL {
        let key = format!("settings-tab-{}", tab.key());
        let rect = rect_of(&rt, &key);
        assert!(
            rect[1] >= sidebar[1] && rect[1] + rect[3] <= sidebar[1] + sidebar[3] + 0.5,
            "{} tab outside sidebar: {rect:?} vs {sidebar:?}",
            tab.label()
        );
        assert!(
            rect[0] >= sidebar[0] && rect[0] + rect[2] <= sidebar[0] + sidebar[2] + 0.5,
            "{} tab outside sidebar width",
            tab.label()
        );
    }
}

#[test]
fn switching_pages_resets_the_content_scroll_offset() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    scroll_settings(&mut rt, -30_000.0);
    let before = rt
        .scroll_offset_f64("settings-content")
        .unwrap_or((0.0, 0.0));
    assert!(before.1 > 50.0, "voice page should scroll: {before:?}");
    click_key(&mut rt, "settings-tab-appearance");
    rt.settle_all();
    rt.frame(0.0);
    let after = rt
        .scroll_offset_f64("settings-content")
        .unwrap_or((0.0, 0.0));
    assert!(
        after.1 < before.1 * 0.2,
        "new page should return near the top: before={before:?} after={after:?}"
    );
}
