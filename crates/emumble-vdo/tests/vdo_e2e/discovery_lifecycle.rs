use std::time::Duration;

use emumble_core::events::{
    ChatTarget, MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser, RichTextBlock,
    RichTextBlockKind, RichTextSpan, RichTextStyle, SanitizedTextMessage, VdoChannelSwitchPolicy,
};
use emumble_vdo::discovery::coordinator::SubscribeResolution;
use emumble_vdo::protocol::sanitize::PasswordMode;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{
    ChannelStreamLifecycle, LifecycleAction, LiveVdoCoordinator, LocalShareConfig, VdoCoordinator,
    VdoCoordinatorEvent, VdoPublishRequest, VdoRoomId, VdoSubscribeRequest, VdoVideoCodec,
};

use crate::helpers::{
    RecordingVideoSink, local_config, push_sample_burst, room, wait_stream_active,
    wait_video_frames,
};

fn make_user(session: u32, name: &str, channel_id: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: Some(session),
        name: name.to_owned(),
        channel_id,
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
    }
}

fn snapshot(own_session: u32, channel_id: u32, allow_html: bool) -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session,
        channels: vec![
            MumbleChannel {
                id: 10,
                parent_id: Some(0),
                name: "Gaming".to_owned(),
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
                id: 20,
                parent_id: Some(0),
                name: "AFK".to_owned(),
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
        users: vec![make_user(1, "alice", channel_id), make_user(2, "bob", 10)],
        config: MumbleServerConfig {
            allow_html,
            message_length: Some(5000),
            ..MumbleServerConfig::default()
        },
        permissions: Vec::new(),
    }
}

/// Simulates Murmur `HTMLFilter::filter` when `allow_html == false` (strips tags, simplifies whitespace).
fn simulate_murmur_plain_filter(raw: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
async fn channel_discovery_murmur_sanitization_and_channel_switch_teardown() {
    let server = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let bob_coord = LiveVdoCoordinator::new();
    let alice_coord = LiveVdoCoordinator::new();
    let alice_video = RecordingVideoSink::new();
    alice_coord.set_video_sink(Some(alice_video.clone()));
    let mut alice_events = alice_coord.subscribe_events();

    let mut bob_lc = ChannelStreamLifecycle::new();
    bob_lc.apply_snapshot(&snapshot(2, 10, false));
    let mut alice_lc = ChannelStreamLifecycle::new();
    alice_lc.apply_snapshot(&snapshot(1, 10, false));

    let pw_mode = PasswordMode::Custom("chan_secret".to_owned());
    let bob_actions = bob_lc
        .start_local_share(LocalShareConfig {
            stream_id: "bob_share".to_owned(),
            room_id: Some(room("chan10")),
            channel_id: 10,
            label: "Bob Gaming".to_owned(),
            quality_summary: "720p30".to_owned(),
            has_audio: false,
            password_mode: pw_mode.clone(),
            include_password_in_invite: false,
            channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
        })
        .unwrap();

    let body = bob_actions
        .iter()
        .find_map(|a| match a {
            LifecycleAction::SendChannelMessage {
                channel_id: 10,
                body,
            } => Some(body.clone()),
            _ => None,
        })
        .expect("start announcement");
    let sanitized_body = simulate_murmur_plain_filter(&body);

    let msg = SanitizedTextMessage {
        actor_session: Some(2),
        target: ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        html: sanitized_body.replace('&', "&amp;"),
        spans: vec![RichTextBlock {
            kind: RichTextBlockKind::Paragraph,
            spans: vec![RichTextSpan {
                text: sanitized_body,
                style: RichTextStyle::default(),
                link_href: None,
            }],
        }],
    };
    alice_lc.handle_text_message(&msg);
    assert_eq!(alice_lc.active_channel_streams().len(), 1);
    assert!(alice_lc.active_channel_streams()[0].password_protected);

    let (res, _) = alice_lc
        .request_subscribe("bob_share", Some("chan_secret"), false)
        .unwrap();
    let (sid, rid, resolved_pw) = match res {
        SubscribeResolution::Ready {
            stream_id,
            room_id,
            password_mode,
        } => (stream_id, room_id.unwrap(), password_mode),
        other => panic!("expected Ready, got {other:?}"),
    };

    bob_coord
        .join_room(
            local_config(server.url()),
            VdoRoomId::new("chan10").unwrap(),
        )
        .await
        .unwrap();
    alice_coord
        .join_room(local_config(server.url()), rid.clone())
        .await
        .unwrap();

    bob_coord
        .start_publish_with_options(
            VdoPublishRequest {
                room_id: rid.clone(),
                stream_id: sid.clone(),
                label: "Bob Gaming".to_owned(),
                channel_id: Some(10),
                has_audio: false,
                password: Some("chan_secret".to_owned()),
                preferred_codec: Some(VdoVideoCodec::H264),
            },
            pw_mode,
        )
        .await
        .unwrap();
    alice_coord
        .subscribe_with_options(
            VdoSubscribeRequest {
                room_id: rid,
                stream_id: sid.clone(),
                password: Some("chan_secret".to_owned()),
            },
            resolved_pw,
        )
        .await
        .unwrap();

    wait_stream_active(&mut alice_events, &sid).await;
    alice_lc.mark_subscribed(&sid, true);
    push_sample_burst(&bob_coord, VdoVideoCodec::H264, 8, false).await;
    wait_video_frames(&alice_video, &sid, 3).await;

    // Bob switches channels -> TearDown stops local share -> Alice receives PeerClosed -> lifecycle prunes stream
    let switch_actions = bob_lc.handle_user_updated(&make_user(2, "bob", 20));
    assert!(switch_actions.contains(&LifecycleAction::StopLocalShare {
        stream_id: sid.clone()
    }));
    bob_coord.stop_publish(sid.clone()).await.unwrap();

    let closed_sid = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(VdoCoordinatorEvent::PeerClosed { stream_id, .. }) = alice_events.recv().await
            {
                return stream_id;
            }
        }
    })
    .await
    .expect("Alice should observe PeerClosed");
    assert_eq!(closed_sid, sid);

    let prune_actions = alice_lc.handle_peer_closed(&closed_sid);
    assert!(prune_actions.contains(&LifecycleAction::UnsubscribeStream(sid)));
    assert!(alice_lc.active_channel_streams().is_empty());

    alice_coord.disconnect().await.unwrap();
    bob_coord.disconnect().await.unwrap();
    server.shutdown().await;
}
