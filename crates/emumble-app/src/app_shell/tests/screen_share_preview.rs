use emumble_app::state::{AppState, UiAction};
use emumble_core::{
    AppEvent, BackendCommand, MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser,
    VdoRoleDto, VdoStreamInfoDto, VdoStreamStateDto,
};
use rune::{App, AppSpec, Env};

use super::helpers::{click_key, element_keys, shell_runtime};

pub(super) fn connected_snapshot() -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session: 1,
        channels: vec![MumbleChannel {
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
        }],
        users: vec![MumbleUser {
            session: 1,
            user_id: Some(1),
            name: "alice".to_owned(),
            channel_id: 4,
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

fn local_share_info(stream_id: &str) -> VdoStreamInfoDto {
    VdoStreamInfoDto {
        stream_id: stream_id.to_owned(),
        room_id: "emumble_ch_4".to_owned(),
        label: "Screen Share".to_owned(),
        peer_id: None,
        publisher_name: Some("alice".to_owned()),
        role: VdoRoleDto::Publish,
        state: VdoStreamStateDto::Active,
        channel_id: Some(4),
        has_audio: true,
        password_protected: false,
        video_codec: None,
        width: Some(1280),
        height: Some(720),
        generation: Some(1),
    }
}

#[test]
fn sharer_preview_pause_resume_and_stop_controls_work() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    state.apply_event(AppEvent::VdoStreamUpdated(local_share_info("my_pub")));
    state.apply_event(AppEvent::VdoStreamFrameAvailable {
        stream_id: "my_pub".to_owned(),
        width: 1280,
        height: 720,
        pts_us: 1,
    });
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("stream-tile-my_pub"));
    assert!(keys.contains("stream-preview-pause-my_pub"));
    assert!(keys.contains("stream-stop-share-my_pub"));
    assert!(!keys.contains("stream-stats-toggle-my_pub"));
    assert!(!keys.contains("stage-layout-label"));

    click_key(&mut rt, "stream-preview-pause-my_pub");
    assert!(rt.state.stage.local_preview_paused);
    let keys = element_keys(&rt);
    assert!(keys.contains("video-frame-paused-my_pub"));
    assert!(keys.contains("video-frame-resume-my_pub"));
    assert!(
        rt.state
            .take_pending_commands()
            .contains(&BackendCommand::SetLocalSharePreviewPaused(true))
    );

    click_key(&mut rt, "video-frame-resume-my_pub");
    assert!(!rt.state.stage.local_preview_paused);
    assert!(
        !rt.elements()
            .into_iter()
            .any(|el| el.key.as_deref() == Some("video-frame-paused-my_pub") && !el.exiting)
    );
    assert!(
        rt.state
            .take_pending_commands()
            .contains(&BackendCommand::SetLocalSharePreviewPaused(false))
    );

    click_key(&mut rt, "stream-stop-share-my_pub");
    assert!(
        rt.state
            .take_pending_commands()
            .contains(&BackendCommand::StopScreenShare)
    );
}

