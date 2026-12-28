use emumble_core::{MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser};

pub(super) const TINY_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0,
    5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

pub(super) const ANIMATED_GIF: &[u8] = &[
    71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 129, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 33,
    255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3, 1, 0, 0, 0, 33, 249, 4, 0, 10, 0, 0, 0,
    44, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 132, 81, 0, 33, 249, 4, 0, 10, 0, 0, 0, 44, 0, 0, 0, 0, 2,
    0, 2, 0, 0, 2, 2, 140, 83, 0, 59,
];

pub(super) fn user(session: u32, name: &str, channel_id: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: None,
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

pub(super) fn channel(id: u32, name: &str) -> MumbleChannel {
    MumbleChannel {
        id,
        parent_id: (id != 0).then_some(0),
        name: name.to_owned(),
        description_html: None,
        description_spans: Vec::new(),
        links: Vec::new(),
        temporary: false,
        position: 0,
        max_users: 0,
        is_enter_restricted: false,
        can_enter: true,
    }
}

pub(super) fn snapshot(
    own_session: u32,
    channel_id: u32,
    message_length: Option<u32>,
    image_message_length: Option<u32>,
) -> MumbleServerSnapshot {
    let mut channels = vec![channel(0, "Root")];
    if channel_id != 0 {
        channels.push(channel(channel_id, "Lobby"));
    }
    MumbleServerSnapshot {
        own_session,
        config: MumbleServerConfig {
            allow_html: true,
            message_length,
            image_message_length,
            ..MumbleServerConfig::default()
        },
        channels,
        users: vec![user(own_session, "alice", channel_id)],
        permissions: vec![(0, 0x3ff)],
    }
}
