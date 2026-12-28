//! Centered Settings popup with category sidebar, live search, sectioned controls, and save bar.

use rune::tok::{self, type_};
use rune::{Color, El, ScrollSpec, col, el, row, text};

use super::super::super::{AppState, SettingsTab, UiAction};
use super::super::theme;
use super::settings::controls::{Filter, space};

mod appearance;
pub(crate) mod audio;
mod chrome;
mod color_scheme_editor;
pub(crate) mod controls;
mod interface;
mod notifications;
mod setup_entry;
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

    let header = chrome::header(s);

    let sidebar = col()
        .key("settings-sidebar")
        .w(204.0)
        .shrink()
        .gap(space(tok::space::S1))
        .padding(space(tok::space::S2))
        .child(
            text("Categories")
                .key("settings-sidebar-title")
                .font(type_::SECTION)
                .color(t.text_secondary)
                .px(space(tok::space::S1)),
        );
    let mut sidebar = sidebar;
    for tab in SettingsTab::ALL {
        sidebar = sidebar.child(chrome::tab_item(
            tab,
            panel.tab == tab && !filter.is_active(),
        ));
    }

    let content = render_content(s, &filter);
    let body = row()
        .key("settings-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.bg)
        .child(sidebar)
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

fn render_content(s: &AppState, filter: &Filter) -> El {
    let t = theme::current_theme();
    let mut content = col()
        .key("settings-content")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .padding(space(16.0))
        .gap(space(tok::space::S3))
        .scroll(ScrollSpec::default());
    let mut found = 0usize;
    if filter.is_active() {
        for tab in SettingsTab::ALL {
            let sections = tab_sections(s, tab, filter);
            if sections.is_empty() {
                continue;
            }
            found += sections.len();
            content = content.child(
                text(format!("{} matches", tab.label()))
                    .key(format!("settings-search-group-{}", tab_key(tab)))
                    .font(type_::SECTION)
                    .color(t.text_secondary),
            );
            for section in sections {
                content = content.child(section);
            }
        }
    } else {
        for section in tab_sections(s, s.settings_panel.tab, filter) {
            found += 1;
            content = content.child(section);
        }
    }
    if found == 0 {
        content = content.child(
            text(format!(
                "No settings match \"{}\".",
                s.settings_panel.search.text().trim()
            ))
            .key("settings-search-empty")
            .font(type_::LABEL)
            .color(t.text_secondary)
            .padding(space(24.0)),
        );
    }
    content
}

fn tab_sections(s: &AppState, tab: SettingsTab, filter: &Filter) -> Vec<El> {
    match tab {
        SettingsTab::AudioDevices => audio::sections(s, filter),
        SettingsTab::VoiceTransmission => voice::sections(s, filter),
        SettingsTab::ScreenShare => video::sections(s, filter),
        SettingsTab::Interface => {
            let mut sections = interface::sections(s, filter);
            sections.extend(setup_entry::section(filter));
            sections
        }
        SettingsTab::Updates => updates::sections(s, filter),
    }
}

pub(super) fn tab_key(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::AudioDevices => "audio-devices",
        SettingsTab::VoiceTransmission => "voice-transmission",
        SettingsTab::ScreenShare => "screen-share",
        SettingsTab::Interface => "interface",
        SettingsTab::Updates => "updates",
    }
}
