//! Layout regression tests asserting rendered elements stay inside their boxes.

mod fixtures;

use emumble_app::state::{ContextTarget, SetupWizardState, UiAction};
use emumble_core::{CaptureSourceDto, CaptureSourceKindDto};
use fixtures::{assert_elements_respect_boxes, inside, render, rich_state, runtime_sized};

#[test]
fn every_visible_element_respects_its_box_across_surfaces_and_window_sizes() {
    let base = rich_state();
    for (size, size_label) in [((1120.0, 720.0), "1120x720"), ((640.0, 480.0), "640x480")] {
        let surfaces = [
            ("main", base.clone()),
            ("settings", {
                let mut s = base.clone();
                s.settings_panel.open = true;
                s
            }),
            ("notifications", {
                let mut s = base.clone();
                s.notification_center.open = true;
                s
            }),
            ("bookmarks", {
                let mut s = base.clone();
                s.bookmarks_open = true;
                s
            }),
            ("share-picker", {
                let mut s = base.clone();
                s.share_picker.open = true;
                s.capture_sources = vec![CaptureSourceDto {
                    id: "mon-0".into(),
                    title: "A very long monitor name that might overflow its card 1234567890"
                        .into(),
                    kind: CaptureSourceKindDto::Monitor,
                    width: 1920,
                    height: 1080,
                    thumbnail: None,
                }];
                s
            }),
            ("wizard", {
                let mut s = base.clone();
                s.setup_wizard = SetupWizardState::opened_from(&s.settings);
                s
            }),
        ];
        for (surface, state) in surfaces {
            let mut rt = runtime_sized(state, size);
            render(&mut rt);
            assert_elements_respect_boxes(&rt, size, &format!("{size_label}-{surface}"));
        }
    }
}

#[test]
fn long_channel_and_user_names_truncate_without_pushing_badges_out() {
    let mut rt = runtime_sized(rich_state(), (1120.0, 720.0));
    render(&mut rt);
    let els = rt.elements();
    for (name_key, row_key, badge_key) in [
        ("channel-name-1", "channel-row-1", "channel-users-1"),
        ("channel-name-2", "channel-row-2", "channel-users-2"),
        ("user-name-1", "user-row-1", "user-registered-1"),
    ] {
        let row = els
            .iter()
            .find(|el| el.key.as_deref() == Some(row_key))
            .unwrap_or_else(|| panic!("missing {row_key}"));
        let name = els
            .iter()
            .find(|el| el.key.as_deref() == Some(name_key))
            .unwrap_or_else(|| panic!("missing {name_key}"));
        let badge = els
            .iter()
            .find(|el| el.key.as_deref() == Some(badge_key))
            .unwrap_or_else(|| panic!("missing {badge_key}"));
        assert!(
            inside(name.rect, row.rect),
            "{name_key} {:?} escapes {row_key} {:?}",
            name.rect,
            row.rect
        );
        assert!(
            inside(badge.rect, row.rect),
            "{badge_key} {:?} escapes {row_key} {:?}",
            badge.rect,
            row.rect
        );
        assert!(name.text_cut, "{name_key} should truncate long text");
        assert!(row.clips, "{row_key} should clip descendants to its box");
    }
}

#[test]
fn long_unbroken_chat_text_wraps_inside_the_message_card() {
    let mut rt = runtime_sized(rich_state(), (1120.0, 720.0));
    render(&mut rt);
    let els = rt.elements();
    let message = els
        .iter()
        .find(|el| el.key.as_deref() == Some("chat-message-0"))
        .expect("chat message body");
    let span = els
        .iter()
        .find(|el| el.key.as_deref() == Some("chat-span-0-0-0"))
        .expect("chat message span");
    assert!(span.wrap, "long chat span should wrap");
    assert!(!span.text_cut, "wrapped chat span should not be truncated");
    assert!(
        inside(span.rect, message.rect),
        "chat span {:?} escapes message {:?}",
        span.rect,
        message.rect
    );
    assert!(
        span.rect[3] > 20.0,
        "long chat span should wrap onto multiple lines: {:?}",
        span.rect
    );
    assert!(message.clips, "chat message card should clip descendants");
}

#[test]
fn status_and_top_bars_wrap_children_within_narrow_window() {
    let mut rt = runtime_sized(rich_state(), (640.0, 480.0));
    render(&mut rt);
    let els = rt.elements();
    for (bar_key, children) in [
        (
            "bottom-status-bar",
            vec![
                "status-transport-rtt",
                "notification-center-button",
                "status-mic-label",
            ],
        ),
        (
            "top-action-bar",
            vec![
                "server-channel-status",
                "settings-button",
                "connect-bookmarks-button",
            ],
        ),
    ] {
        let bar = els
            .iter()
            .find(|el| el.key.as_deref() == Some(bar_key))
            .unwrap_or_else(|| panic!("missing {bar_key}"));
        assert!(bar.clips, "{bar_key} should clip descendants");
        for key in children {
            let child = els
                .iter()
                .find(|el| el.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                inside(child.rect, bar.rect),
                "{key} {:?} escapes {bar_key} {:?}",
                child.rect,
                bar.rect
            );
        }
    }
}

#[test]
fn dialogs_fit_inside_small_window_and_clip_scrolling_content() {
    let mut state = rich_state();
    state.settings_panel.open = true;
    state.notification_center.open = true;
    let mut rt = runtime_sized(state, (640.0, 480.0));
    render(&mut rt);
    let els = rt.elements();
    for key in ["settings-dialog", "notification-center-panel"] {
        let el = els
            .iter()
            .find(|el| el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            inside(el.rect, [0.0, 0.0, 640.0, 480.0]),
            "{key} {:?} escapes window",
            el.rect
        );
        assert!(el.clips, "{key} should clip descendants to its box");
    }

    let mut state = rich_state();
    state.bookmarks_open = true;
    let mut rt = runtime_sized(state, (420.0, 360.0));
    render(&mut rt);
    let els = rt.elements();
    let dialog = els
        .iter()
        .find(|el| el.key.as_deref() == Some("bookmarks-modal"))
        .expect("bookmarks modal");
    assert!(
        inside(dialog.rect, [0.0, 0.0, 420.0, 360.0]),
        "bookmarks modal {:?} escapes window",
        dialog.rect
    );
    assert!(dialog.clips, "bookmarks modal should clip descendants");
    let body = els
        .iter()
        .find(|el| el.key.as_deref() == Some("bookmarks-modal-body"))
        .expect("bookmarks modal body");
    assert!(
        body.scroll_axes[1],
        "popup body should scroll when content is taller"
    );
}

#[test]
fn context_menu_entries_keep_labels_and_shortcuts_inside_the_menu() {
    let mut state = rich_state();
    state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(1)));
    let mut rt = runtime_sized(state, (420.0, 360.0));
    render(&mut rt);
    let els = rt.elements();
    let menu_idx = els
        .iter()
        .position(|el| el.key.as_deref() == Some("context-menu"))
        .expect("context menu");
    let menu = &els[menu_idx];
    assert!(
        inside(menu.rect, [0.0, 0.0, 420.0, 360.0]),
        "context menu {:?} escapes window",
        menu.rect
    );
    assert!(menu.clips, "context menu should clip descendants");
    let entries: Vec<_> = els
        .iter()
        .filter(|el| el.parent == Some(menu_idx))
        .collect();
    assert!(!entries.is_empty(), "menu should have entries");
    for el in entries {
        assert!(
            inside(el.rect, menu.rect),
            "{:?} ({}) rect {:?} escapes menu {:?}",
            el.key,
            el.role,
            el.rect,
            menu.rect
        );
    }
}
