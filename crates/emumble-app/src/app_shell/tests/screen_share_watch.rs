use emumble_app::state::{AppState, UiAction};
use emumble_core::{BackendCommand, VdoChannelStreamDto};

fn discovered_stream(password_protected: bool, unlocked: bool) -> VdoChannelStreamDto {
    VdoChannelStreamDto {
        stream_id: "bob_share".to_owned(),
        channel_id: 4,
        publisher_session: Some(2),
        publisher_name: Some("bob".to_owned()),
        label: "Desktop".to_owned(),
        quality_summary: "720p30".to_owned(),
        has_audio: true,
        password_protected,
        unlocked,
        subscribed: false,
        local_owned: false,
        invite_url: "https://vdo.ninja/?view=bob_share".to_owned(),
        audio_gain_millis: 1_000,
        audio_muted: false,
    }
}

#[test]
fn watching_locked_stream_does_not_force_passwordless_subscribe() {
    let mut ui = AppState::default();
    ui.vdo_channel_streams
        .insert(4, vec![discovered_stream(true, false)]);
    ui.dispatch(UiAction::WatchStream {
        stream_id: "bob_share".to_owned(),
        password: None,
    });
    let commands = ui.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::SubscribeVdoStream(dto)
            if dto.stream_id == "bob_share"
                && dto.password.is_none()
                && !dto.no_password
    )));
}

#[test]
fn submitting_stream_password_keeps_password_mode_and_no_password_false() {
    let mut ui = AppState::default();
    ui.vdo_channel_streams
        .insert(4, vec![discovered_stream(true, false)]);
    ui.dispatch(UiAction::SubmitStreamPassword {
        stream_id: "bob_share".to_owned(),
        password: "secret".to_owned(),
    });
    let commands = ui.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::SubscribeVdoStream(dto)
            if dto.stream_id == "bob_share"
                && dto.password.as_deref() == Some("secret")
                && !dto.no_password
    )));
}
