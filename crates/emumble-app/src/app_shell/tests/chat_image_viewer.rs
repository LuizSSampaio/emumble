use emumble_app::state::AppState;
use emumble_core::{AppEvent, ChatTarget, SanitizedTextMessage};
use rune::{ElementInfo, Key, KeyEvent, MagnifyEvent, Runtime, WheelEvent};

use super::chat_support::{TINY_PNG, snapshot, user};
use super::helpers::{click_key, element_keys, shell_runtime};

mod rotation_and_keys;

const DT: f64 = 1.0 / 60.0;

fn received_image_runtime(mime: &str, bytes: &[u8]) -> (Runtime<AppState>, String) {
    let mut snap = snapshot(1, 4, Some(5_000), Some(8_192));
    snap.users.push(user(2, "bob", 4));
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snap));
    let uri = emumble_mumble::encode_image_data_uri(mime, bytes).expect("data uri");
    state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
        actor_session: Some(2),
        target: ChatTarget {
            channels: vec![4],
            ..ChatTarget::default()
        },
        html: format!("<img src=\"{uri}\"/>"),
        spans: Vec::new(),
    }));
    let mut rt = shell_runtime(state);
    rt.frame(DT);
    (rt, uri)
}

fn find_el(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn child_text(rt: &Runtime<AppState>, key: &str) -> Option<String> {
    let elements = rt.elements();
    let parent_idx = elements
        .iter()
        .position(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"));
    elements
        .iter()
        .find(|el| el.parent == Some(parent_idx) && el.text.is_some())
        .and_then(|el| el.text.clone())
}

fn center_of(rt: &Runtime<AppState>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = find_el(rt, key).rect;
    (x + w * 0.5, y + h * 0.5)
}

fn settle(rt: &mut Runtime<AppState>) {
    rt.settle_all();
    rt.frame(0.0);
}

#[test]
fn clicking_received_chat_image_opens_viewer_and_closes_on_escape_and_button() {
    let (mut rt, uri) = received_image_runtime("image/png", TINY_PNG);
    assert!(rt.state.chat.image_viewer.is_none());
    assert!(!rt.state.has_modal_open());
    assert_eq!(find_el(&rt, "chat-image-0-0").role, "img");

    click_key(&mut rt, "chat-image-0-0");
    assert!(rt.state.has_modal_open());
    let viewer = rt
        .state
        .chat
        .image_viewer
        .as_ref()
        .expect("viewer should open");
    assert_eq!(viewer.src, uri);
    assert_eq!(viewer.sender.as_deref(), Some("bob"));
    assert_eq!(viewer.zoom_percent(), 100);
    assert_eq!(viewer.rotation_degrees(), 0);
    assert_eq!(find_el(&rt, "image-viewer-dialog").role, "dialog");
    assert_eq!(find_el(&rt, "image-viewer-image").role, "img");
    assert_eq!(
        find_el(&rt, "image-viewer-title").text.as_deref(),
        Some("Image from bob")
    );
    assert_eq!(
        child_text(&rt, "image-viewer-zoom-level").as_deref(),
        Some("100%")
    );
    assert_eq!(
        child_text(&rt, "image-viewer-rotation-angle").as_deref(),
        Some("0°")
    );

    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(DT);
    settle(&mut rt);
    assert!(rt.state.chat.image_viewer.is_none());
    assert!(!element_keys(&rt).contains("image-viewer-dialog"));

    click_key(&mut rt, "chat-image-0-0");
    assert!(rt.state.chat.image_viewer.is_some());
    click_key(&mut rt, "image-viewer-close");
    assert!(rt.state.chat.image_viewer.is_none());
}

#[test]
fn viewer_zoom_controls_wheel_pinch_double_click_and_pan_work() {
    let (mut rt, _) = received_image_runtime("image/png", TINY_PNG);
    click_key(&mut rt, "chat-image-0-0");
    settle(&mut rt);

    click_key(&mut rt, "image-viewer-zoom-in");
    click_key(&mut rt, "image-viewer-zoom-in");
    settle(&mut rt);
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        150
    );
    let pose = rt
        .presented_pose("image-viewer-image")
        .expect("viewer image pose");
    assert!(
        (pose.scale() - 1.5).abs() < 0.01,
        "expected pose scale ~1.5, got {}",
        pose.scale()
    );

    click_key(&mut rt, "image-viewer-zoom-out");
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        125
    );

    let (cx, cy) = center_of(&rt, "image-viewer-viewport");
    rt.wheel_event(WheelEvent::new(0.0, 40.0).ticks(Some(1.0)).at(cx, cy));
    rt.frame(DT);
    let zoomed_up = rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent();
    assert!(
        zoomed_up > 125,
        "expected wheel up to zoom in, got {zoomed_up}"
    );

    rt.wheel_event(WheelEvent::new(0.0, -40.0).ticks(Some(-1.0)).at(cx, cy));
    rt.frame(DT);
    let zoomed_down = rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent();
    assert!(
        zoomed_down < zoomed_up,
        "expected wheel down to zoom out, got {zoomed_down} (from {zoomed_up})"
    );

    rt.magnify_event(MagnifyEvent::new(0.5).at(cx, cy));
    rt.frame(DT);
    let pinched = rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent();
    assert!(
        pinched > zoomed_down,
        "expected magnify to zoom in, got {pinched} (from {zoomed_down})"
    );

    rt.pointer_down(cx, cy);
    rt.frame(DT);
    rt.pointer_move(cx + 60.0, cy + 30.0);
    rt.frame(DT);
    rt.pointer_up(cx + 60.0, cy + 30.0);
    rt.frame(DT);
    let pan = rt.state.chat.image_viewer.as_ref().unwrap().pan();
    assert!(
        pan[0] > 0.0 && pan[1] > 0.0,
        "expected pan drag offset > 0, got {pan:?}"
    );

    click_key(&mut rt, "image-viewer-zoom-level");
    let viewer = rt.state.chat.image_viewer.as_ref().unwrap();
    assert_eq!(viewer.zoom_percent(), 100);
    assert_eq!(viewer.pan(), [0.0, 0.0]);

    let (cx, cy) = center_of(&rt, "image-viewer-viewport");
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.05);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(DT);
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        200
    );

    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.05);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(DT);
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        100
    );
}
