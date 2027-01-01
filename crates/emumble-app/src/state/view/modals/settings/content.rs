//! Content column for the Settings popup: page header, search summary, and section list.

use rune::tok::{self, type_};
use rune::{Color, El, Icon, ScrollSpec, col, icon, row, text};

use super::super::super::super::{AppState, SettingsTab, UiAction, theme};
use super::super::super::icons;
use super::controls::{Filter, secondary_button, space};
use super::navigation;

const PAGE_TITLE: rune::TextStyle = rune::TextStyle::new(17.0, 600.0);

pub(super) fn render_content(
    s: &AppState,
    filter: &Filter,
    results: Vec<(SettingsTab, Vec<El>, usize)>,
) -> El {
    let header = content_header(s, filter, &results);
    col()
        .key("settings-content-column")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(header)
        .child(super::chrome::divider("settings-content-header-divider"))
        .child(content_body(s, filter, results))
}

fn content_header(s: &AppState, filter: &Filter, results: &[(SettingsTab, Vec<El>, usize)]) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let (glyph, title, subtitle) = if filter.is_active() {
        let total: usize = results.iter().map(|(_, _, count)| *count).sum();
        let pages = results.len();
        let query = s.settings_panel.search.text().trim().to_owned();
        let results_word = if total == 1 { "result" } else { "results" };
        let pages_word = if pages == 1 { "page" } else { "pages" };
        let subtitle = if results.is_empty() {
            format!("No settings matched \"{query}\"")
        } else {
            format!("{total} {results_word} across {pages} {pages_word} for \"{query}\"")
        };
        (&icons::SEARCH, "Search results".to_owned(), subtitle)
    } else {
        let tab = s.settings_panel.tab;
        (
            navigation::icon_for(tab),
            tab.label().to_owned(),
            tab.description().to_owned(),
        )
    };
    row()
        .key("settings-page-header")
        .w_full()
        .gap(space(tok::space::S3))
        .items_center()
        .px(space(24.0))
        .py(space(16.0))
        .child(icon_chip(
            "settings-page-icon-chip",
            "settings-page-icon",
            glyph,
            accent,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .key("settings-page-title")
                        .font(PAGE_TITLE)
                        .color(t.text),
                )
                .child(
                    text(subtitle)
                        .key("settings-page-subtitle")
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .wrap_anywhere(),
                ),
        )
}

fn icon_chip(key: &str, glyph_key: &str, glyph: &'static Icon, color: Color) -> El {
    row()
        .key(key.to_owned())
        .size(40.0, 40.0)
        .center()
        .radius(tok::radius::MD)
        .fill(color.alpha(0.14))
        .border(1.0, color.alpha(0.35))
        .child(icon(glyph, 19.0).key(glyph_key.to_owned()).color(color))
}

fn content_body(s: &AppState, filter: &Filter, results: Vec<(SettingsTab, Vec<El>, usize)>) -> El {
    let mut content = col()
        .key("settings-content")
        .grow(1.0)
        .min_h(0.0)
        .padding(space(16.0))
        .gap(space(tok::space::S3))
        .scroll(ScrollSpec::default());
    if filter.is_active() {
        if results.is_empty() {
            content = content.child(empty_state(s));
        } else {
            for (tab, sections, count) in results {
                content = content.child(search_page_header(tab, count));
                for section in sections {
                    content = content.child(section);
                }
            }
        }
    } else {
        for (_, sections, _) in results {
            for section in sections {
                content = content.child(section);
            }
        }
    }
    content
}

fn search_page_header(tab: SettingsTab, count: usize) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let count_label = if count == 1 {
        "1 setting".to_owned()
    } else {
        format!("{count} settings")
    };
    row()
        .key(format!("settings-search-group-{}", tab.key()))
        .w_full()
        .items_center()
        .justify_between()
        .gap(space(tok::space::S2))
        .pt(space(tok::space::S1))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .gap(space(tok::space::S2))
                .child(
                    icon(navigation::icon_for(tab), 15.0)
                        .key(format!("settings-search-group-{}-icon", tab.key()))
                        .color(accent),
                )
                .child(
                    col()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(tab.label().to_owned())
                                .key(format!("settings-search-group-{}-title", tab.key()))
                                .font(type_::SECTION)
                                .color(t.text),
                        )
                        .child(
                            text(count_label)
                                .key(format!("settings-search-group-{}-count", tab.key()))
                                .font(type_::LABEL)
                                .color(t.text_secondary),
                        ),
                ),
        )
        .child(secondary_button(
            &format!("settings-search-open-{}", tab.key()),
            "Open",
            UiAction::SelectSettingsTab(tab),
        ))
}

fn empty_state(s: &AppState) -> El {
    let t = theme::current_theme();
    col()
        .key("settings-search-empty-state")
        .w_full()
        .items_center()
        .gap(space(tok::space::S2))
        .padding(space(32.0))
        .child(icon_chip(
            "settings-search-empty-icon-chip",
            "settings-search-empty-icon",
            &icons::SEARCH,
            t.text_secondary,
        ))
        .child(
            text(format!(
                "No settings match \"{}\".",
                s.settings_panel.search.text().trim()
            ))
            .key("settings-search-empty")
            .font(type_::LABEL)
            .color(t.text)
            .wrap_anywhere(),
        )
        .child(
            text("Try a shorter keyword or browse the categories on the left.")
                .key("settings-search-empty-hint")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap_anywhere(),
        )
}
