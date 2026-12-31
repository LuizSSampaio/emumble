use std::f32::consts::{FRAC_PI_2, PI};

use emumble_app::state::{ImageViewerAction, UiAction};
use emumble_core::{AppEvent, ConnectionPhase};
use rune::{GesturePhase, Key, KeyEvent, Mods, RotateEvent};

use super::super::chat_support::{ANIMATED_GIF, TINY_PNG};
use super::super::helpers::click_key;
use super::{DT, center_of, received_image_runtime, settle};

#[test]
fn viewer_rotation_buttons_gestures_and_reset_update_presented_rotation() {
    let (mut rt, _) = received_image_runtime("image/png", TINY_PNG);
    click_key(&mut rt, "chat-image-0-0");
    settle(&mut rt);

    click_key(&mut rt, "image-viewer-rotate-right");
    settle(&mut rt);
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        90
    );
    let rot = rt
        .presented_pose("image-viewer-image")
        .expect("viewer pose")
        .rotation();
    assert!(
        (rot - FRAC_PI_2).abs() < 0.02,
        "expected rotation ~{FRAC_PI_2}, got {rot}"
    );

    click_key(&mut rt, "image-viewer-rotate-right");
    settle(&mut rt);
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        180
    );
    let rot = rt.presented_pose("image-viewer-image").unwrap().rotation();
    assert!(
        (rot - PI).abs() < 0.02,
        "expected rotation ~{PI}, got {rot}"
    );

    click_key(&mut rt, "image-viewer-rotate-left");
    settle(&mut rt);
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        90
    );

    let (cx, cy) = center_of(&rt, "image-viewer-viewport");
    rt.rotate_event(RotateEvent::new(50.0).phase(GesturePhase::Moved).at(cx, cy));
    rt.rotate_event(RotateEvent::new(0.0).phase(GesturePhase::Ended).at(cx, cy));
    rt.frame(DT);
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        0
    );

    click_key(&mut rt, "image-viewer-rotate-left");
    click_key(&mut rt, "image-viewer-zoom-in");
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        270
    );
    click_key(&mut rt, "image-viewer-reset");
    settle(&mut rt);
    let viewer = rt.state.chat.image_viewer.as_ref().unwrap();
    assert_eq!(viewer.zoom_percent(), 100);
    assert_eq!(viewer.rotation_degrees(), 0);
    assert_eq!(viewer.pan(), [0.0, 0.0]);
    let pose = rt.presented_pose("image-viewer-image").unwrap();
    assert!(pose.rotation().abs() < 0.02, "expected reset rotation ~0");
    assert!((pose.scale() - 1.0).abs() < 0.01, "expected reset scale ~1");
}

#[test]
fn viewer_keyboard_shortcuts_zoom_rotate_and_reset() {
    let (mut rt, _) = received_image_runtime("image/png", TINY_PNG);
    click_key(&mut rt, "chat-image-0-0");

    rt.key(KeyEvent::from(Key::Text("+".to_owned())));
    rt.frame(DT);
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        125
    );

    rt.key(KeyEvent::from(Key::Text("-".to_owned())));
    rt.frame(DT);
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        100
    );

    rt.key(KeyEvent::from(Key::Text("r".to_owned())));
    rt.frame(DT);
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        90
    );

    rt.key(KeyEvent {
        key: Key::Text("R".to_owned()),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(DT);
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        0
    );

    rt.key(KeyEvent::from(Key::Text("+".to_owned())));
    rt.key(KeyEvent::from(Key::Text("r".to_owned())));
    rt.frame(DT);
    rt.key(KeyEvent::from(Key::Text("0".to_owned())));
    rt.frame(DT);
    let viewer = rt.state.chat.image_viewer.as_ref().unwrap();
    assert_eq!(viewer.zoom_percent(), 100);
    assert_eq!(viewer.rotation_degrees(), 0);
}

#[test]
fn viewer_supports_received_animated_gifs_rejects_invalid_uris_and_clears_on_disconnect() {
    let (mut rt, uri) = received_image_runtime("image/gif", ANIMATED_GIF);
    click_key(&mut rt, "chat-image-0-0");
    assert_eq!(rt.state.chat.image_viewer.as_ref().unwrap().src, uri);

    click_key(&mut rt, "image-viewer-zoom-in");
    click_key(&mut rt, "image-viewer-rotate-right");
    let viewer = rt.state.chat.image_viewer.as_ref().unwrap();
    assert_eq!(viewer.zoom_percent(), 125);
    assert_eq!(viewer.rotation_degrees(), 90);

    let rejected = rt
        .state
        .dispatch(UiAction::ImageViewer(ImageViewerAction::Open {
            src: "https://evil.test/x.png".to_owned(),
            sender: Some("mallory".to_owned()),
            return_focus_key: "chat-image-0-0".to_owned(),
        }));
    assert!(!rejected);
    assert_eq!(rt.state.chat.image_viewer.as_ref().unwrap().src, uri);

    rt.state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected,
    ));
    rt.frame(DT);
    assert!(rt.state.chat.image_viewer.is_none());
}
