use emumble_core::events::{ChatTarget, MumbleServerConfig};

use super::{announce_text, make_user, plain_sanitized_message, sample_snapshot};
use crate::discovery::LifecycleAction;
use crate::discovery::coordinator::ChannelStreamLifecycle;
use crate::discovery::markup::format_stop_announcement;
use crate::protocol::sanitize::PasswordMode;

#[test]
fn channel_scoping_and_spoofed_stop_rejection() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));

    let body = announce_text("bob_stream", &PasswordMode::Default, false);

    // Private message (empty channels & trees) must be ignored
    let private_msg = plain_sanitized_message(
        Some(2),
        ChatTarget {
            sessions: vec![1],
            channels: Vec::new(),
            trees: Vec::new(),
        },
        &body,
    );
    assert!(lc.handle_text_message(&private_msg).is_empty());
    assert!(lc.streams_for_channel(10).is_empty());

    // Tree message (empty channels, non-empty trees) resolves to sender's channel (10)
    let tree_msg = plain_sanitized_message(
        Some(2),
        ChatTarget {
            trees: vec![0],
            ..ChatTarget::default()
        },
        &body,
    );
    let actions = lc.handle_text_message(&tree_msg);
    assert_eq!(
        actions,
        vec![LifecycleAction::EmitDiscoveredChannels(vec![10])]
    );
    assert_eq!(lc.active_channel_streams().len(), 1);
    assert_eq!(lc.active_channel_streams()[0].publisher_session, Some(2));

    lc.mark_subscribed("bob_stream", true);

    // Spoofed stop from Eve (session 3) must be ignored
    let stop_body = format_stop_announcement(
        "bob_stream",
        Some("room1"),
        "Bob Share",
        &MumbleServerConfig::default(),
    )
    .unwrap();
    let spoofed_stop = plain_sanitized_message(
        Some(3),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &stop_body,
    );
    assert!(lc.handle_text_message(&spoofed_stop).is_empty());
    assert_eq!(lc.streams_for_channel(10).len(), 1);

    // Authorized stop from Bob (session 2) removes stream and unsubscribes
    let real_stop = plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &stop_body,
    );
    let stop_actions = lc.handle_text_message(&real_stop);
    assert_eq!(
        stop_actions,
        vec![
            LifecycleAction::UnsubscribeStream("bob_stream".to_owned()),
            LifecycleAction::EmitDiscoveredChannels(vec![10]),
        ]
    );
    assert!(lc.streams_for_channel(10).is_empty());
}

#[test]
fn pruning_on_user_remove_move_and_peer_close() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));

    let msg = plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &announce_text("s_bob", &PasswordMode::Default, false),
    );
    lc.handle_text_message(&msg);
    lc.mark_subscribed("s_bob", true);

    // Sharer moved to channel 20 -> prunes stream and unsubscribes
    let move_actions = lc.handle_user_updated(&make_user(2, "bob", 20));
    assert_eq!(
        move_actions,
        vec![
            LifecycleAction::UnsubscribeStream("s_bob".to_owned()),
            LifecycleAction::EmitDiscoveredChannels(vec![10]),
        ]
    );
    assert!(lc.streams_for_channel(10).is_empty());

    // Re-announce in channel 20, then remove user -> prunes stream
    let msg2 = plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![20],
            ..ChatTarget::default()
        },
        &announce_text("s_bob2", &PasswordMode::Default, false),
    );
    lc.handle_text_message(&msg2);
    lc.mark_subscribed("s_bob2", true);
    let remove_actions = lc.handle_user_removed(2);
    assert_eq!(
        remove_actions,
        vec![
            LifecycleAction::UnsubscribeStream("s_bob2".to_owned()),
            LifecycleAction::EmitDiscoveredChannels(vec![20]),
        ]
    );

    // WebRTC peer close prunes remote stream
    let msg3 = plain_sanitized_message(
        Some(3),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &announce_text("s_eve", &PasswordMode::Default, false),
    );
    lc.handle_text_message(&msg3);
    lc.mark_subscribed("s_eve", true);
    assert_eq!(
        lc.handle_peer_closed("s_eve"),
        vec![
            LifecycleAction::UnsubscribeStream("s_eve".to_owned()),
            LifecycleAction::EmitDiscoveredChannels(vec![10]),
        ]
    );
}
