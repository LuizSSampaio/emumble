use rune::{Color, Cx, Env, Runtime, col, row, text};

use super::*;
use crate::state::{ContextMenuState, ContextTarget, UiAction};

fn menu_at(position: [f32; 2]) -> El {
    let mut menu = FloatingContextMenu::new("abstract-menu", "Actions", position);
    menu.push(ContextMenuEntry::header("abstract-header", "Header"));
    menu.push(ContextMenuEntry::action(
        "abstract-action",
        "Set Draft",
        &icons::PLUS,
        Color::WHITE,
        UiAction::SetComposer("from-menu".into()),
    ));
    menu.push(ContextMenuEntry::custom(
        row().key("abstract-custom").child(text("custom")),
    ));
    menu.push(ContextMenuEntry::divider("abstract-divider"));
    menu.into_el(UiAction::CloseContextMenu)
}

fn menu_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    col()
        .key("test-root")
        .size(800.0, 600.0)
        .child(menu_at([120.0, 90.0]))
}

fn edge_menu_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    col()
        .key("test-root")
        .size(800.0, 600.0)
        .child(menu_at([799.0, 500.0]))
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

#[test]
fn reusable_floating_menu_renders_entries_at_pointer_and_dispatches_actions() {
    let view: fn(&AppState, &mut Cx<AppState>) -> El = menu_view;
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        (800.0, 600.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let keys: std::collections::BTreeSet<_> =
        rt.elements().into_iter().filter_map(|el| el.key).collect();
    for key in [
        "abstract-menu",
        "abstract-menu-title",
        "abstract-menu-close",
        "abstract-header",
        "abstract-action",
        "abstract-action-icon",
        "abstract-custom",
        "abstract-divider",
    ] {
        assert!(keys.contains(key), "missing abstract menu element {key}");
    }
    let menu = rect(&rt, "abstract-menu");
    assert!((menu[0] - 120.0).abs() <= 8.0, "menu x {}", menu[0]);
    assert!((menu[1] - 90.0).abs() <= 8.0, "menu y {}", menu[1]);
    assert!((menu[2] - 246.0).abs() <= 1.0, "menu width {}", menu[2]);

    rt.click("abstract-action");
    rt.frame(0.0);
    assert_eq!(rt.state.chat.composer, "from-menu");
}

#[test]
fn floating_menu_clamps_to_window_bounds_and_sanitizes_anchor() {
    let view: fn(&AppState, &mut Cx<AppState>) -> El = edge_menu_view;
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        (800.0, 600.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let menu = rect(&rt, "abstract-menu");
    assert!(
        menu[0] >= 8.0 && menu[0] + menu[2] <= 792.0,
        "menu rect {menu:?}"
    );
    assert!(
        menu[1] >= 8.0 && menu[1] + menu[3] <= 592.0,
        "menu rect {menu:?}"
    );

    let state = AppState {
        context_menu: Some(ContextMenuState::new(
            ContextTarget::Channel(1),
            [f32::NAN, f32::INFINITY],
        )),
        ..AppState::default()
    };
    assert_eq!(state.context_menu.unwrap().position, [0.0, 0.0]);
}

#[test]
fn disabled_entry_and_copy_text_entry_behave_properly() {
    fn view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
        let mut menu = FloatingContextMenu::new("copy-menu", "Actions", [40.0, 40.0]);
        menu.push(ContextMenuEntry::item(
            "disabled-item",
            "Disabled",
            &icons::COPY,
            Color::WHITE,
            false,
            false,
            Some("Ctrl+C".to_owned()),
            Option::<fn(&mut AppState, &mut Tx)>::None,
        ));
        menu.push(ContextMenuEntry::copy_text(
            "copy-item",
            "Copy Value",
            "copied-payload",
        ));
        col()
            .key("test-root")
            .size(800.0, 600.0)
            .child(menu.into_el(UiAction::CloseContextMenu))
    }

    let board = rune::clipboard::memory();
    let mut rt = Runtime::new(
        AppState::default(),
        view as fn(&AppState, &mut Cx<AppState>) -> El,
        (800.0, 600.0),
        Env::new(true, 1.0),
    );
    rt.use_clipboard(&board);
    rt.frame(0.0);
    let disabled = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("disabled-item"))
        .expect("disabled item");
    assert!(disabled.disabled);
    rt.click("copy-item");
    rt.frame(0.0);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("copied-payload")
    );
}
