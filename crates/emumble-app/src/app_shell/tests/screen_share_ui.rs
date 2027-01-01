use emumble_app::state::{AppState, UiAction};
use emumble_core::{
    AppEvent, BackendCommand, CaptureSourceDto, CaptureSourceKindDto, MumbleChannel,
    MumbleServerConfig, MumbleServerSnapshot, MumbleUser, VdoChannelStreamDto, VdoRoleDto,
    VdoStreamInfoDto, VdoStreamStateDto,
};
use rune::{Key, KeyEvent};

use super::helpers::{click_key, element_keys, shell_runtime};

const DT: f64 = 1.0 / 60.0;

fn sample_snapshot(own_channel: u32) -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session: 1,
        channels: vec![
            MumbleChannel {
                id: 4,
                parent_id: Some(0),
                name: "Alpha".to_owned(),
                description_html: None,
                description_spans: Vec::new(),
                links: Vec::new(),
                temporary: false,
                position: 0,
                max_users: 0,
                is_enter_restricted: false,
                can_enter: true,
            },
            MumbleChannel {
                id: 5,
                parent_id: Some(0),
                name: "Beta".to_owned(),
                description_html: None,
                description_spans: Vec::new(),
                links: Vec::new(),
                temporary: false,
                position: 1,
                max_users: 0,
                is_enter_restricted: false,
                can_enter: true,
            },
        ],
        users: vec![MumbleUser {
            session: 1,
            user_id: Some(1),
            name: "alice".to_owned(),
            channel_id: own_channel,
            self_mute: false,
            self_deaf: false,
            mute: false,
            deaf: false,
            suppress: false,
            priority_speaker: false,
            recording: false,
            comment_html: None,
            comment_spans: Vec::new(),
            cert_hash: None,
        }],
        config: MumbleServerConfig::default(),
        permissions: Vec::new(),
    }
}

fn channel_stream(
    stream_id: &str,
    publisher_name: Option<&str>,
    password_protected: bool,
    unlocked: bool,
    local_owned: bool,
) -> VdoChannelStreamDto {
    VdoChannelStreamDto {
        stream_id: stream_id.to_owned(),
        channel_id: 4,
        publisher_session: Some(if local_owned { 1 } else { 2 }),
        publisher_name: publisher_name.map(str::to_owned),
        label: "Desktop".to_owned(),
        quality_summary: "720p30".to_owned(),
        has_audio: true,
        password_protected,
        unlocked,
        subscribed: false,
        local_owned,
        invite_url: format!("https://vdo.ninja/?view={stream_id}"),
        audio_gain_millis: 1_000,
        audio_muted: false,
    }
}

fn type_into(rt: &mut rune::Runtime<AppState>, key: &str, text: &str) {
    click_key(rt, key);
    for ch in text.chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
}

#[test]
fn share_picker_renders_as_dialog_escape_closes_and_inputs_submit() {
    let mut rt = shell_runtime(AppState::default());
    rt.state
        .apply_event(AppEvent::ServerSynced(sample_snapshot(4)));
    rt.frame(0.0);

    rt.state.dispatch(UiAction::OpenSharePicker);
    rt.frame(0.0);
    let dialog = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("share-picker-modal"))
        .expect("share picker dialog");
    assert_eq!(dialog.role, "dialog");

    rt.state.dispatch(UiAction::CaptureSourcesLoaded(vec![
        CaptureSourceDto {
            id: "mon-0".to_owned(),
            title: "Monitor 1".to_owned(),
            kind: CaptureSourceKindDto::Monitor,
            width: 1920,
            height: 1080,
            thumbnail: None,
        },
        CaptureSourceDto {
            id: "win-1".to_owned(),
            title: "Browser".to_owned(),
            kind: CaptureSourceKindDto::Window,
            width: 1280,
            height: 720,
            thumbnail: None,
        },
    ]));
    assert_eq!(
        rt.state.share_picker.selected_source.as_deref(),
        Some("mon-0")
    );
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(!keys.contains("share-picker-label") && !keys.contains("share-picker-password"));
    click_key(&mut rt, "share-picker-advanced-toggle");

    type_into(&mut rt, "share-picker-label", " Demo");
    type_into(&mut rt, "share-picker-password", "pw123");
    click_key(&mut rt, "share-start-button");

    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto)
            if dto.source_id == "mon-0"
                && dto.label == "Screen Share Demo"
                && dto.password.as_deref() == Some("pw123")
                && !dto.no_password
    )));

    click_key(&mut rt, "share-screen-button");
    assert!(rt.state.share_picker.open);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(DT);
    assert!(!rt.state.share_picker.open);
}

