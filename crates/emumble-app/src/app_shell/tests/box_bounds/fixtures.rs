//! Shared populated state and layout-bound assertions for box-bounds tests.

use emumble_app::state::AppState;
use emumble_core::{
    AppEvent, ChatTarget, ConnectionPhase, MumbleChannel, MumbleServerConfig, MumbleServerSnapshot,
    MumbleUser, NoticeLevel, RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle,
    SanitizedTextMessage, VdoMetricsDto, VdoRoleDto, VdoSignalingStateDto, VdoStreamInfoDto,
    VdoStreamStateDto,
};
use rune::{Env, Runtime};

pub(super) const TOLERANCE: f32 = 0.75;

pub(super) fn runtime_sized(state: AppState, size: (f32, f32)) -> Runtime<AppState> {
    let spec = crate::shell_app_spec();
    rune::AppSpec::<AppState>::without_init("emumble", size, spec.view)
        .with_init(move || state)
        .in_window_popup_menus(true)
        .on_popup_menu(crate::app_shell::on_popup_menu_shell)
        .headless_runtime(size, Env::new(true, 1.0))
}

pub(super) fn render(rt: &mut Runtime<AppState>) {
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

pub(super) fn rich_state() -> AppState {
    let mut state = AppState {
        connection_phase: ConnectionPhase::Connected,
        vdo_signaling_state: VdoSignalingStateDto::Connected,
        ..AppState::default()
    };
    state.settings.ui.show_mumble_session_summary = true;
    state.settings.ui.show_audio_voice_panel = true;
    state.settings.ui.show_vdo_debug_panel = true;
    let channels: Vec<MumbleChannel> = (0..4)
        .map(|i| MumbleChannel {
            id: i,
            parent_id: if i == 0 { None } else { Some(0) },
            name: if i == 0 {
                "Lobby".to_owned()
            } else {
                format!("Very Long Channel Name Number {i} With Extra Words")
            },
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: i == 2,
            position: i as i32,
            max_users: 0,
            is_enter_restricted: i == 3,
            can_enter: true,
        })
        .collect();
    let users: Vec<MumbleUser> = (0..6)
        .map(|i| MumbleUser {
            session: i,
            user_id: Some(i),
            name: format!("user_with_a_very_long_name_{i}"),
            channel_id: i % 4,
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
        })
        .collect();
    state.apply_event(AppEvent::ServerSynced(MumbleServerSnapshot {
        own_session: 0,
        channels,
        users,
        config: MumbleServerConfig {
            allow_html: true,
            message_length: Some(500),
            ..MumbleServerConfig::default()
        },
        permissions: vec![(0, 0x3ff)],
    }));
    state.channel_tree.active_channel = Some(1);
    state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
        actor_session: Some(1),
        target: ChatTarget {
            channels: vec![0],
            ..ChatTarget::default()
        },
        html: "<p>Hello</p>".into(),
        spans: vec![RichTextBlock {
            kind: RichTextBlockKind::Paragraph,
            spans: vec![RichTextSpan {
                text: "This is a very long chat message with a supercalifragilisticexpialidocious_unbreakable_word_that_should_not_expand_the_box and more text to wrap across lines".into(),
                style: RichTextStyle::default(),
                link_href: None,
            }],
        }],
    }));
    for i in 0..2 {
        let sid = format!("stream_{i}");
        state.vdo_streams.insert(
            sid.clone(),
            VdoStreamInfoDto {
                stream_id: sid.clone(),
                room_id: "room".into(),
                label: format!("A long stream label {i}"),
                peer_id: Some("peer".into()),
                publisher_name: Some(format!("publisher_{i}_long_name")),
                role: if i == 0 {
                    VdoRoleDto::Publish
                } else {
                    VdoRoleDto::Subscribe
                },
                state: VdoStreamStateDto::Active,
                channel_id: Some(0),
                has_audio: true,
                password_protected: false,
                video_codec: None,
                width: Some(1920),
                height: Some(1080),
                generation: Some(1),
            },
        );
        state.vdo_metrics.insert(
            sid,
            VdoMetricsDto {
                rtt_ms: 123,
                bitrate_kbps: 4000,
                fps_centi: 6000,
                width: 1920,
                height: 1080,
                packet_loss_bp: 125,
                ice_state: "connected".into(),
            },
        );
    }
    state.push_notification(
        NoticeLevel::Warning,
        "A very long notification message that should wrap inside the panel and toast without escaping the box".to_owned(),
    );
    state
}

fn clipped_by_ancestor(els: &[rune::ElementInfo], mut parent: usize) -> bool {
    loop {
        let p = &els[parent];
        if p.scroll_axes[0] || p.scroll_axes[1] || p.clips {
            return true;
        }
        match p.parent {
            Some(next) => parent = next,
            None => return false,
        }
    }
}

pub(super) fn inside(child: [f32; 4], parent: [f32; 4]) -> bool {
    child[0] >= parent[0] - TOLERANCE
        && child[1] >= parent[1] - TOLERANCE
        && child[0] + child[2] <= parent[0] + parent[2] + TOLERANCE
        && child[1] + child[3] <= parent[1] + parent[3] + TOLERANCE
}

pub(super) fn assert_elements_respect_boxes(rt: &Runtime<AppState>, size: (f32, f32), label: &str) {
    let els = rt.elements();
    for (idx, el) in els.iter().enumerate() {
        if el.exiting {
            continue;
        }
        if !el.rect.iter().all(|v| v.is_finite()) {
            panic!(
                "[{label}] element {idx} {:?} has non-finite rect {:?}",
                el.key, el.rect
            );
        }
        if el.rect[2] <= 0.0 || el.rect[3] <= 0.0 {
            continue;
        }
        if el.visible[2] <= 0.0 || el.visible[3] <= 0.0 {
            continue;
        }
        if !inside(el.visible, [0.0, 0.0, size.0, size.1]) {
            panic!(
                "[{label}] element {idx} {:?} ({}) visible rect {:?} escapes window {size:?}",
                el.key, el.role, el.visible
            );
        }
        let Some(parent) = el.parent else {
            continue;
        };
        if clipped_by_ancestor(&els, parent) {
            continue;
        }
        if !inside(el.rect, els[parent].rect) {
            panic!(
                "[{label}] element {idx} {:?} ({}) rect {:?} escapes parent {parent} {:?} ({}) rect {:?}",
                el.key, el.role, el.rect, els[parent].key, els[parent].role, els[parent].rect
            );
        }
    }
}