#[test]
fn preview_auto_pauses_in_background_and_preserves_manual_pause() {
    let spec = AppSpec::new(
        "emumble-test",
        (1120.0, 720.0),
        || {
            let mut s = AppState::default();
            s.apply_event(AppEvent::ServerSynced(connected_snapshot()));
            s.apply_event(AppEvent::VdoStreamUpdated(local_share_info("my_pub")));
            s
        },
        crate::app_shell::view_shell,
    );
    let mut rt = App::new(spec)
        .on_focus(crate::app_shell::on_focus_shell)
        .on_visibility(crate::app_shell::on_visibility_shell)
        .headless_runtime((1120.0, 720.0), Env::new(true, 1.0));
    rt.window_focus(true);
    rt.frame(0.0);
    let _ = rt.state.take_pending_commands();

    rt.window_focus(false);
    rt.frame(0.0);
    assert!(rt.state.is_local_preview_auto_paused());
    assert!(element_keys(&rt).contains("video-frame-paused-my_pub"));
    assert!(
        rt.state
            .take_pending_commands()
            .contains(&BackendCommand::SetLocalSharePreviewPaused(true))
    );

    rt.window_focus(true);
    rt.frame(0.0);
    assert!(!rt.state.is_local_preview_effectively_paused());
    assert!(
        rt.state
            .take_pending_commands()
            .contains(&BackendCommand::SetLocalSharePreviewPaused(false))
    );

    rt.set_live_visible(false);
    rt.frame(0.0);
    assert!(rt.state.is_local_preview_auto_paused());
    assert!(
        rt.state
            .take_pending_commands()
            .contains(&BackendCommand::SetLocalSharePreviewPaused(true))
    );

    rt.set_live_visible(true);
    rt.frame(0.0);
    assert!(!rt.state.is_local_preview_effectively_paused());

    // Manual pause persists across blur/refocus.
    rt.state.dispatch(UiAction::SetLocalPreviewPaused(true));
    let _ = rt.state.take_pending_commands();
    rt.window_focus(false);
    rt.window_focus(true);
    assert!(rt.state.stage.local_preview_paused);
    assert!(rt.state.is_local_preview_effectively_paused());
    assert!(!rt.state.is_local_preview_auto_paused());

    // Disabling auto_pause_preview_in_background prevents background pause.
    rt.state.dispatch(UiAction::SetLocalPreviewPaused(false));
    rt.state.settings.vdo.auto_pause_preview_in_background = false;
    rt.window_focus(false);
    assert!(!rt.state.is_local_preview_effectively_paused());
}

fn render_badge_text(state: &AppState, dims: (u32, u32), sid: &str) -> Option<String> {
    use rune::{Cx, El, Runtime};
    use std::cell::RefCell;

    thread_local! {
        static TEST_PRESENTER: RefCell<Option<emumble_app::state::VideoFramePresenter>> =
            const { RefCell::new(None) };
    }
    fn view_with_test_presenter(ui: &AppState, _cx: &mut Cx<AppState>) -> El {
        TEST_PRESENTER.with(|cell| {
            let guard = cell.borrow();
            emumble_app::state::render_with_frames(ui, guard.as_ref())
        })
    }

    let (w, h) = dims;
    let rgba: std::sync::Arc<[u8]> = std::sync::Arc::from(vec![0u8; (w * h * 4) as usize]);
    let mut presenter = emumble_app::state::VideoFramePresenter::new();
    let _ = presenter.push_shared(sid, w, h, 1, rgba);
    TEST_PRESENTER.with(|cell| *cell.borrow_mut() = Some(presenter));
    let mut rt = Runtime::new(
        state.clone(),
        view_with_test_presenter,
        (1280.0, 800.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let elements = rt.elements();
    TEST_PRESENTER.with(|cell| *cell.borrow_mut() = None);

    let res_key = format!("stream-resolution-{sid}");
    let res_idx = elements
        .iter()
        .position(|el| el.key.as_deref() == Some(&res_key))?;
    elements[res_idx..]
        .iter()
        .take(3)
        .find_map(|el| el.text.clone())
}

#[test]
fn resolution_badge_falls_back_to_presented_dims_and_prefers_frame_event_dims() {
    let sid = "bob_live";
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    state.apply_event(AppEvent::VdoStreamUpdated(VdoStreamInfoDto {
        stream_id: sid.to_owned(),
        room_id: "emumble_ch_4".to_owned(),
        label: "Bob Share".to_owned(),
        peer_id: None,
        publisher_name: Some("bob".to_owned()),
        role: VdoRoleDto::Subscribe,
        state: VdoStreamStateDto::Active,
        channel_id: Some(4),
        has_audio: false,
        password_protected: false,
        video_codec: None,
        width: None,
        height: None,
        generation: None,
    }));

    assert_eq!(
        render_badge_text(&state, (320, 240), sid).as_deref(),
        Some("320x240")
    );

    // Frame event dimensions (e.g. original capture size) take precedence over downscaled preview.
    state.apply_event(AppEvent::VdoStreamFrameAvailable {
        stream_id: sid.to_owned(),
        width: 1920,
        height: 1080,
        pts_us: 2,
    });
    assert_eq!(
        render_badge_text(&state, (1280, 720), sid).as_deref(),
        Some("1920x1080")
    );
}
