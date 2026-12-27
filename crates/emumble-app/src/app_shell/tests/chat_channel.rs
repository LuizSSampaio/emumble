use emumble_app::state::{AppState, ChatTab, UiAction};
use emumble_core::AppEvent;

use super::chat_support::{snapshot, user};
use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

#[test]
fn active_chat_follows_connected_channel_on_sync_and_own_move() {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);
    assert_eq!(rt.state.chat.active_tab, ChatTab::Channel(0));

    rt.update(|state, _| {
        state.apply_event(AppEvent::ServerSynced(snapshot(
            1,
            4,
            Some(500),
            Some(4096),
        )));
    });
    rt.frame(DT);
    assert_eq!(rt.state.chat.active_tab, ChatTab::Channel(4));
    assert_eq!(rt.state.current_channel_id(), Some(4));
    let active = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-active-tab"))
        .expect("active chat label");
    assert_eq!(active.text.as_deref(), Some("Conversation: Channel 4"));

    rt.update(|state, _| {
        state.dispatch(UiAction::SwitchChatTab(ChatTab::Server));
    });
    rt.frame(DT);
    assert_eq!(rt.state.chat.active_tab, ChatTab::Server);

    rt.update(|state, _| {
        state.apply_event(AppEvent::UserUpdated(user(1, "alice", 2)));
    });
    rt.frame(DT);
    assert_eq!(rt.state.chat.active_tab, ChatTab::Channel(2));
    assert_eq!(rt.state.current_channel_id(), Some(2));
    assert_eq!(rt.state.channel_tree.active_channel, Some(2));

    rt.update(|state, _| {
        state.dispatch(UiAction::SwitchChatTab(ChatTab::Server));
    });
    let mut muted = user(1, "alice", 2);
    muted.self_mute = true;
    rt.update(|state, _| {
        state.apply_event(AppEvent::UserUpdated(muted));
    });
    rt.frame(DT);
    assert_eq!(rt.state.chat.active_tab, ChatTab::Server);
}
