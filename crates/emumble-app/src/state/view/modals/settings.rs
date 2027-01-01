//! Centered Settings popup with grouped page navigation, live search, and a save bar.

use rune::tok;
use rune::{Color, El, col, el, row};

use super::super::super::{AppState, SettingsTab, UiAction};
use super::super::theme;
use super::settings::controls::Filter;

mod about;
mod advanced;
mod appearance;
pub(crate) mod audio;
mod chrome;
mod color_scheme_editor;
mod content;
pub(crate) mod controls;
mod general;
mod keybinds;
mod layout;
mod navigation;
mod notifications;
mod sidebar;
mod sounds;
mod updates;
mod video;
mod voice;

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.settings_panel.open {
        return None;
    }
    let t = theme::current_theme();
    let panel = &s.settings_panel;
    let filter = Filter::new(panel.search.text());
    let results = collect_results(s, &filter);
    let match_counts: Vec<(SettingsTab, usize)> = results
        .iter()
        .map(|(tab, _, count)| (*tab, *count))
        .collect();

    let header = chrome::header(s);
    let sidebar = sidebar::render(panel.tab, filter.is_active(), &match_counts);
    let content = content::render_content(s, &filter, results);
    let body = row()
        .key("settings-body")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.bg)
        .child(sidebar)
        .child(
            el().key("settings-sidebar-divider")
                .w(1.0)
                .h_full()
                .fill(t.separator)
                .a11y_hidden(),
        )
        .child(content);

    let footer = chrome::render_footer(s);
    let dialog = col()
        .key("settings-dialog")
        .role("dialog")
        .label("Settings")
        .w(920.0)
        .max_w_frac(0.94)
        .h(640.0)
        .max_h_frac(0.9)
        .radius(tok::radius::LG)
        .clip_rounded(tok::radius::LG)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(14.0, 42.0, t.shadow)
        .shadow(2.0, 8.0, t.shadow_soft)
        .modal(true, |s: &mut AppState| {
            s.dispatch(UiAction::CloseSettings);
        })
        .child(header)
        .child(chrome::divider("settings-header-divider"))
        .child(body)
        .child(chrome::divider("settings-footer-divider"))
        .child(footer);

    let scrim = if theme::current_dark() {
        Color::BLACK.alpha(0.62)
    } else {
        Color::BLACK.alpha(0.32)
    };
    Some(
        el().key("settings-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(scrim)
            .child(dialog),
    )
}

fn collect_results(s: &AppState, filter: &Filter) -> Vec<(SettingsTab, Vec<El>, usize)> {
    if !filter.is_active() {
        let page_filter = filter.for_page();
        let sections = page_sections(s, s.settings_panel.tab, &page_filter);
        let count = page_filter.matched_count();
        return vec![(s.settings_panel.tab, sections, count)];
    }
    let mut out = Vec::new();
    for tab in SettingsTab::ALL {
        let page_filter = if navigation::page_matches(tab, filter) {
            Filter::match_all()
        } else {
            filter.for_page()
        };
        let sections = page_sections(s, tab, &page_filter);
        if !sections.is_empty() {
            let count = page_filter.matched_count();
            out.push((tab, sections, count));
        }
    }
    out
}

fn page_sections(s: &AppState, tab: SettingsTab, filter: &Filter) -> Vec<El> {
    match tab {
        SettingsTab::VoiceAudio => {
            let mut out = audio::sections(s, filter);
            out.extend(voice::sections(s, filter));
            out
        }
        SettingsTab::ScreenShare => video::sections(s, filter),
        SettingsTab::Appearance => appearance::sections(s, filter),
        SettingsTab::Layout => layout::sections(s, filter),
        SettingsTab::Notifications => notifications::sections(s, filter),
        SettingsTab::Sounds => sounds::sections(s, filter),
        SettingsTab::Keybinds => keybinds::sections(s, filter),
        SettingsTab::General => general::sections(s, filter),
        SettingsTab::Updates => updates::sections(s, filter),
        SettingsTab::Advanced => advanced::sections(s, filter),
        SettingsTab::About => about::sections(s, filter),
    }
}
