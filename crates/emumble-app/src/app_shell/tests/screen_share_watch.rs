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

#[test]
fn delayed_stopped_from_previous_watch_preserves_renewed_watch() {
    use emumble_core::{AppEvent, VdoRoleDto, VdoStreamInfoDto, VdoStreamStateDto};

    let mut ui = AppState::default();
    ui.vdo_channel_streams
        .insert(4, vec![discovered_stream(false, true)]);
    ui.dispatch(UiAction::WatchStream {
        stream_id: "bob_share".to_owned(),
        password: None,
    });
    let gen1 = ui
        .take_pending_commands()
        .into_iter()
        .find_map(|cmd| match cmd {
            BackendCommand::SubscribeVdoStream(dto) => dto.watch_gen,
            _ => None,
        })
        .expect("watch_gen 1");

    ui.dispatch(UiAction::StopWatchingStream("bob_share".to_owned()));
    ui.dispatch(UiAction::WatchStream {
        stream_id: "bob_share".to_owned(),
        password: None,
    });
    let gen2 = ui
        .take_pending_commands()
        .into_iter()
        .find_map(|cmd| match cmd {
            BackendCommand::SubscribeVdoStream(dto) => dto.watch_gen,
            _ => None,
        })
        .expect("watch_gen 2");
    assert!(gen2 > gen1);

    let stopped = |generation| {
        AppEvent::VdoStreamUpdated(VdoStreamInfoDto {
            stream_id: "bob_share".to_owned(),
            room_id: "emumble_ch_4".to_owned(),
            label: "Desktop".to_owned(),
            peer_id: None,
            publisher_name: Some("bob".to_owned()),
            role: VdoRoleDto::Subscribe,
            state: VdoStreamStateDto::Stopped,
            channel_id: Some(4),
            has_audio: true,
            password_protected: false,
            video_codec: None,
            width: None,
            height: None,
            generation: Some(generation),
        })
    };

    assert!(!ui.apply_event(stopped(gen1)));
    assert!(ui.chat.watched_streams.contains("bob_share"));
    assert_eq!(ui.stage.focused_stream.as_deref(), Some("bob_share"));

    assert!(ui.apply_event(stopped(gen2)));
    assert!(!ui.chat.watched_streams.contains("bob_share"));
    assert_eq!(ui.stage.focused_stream, None);
}
