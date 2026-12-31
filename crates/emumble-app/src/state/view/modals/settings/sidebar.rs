//! Grouped sidebar navigation for the Settings popup.

use rune::tok::{self, type_};
use rune::{Color, El, ScrollSpec, col, el, icon, row, text};

use super::super::super::super::{AppState, SettingsGroup, SettingsTab, UiAction, theme};
use super::controls::space;
use super::navigation;

pub(super) fn render(
    active_tab: SettingsTab,
    search_active: bool,
    page_match_counts: &[(SettingsTab, usize)],
) -> El {
    let t = theme::current_theme();
    let mut sidebar = col()
        .key("settings-sidebar")
        .role("navigation")
        .label("Settings categories")
        .w(220.0)
        .h_full()
        .min_h(0.0)
        .shrink()
        .scroll(ScrollSpec::default())
        .gap(space(tok::space::S3))
        .padding(space(tok::space::S3))
        .fill(t.bg)
        .child(
            text("Categories")
                .key("settings-sidebar-title")
                .font(type_::SECTION)
                .color(t.text_secondary)
                .px(space(tok::space::S1)),
        );
    for group in SettingsGroup::ALL {
        let mut section = col()
            .key(format!("settings-nav-group-{}", group.key()))
            .w_full()
            .gap(2.0)
            .child(
                text(group.label())
                    .key(format!("settings-nav-group-{}-label", group.key()))
                    .font(type_::SECTION)
                    .color(t.text_secondary)
                    .px(space(tok::space::S2))
                    .py(space(tok::space::S1)),
            );
        for tab in navigation::tabs_in_group(group) {
            let matches = search_active
                .then(|| {
                    page_match_counts
                        .iter()
                        .find(|(candidate, _)| *candidate == tab)
                        .map(|(_, count)| *count)
                        .filter(|count| *count > 0)
                })
                .flatten();
            section = section.child(tab_item(tab, active_tab == tab && !search_active, matches));
        }
        sidebar = sidebar.child(section);
    }
    sidebar
}

fn tab_item(tab: SettingsTab, active: bool, match_count: Option<usize>) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let mut item = row()
        .key(format!("settings-tab-{}", tab.key()))
        .role("tab")
        .label(tab.label())
        .checked(active)
        .focusable(true)
        .w_full()
        .h(32.0)
        .items_center()
        .gap(space(tok::space::S2))
        .pl(space(tok::space::S1))
        .pr(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(if active {
            accent.alpha(0.14)
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::SelectSettingsTab(tab));
        })
        .child(
            el().w(3.0)
                .h(18.0)
                .radius(2.0)
                .fill(if active { accent } else { Color::TRANSPARENT })
                .a11y_hidden(),
        )
        .child(
            icon(navigation::icon_for(tab), 15.0)
                .key(format!("settings-tab-{}-icon", tab.key()))
                .color(if active { accent } else { t.text_secondary }),
        )
        .child(
            text(tab.label().to_owned())
                .grow(1.0)
                .min_w(0.0)
                .font(type_::LABEL)
                .color(if active { t.text } else { t.text_secondary }),
        );
    if let Some(count) = match_count {
        item = item.child(
            row()
                .key(format!("settings-tab-{}-match-count", tab.key()))
                .px(space(tok::space::S1))
                .py(1.0)
                .radius(tok::radius::SM)
                .fill(accent.alpha(0.16))
                .child(
                    text(count.to_string())
                        .font(type_::MONO_CAPTION.mono())
                        .color(accent),
                ),
        );
    }
    item
}
