use emumble_core::events::{ChatTarget, VdoChannelSwitchPolicy};

use super::{announce_text, make_user, plain_sanitized_message, sample_snapshot};
use crate::discovery::coordinator::{ChannelStreamLifecycle, SubscribeResolution};
use crate::discovery::{LifecycleAction, LocalShareConfig};
use crate::protocol::sanitize::PasswordMode;
use crate::traits::VdoRoomId;

#[test]
fn local_channel_switch_policies_and_mumble_disconnect() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));

    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &announce_text("remote_10", &PasswordMode::Default, false),
    ));
    lc.mark_subscribed("remote_10", true);

    lc.start_local_share(LocalShareConfig {
        stream_id: "local_1".to_owned(),
        room_id: Some(VdoRoomId::new("room1").unwrap()),
        channel_id: 10,
        label: "Alice Screen".to_owned(),
        quality_summary: "1080p".to_owned(),
        has_audio: true,
        password_mode: PasswordMode::Default,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
    })
    .unwrap();

    let teardown_actions = lc.handle_user_updated(&make_user(1, "alice", 20));
    assert!(teardown_actions.contains(&LifecycleAction::UnsubscribeStream("remote_10".into())));
    assert!(teardown_actions.contains(&LifecycleAction::StopLocalShare {
        stream_id: "local_1".into()
    }));
    assert!(teardown_actions.iter().any(|a| matches!(
        a,
        LifecycleAction::SendChannelMessage { channel_id: 10, body } if body.contains("op=stop")
    )));
    assert!(lc.local_share().is_none());

    lc.start_local_share(LocalShareConfig {
        stream_id: "local_2".to_owned(),
        room_id: Some(VdoRoomId::new("room1").unwrap()),
        channel_id: 20,
        label: "Alice Screen 2".to_owned(),
        quality_summary: "1080p".to_owned(),
        has_audio: false,
        password_mode: PasswordMode::Default,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::ReAdvertise,
    })
    .unwrap();

    let readv_actions = lc.handle_user_updated(&make_user(1, "alice", 30));
    assert!(readv_actions.iter().any(|a| matches!(
        a,
        LifecycleAction::SendChannelMessage { channel_id: 20, body } if body.contains("op=stop")
    )));
    assert!(readv_actions.iter().any(|a| matches!(
        a,
        LifecycleAction::SendChannelMessage { channel_id: 30, body } if body.contains("op=start")
    )));
    assert_eq!(lc.local_share().unwrap().channel_id, 30);

    let disc_actions = lc.handle_mumble_disconnected();
    assert!(
        !disc_actions
            .iter()
            .any(|a| matches!(a, LifecycleAction::SendChannelMessage { .. }))
    );
    assert!(disc_actions.contains(&LifecycleAction::StopLocalShare {
        stream_id: "local_2".into()
    }));
    assert!(lc.active_channel_streams().is_empty());
}

#[test]
fn password_prompt_cache_and_failure_reset() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));

    let body = announce_text("pw_stream", &PasswordMode::Custom("secret42".into()), false);
    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &body,
    ));

    let (res, actions) = lc.request_subscribe("pw_stream", None, false).unwrap();
    assert_eq!(
        res,
        SubscribeResolution::PasswordRequired {
            stream_id: "pw_stream".into()
        }
    );
    assert_eq!(
        actions,
        vec![LifecycleAction::RequestPassword("pw_stream".into())]
    );

    let (res2, _) = lc
        .request_subscribe("pw_stream", Some("secret42"), false)
        .unwrap();
    assert_eq!(
        res2,
        SubscribeResolution::Ready {
            stream_id: "pw_stream".into(),
            room_id: Some(VdoRoomId::new("room1").unwrap()),
            password_mode: PasswordMode::Custom("secret42".into()),
        }
    );
    assert!(!format!("{lc:?}").contains("secret42"));
    lc.mark_subscribed("pw_stream", true);
    assert!(lc.get_stream("pw_stream").unwrap().unlocked);

    let fail_actions = lc.handle_password_failed("pw_stream");
    assert!(fail_actions.contains(&LifecycleAction::RequestPassword("pw_stream".into())));
    assert!(!lc.get_stream("pw_stream").unwrap().unlocked);
}

#[test]
fn request_subscribe_honors_discovered_password_mode_over_no_password_flag() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));
    let channel = ChatTarget {
        channels: vec![10],
        ..ChatTarget::default()
    };

    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        channel.clone(),
        &announce_text("default_stream", &PasswordMode::Default, false),
    ));
    let (res, _) = lc.request_subscribe("default_stream", None, true).unwrap();
    assert_eq!(
        res,
        SubscribeResolution::Ready {
            stream_id: "default_stream".into(),
            room_id: Some(VdoRoomId::new("room1").unwrap()),
            password_mode: PasswordMode::Default,
        },
        "no_password must not override a discovered Default-encrypted stream"
    );

    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        channel.clone(),
        &announce_text("disabled_stream", &PasswordMode::Disabled, false),
    ));
    let (res, _) = lc
        .request_subscribe("disabled_stream", None, false)
        .unwrap();
    assert_eq!(
        res,
        SubscribeResolution::Ready {
            stream_id: "disabled_stream".into(),
            room_id: Some(VdoRoomId::new("room1").unwrap()),
            password_mode: PasswordMode::Disabled,
        }
    );

    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        channel.clone(),
        &announce_text(
            "locked_stream",
            &PasswordMode::Custom("secret42".into()),
            false,
        ),
    ));
    let (res, actions) = lc.request_subscribe("locked_stream", None, true).unwrap();
    assert_eq!(
        res,
        SubscribeResolution::PasswordRequired {
            stream_id: "locked_stream".into(),
        },
        "no_password must not bypass the password prompt for a locked stream"
    );
    assert_eq!(
        actions,
        vec![LifecycleAction::RequestPassword("locked_stream".into())]
    );

    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        channel,
        &announce_text(
            "invite_pw_stream",
            &PasswordMode::Custom("secret42".into()),
            true,
        ),
    ));
    let (res, _) = lc
        .request_subscribe("invite_pw_stream", None, true)
        .unwrap();
    assert_eq!(
        res,
        SubscribeResolution::Ready {
            stream_id: "invite_pw_stream".into(),
            room_id: Some(VdoRoomId::new("room1").unwrap()),
            password_mode: PasswordMode::Custom("secret42".into()),
        },
        "an unlocked invite stream must keep its embedded password mode"
    );
}
