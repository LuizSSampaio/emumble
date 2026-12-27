use emumble_app::state::{AppState, ContextTarget, UiAction};
use emumble_core::AppEvent;
use rune::Runtime;

use super::chat_support::snapshot;
use super::helpers::{click_key, element_keys, shell_runtime};

fn channel_rt() -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(500), None,))));
    });
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

#[test]
fn channel_info_opens_from_context_menu_instead_of_inline_button() {
    let mut rt = channel_rt();
    let keys = element_keys(&rt);
    assert!(!keys.contains("channel-info-4"));
    assert!(!keys.contains("channel-info-card-4"));
    assert!(keys.contains("channel-users-4"));

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("context-channel-info"));

    click_key(&mut rt, "context-channel-info");
    assert_eq!(rt.state.channel_tree.info_channel, Some(4));
    assert!(rt.state.context_menu.is_none());
    let keys = element_keys(&rt);
    assert!(keys.contains("channel-info-card-4"));
    assert!(keys.contains("channel-description-4"));
    assert!(rt.find("context-channel-info").is_none());
}

#[test]
fn channel_user_count_is_pinned_to_the_right_edge() {
    let rt = channel_rt();
    let row = rect(&rt, "channel-row-4");
    let badge = rect(&rt, "channel-users-4");
    let row_right = row[0] + row[2];
    let badge_right = badge[0] + badge[2];
    assert!(
        (row_right - badge_right).abs() <= 16.0,
        "user count should sit at the right edge: row right {row_right}, badge right {badge_right}"
    );
    assert!(badge[0] > row[0] + row[2] * 0.5);
}