#[test]
fn locked_stream_card_password_input_submits_unlock() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(sample_snapshot(4)));
    state.apply_event(AppEvent::VdoDiscoveredStreamsUpdated {
        channel_id: 4,
        streams: vec![channel_stream(
            "bob_locked",
            Some("Bob"),
            true,
            false,
            false,
        )],
    });
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    type_into(&mut rt, "stream-card-password-field-bob_locked", "hunter2");
    click_key(&mut rt, "stream-card-password-submit-bob_locked");

    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::SubscribeVdoStream(dto)
            if dto.stream_id == "bob_locked"
                && dto.password.as_deref() == Some("hunter2")
                && !dto.no_password
    )));
}

#[test]
fn local_owned_stream_card_shows_stop_sharing_not_watch() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(sample_snapshot(4)));
    state.apply_event(AppEvent::VdoDiscoveredStreamsUpdated {
        channel_id: 4,
        streams: vec![channel_stream("my_share", Some("alice"), false, true, true)],
    });
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("stream-card-stop-share-my_share"));
    assert!(!keys.contains("stream-card-watch-my_share"));
}

#[test]
fn stage_tile_renders_sharer_and_frame_dims_and_clears_on_stop_prompt_or_channel_switch() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(sample_snapshot(4)));
    state.apply_event(AppEvent::VdoDiscoveredStreamsUpdated {
        channel_id: 4,
        streams: vec![channel_stream("bob_live", Some("Bob"), false, true, false)],
    });
    state.dispatch(UiAction::WatchStream {
        stream_id: "bob_live".to_owned(),
        password: None,
    });
    state.apply_event(AppEvent::VdoStreamUpdated(VdoStreamInfoDto {
        stream_id: "bob_live".to_owned(),
        room_id: "emumble_ch_4".to_owned(),
        label: "bob_live".to_owned(),
        peer_id: None,
        publisher_name: None,
        role: VdoRoleDto::Subscribe,
        state: VdoStreamStateDto::Active,
        channel_id: Some(4),
        has_audio: true,
        password_protected: false,
        video_codec: None,
        width: None,
        height: None,
        generation: None,
    }));
    state.apply_event(AppEvent::VdoStreamFrameAvailable {
        stream_id: "bob_live".to_owned(),
        width: 1280,
        height: 720,
        pts_us: 33_333,
    });

    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let elements = rt.elements();
    assert!(elements.iter().any(|el| {
        el.key.as_deref() == Some("stream-sharer-bob_live") && el.text.as_deref() == Some("Bob")
    }));
    let res_idx = elements
        .iter()
        .position(|el| el.key.as_deref() == Some("stream-resolution-bob_live"))
        .expect("resolution badge should render");
    assert!(
        elements[res_idx..]
            .iter()
            .take(3)
            .any(|el| el.text.as_deref() == Some("1280x720")),
        "resolution badge should display decoded vdo_frames dims 1280x720"
    );

    // VdoStreamUpdated(Stopped) clears watched_streams and focused_stream.
    rt.state
        .apply_event(AppEvent::VdoStreamUpdated(VdoStreamInfoDto {
            stream_id: "bob_live".to_owned(),
            room_id: "emumble_ch_4".to_owned(),
            label: "bob_live".to_owned(),
            peer_id: None,
            publisher_name: Some("Bob".to_owned()),
            role: VdoRoleDto::Subscribe,
            state: VdoStreamStateDto::Stopped,
            channel_id: Some(4),
            has_audio: true,
            password_protected: false,
            video_codec: None,
            width: None,
            height: None,
            generation: None,
        }));
    assert!(!rt.state.chat.watched_streams.contains("bob_live"));
    assert_eq!(rt.state.stage.focused_stream, None);

    // VdoPasswordRequired clears watched_streams and focused_stream.
    rt.state.chat.watched_streams.insert("bob_live".to_owned());
    rt.state.stage.focused_stream = Some("bob_live".to_owned());
    rt.state.apply_event(AppEvent::VdoPasswordRequired {
        stream_id: "bob_live".to_owned(),
    });
    assert!(!rt.state.chat.watched_streams.contains("bob_live"));
    assert_eq!(rt.state.stage.focused_stream, None);

    // Own user switching channel clears watched_streams and focused_stream.
    rt.state.chat.watched_streams.insert("bob_live".to_owned());
    rt.state.stage.focused_stream = Some("bob_live".to_owned());
    let mut moved = sample_snapshot(5).users[0].clone();
    moved.channel_id = 5;
    rt.state.apply_event(AppEvent::UserUpdated(moved));
    assert!(!rt.state.chat.watched_streams.contains("bob_live"));
    assert_eq!(rt.state.stage.focused_stream, None);
}
