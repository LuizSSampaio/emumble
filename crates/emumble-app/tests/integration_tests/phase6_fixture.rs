use emumble_core::{MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser};

pub(crate) fn sample_snapshot() -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session: 1,
        config: MumbleServerConfig {
            message_length: Some(20),
            ..Default::default()
        },
        channels: vec![
            MumbleChannel {
                id: 0,
                parent_id: None,
                name: "Root".to_owned(),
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
                id: 4,
                parent_id: Some(0),
                name: "Gaming".to_owned(),
                description_html: Some("Board games".to_owned()),
                description_spans: Vec::new(),
                links: Vec::new(),
                temporary: true,
                position: 1,
                max_users: 8,
                is_enter_restricted: false,
                can_enter: true,
            },
        ],
        users: vec![
            MumbleUser {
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
                cert_hash: Some("aabbccdd".to_owned()),
            },
            MumbleUser {
                session: 2,
                user_id: None,
                name: "bob".to_owned(),
                channel_id: 4,
                self_mute: false,
                self_deaf: true,
                mute: false,
                deaf: false,
                suppress: false,
                priority_speaker: false,
                recording: false,
                comment_html: None,
                comment_spans: Vec::new(),
                cert_hash: None,
            },
        ],
        permissions: vec![(
            0,
            emumble_core::permissions::MUTE_DEAFEN
                | emumble_core::permissions::MOVE
                | emumble_core::permissions::KICK
                | emumble_core::permissions::BAN
                | emumble_core::permissions::REGISTER
                | emumble_core::permissions::MAKE_CHANNEL,
        )],
    }
}
