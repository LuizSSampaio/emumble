use std::sync::Arc;

use emumble_app::state::{
    self, AppState, ChatTab, ContextTarget, SettingsTab, StageLayout, UiAction,
};
use emumble_app::tray::{MENU_QUIT, TrayStatus, action_for_menu_id, tray_icon, tray_menu};
use emumble_core::config::UiTheme;
use emumble_core::{
    AppEvent, BackendCommand, ChatTarget, ConnectionPhase, RichTextBlock, RichTextBlockKind,
    RichTextSpan, RichTextStyle, SanitizedTextMessage, ServerEndpointKey, VdoChannelStreamDto,
    VdoMetricsDto, VdoRoleDto, VdoStreamInfoDto, VdoStreamStateDto, VdoVideoCodecDto,
};
use emumble_media::DecodedVideoFrame;

use crate::phase6_fixture::sample_snapshot;

#[test]
fn phase6_state_actions_render_tray_and_frames() {
    let mut ui = AppState {
        backend_ready: true,
        connection_phase: ConnectionPhase::Connected,
        ..AppState::default()
    };
    assert!(ui.apply_event(AppEvent::ServerSynced(sample_snapshot())));
    assert!(ui.apply_event(AppEvent::VdoSignalingStateChanged(
        emumble_core::VdoSignalingStateDto::Connected,
    )));
    assert!(ui.apply_event(AppEvent::VdoDiscoveredStreamsUpdated {
        channel_id: 4,
        streams: vec![VdoChannelStreamDto {
            stream_id: "stream_1".to_owned(),
            channel_id: 4,
            publisher_session: Some(2),
            publisher_name: Some("bob".to_owned()),
            label: "Desktop".to_owned(),
            quality_summary: "1080p60".to_owned(),
            has_audio: true,
            password_protected: true,
            unlocked: false,
            subscribed: false,
            local_owned: false,
            invite_url: "https://vdo.ninja/?view=abc".to_owned(),
            audio_gain_millis: 1_000,
            audio_muted: false,
        }],
    }));
    assert!(ui.apply_event(AppEvent::VdoStreamUpdated(VdoStreamInfoDto {
        stream_id: "stream_1".to_owned(),
        room_id: "room".to_owned(),
        label: "Desktop".to_owned(),
        peer_id: Some("peer".to_owned()),
        publisher_name: Some("bob".to_owned()),
        role: VdoRoleDto::Subscribe,
        state: VdoStreamStateDto::Active,
        channel_id: Some(4),
        has_audio: true,
        password_protected: true,
        video_codec: Some(VdoVideoCodecDto::H264),
        width: Some(1920),
        height: Some(1080),
        generation: None,
    })));
    assert!(ui.apply_event(AppEvent::VdoStreamMetricsUpdated {
        stream_id: "stream_1".to_owned(),
        metrics: VdoMetricsDto {
            rtt_ms: 25,
            bitrate_kbps: 4_000,
            fps_centi: 6_000,
            width: 1920,
            height: 1080,
            packet_loss_bp: 0,
            ice_state: "connected".to_owned(),
        },
    }));

    // Channel tree, context menus, and local volume/mute commands.
    ui.dispatch(UiAction::SetChannelExpanded {
        channel_id: 4,
        expanded: true,
    });
    ui.dispatch(UiAction::OpenContextMenu(ContextTarget::User(2)));
    ui.dispatch(UiAction::SetLocalUserVolume {
        session: 2,
        gain_millis: 1_500,
    });
    ui.dispatch(UiAction::ToggleLocalUserMuted(2));
    let cmds = ui.take_pending_commands();
    assert!(cmds.iter().any(|c| matches!(
        c,
        BackendCommand::SetParticipantGainMillis {
            gain_millis: 1_500,
            ..
        }
    )));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, BackendCommand::SetParticipantMuted { muted: true, .. }))
    );

    // Chat composer max-length enforcement, chat history, and unread tabs.
    ui.dispatch(UiAction::SwitchChatTab(ChatTab::Channel(4)));
    assert!(
        ui.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..Default::default()
            },
            html: "<p>hello</p>".to_owned(),
            spans: vec![RichTextBlock {
                kind: RichTextBlockKind::Paragraph,
                spans: vec![RichTextSpan {
                    text: "hello".to_owned(),
                    style: RichTextStyle::default(),
                    link_href: None,
                }],
            }],
        }))
    );
    ui.dispatch(UiAction::SetComposer("x".repeat(25)));
    assert!(!ui.dispatch(UiAction::SendChat));
    ui.dispatch(UiAction::SetComposer("hi there".to_owned()));
    assert!(ui.dispatch(UiAction::SendChat));
    assert!(
        ui.take_pending_commands()
            .iter()
            .any(|c| matches!(c, BackendCommand::SendTextMessage { .. }))
    );
    assert!(ui.dispatch(UiAction::SetComposer("draft".to_owned())));
    assert!(ui.dispatch(UiAction::SendChat));
    assert_eq!(ui.chat.recall_previous(), Some("draft".to_owned()));

    // Stream cards, stage layout, controls, and copy link effect.
    ui.dispatch(UiAction::WatchStream {
        stream_id: "stream_1".to_owned(),
        password: Some("pw".to_owned()),
    });
    ui.dispatch(UiAction::CopyStreamLink("stream_1".to_owned()));
    ui.dispatch(UiAction::SetStageLayout(StageLayout::Focus));
    ui.dispatch(UiAction::SetStreamGain {
        stream_id: "stream_1".to_owned(),
        gain_millis: 500,
    });
    ui.dispatch(UiAction::SetStreamMuted {
        stream_id: "stream_1".to_owned(),
        muted: true,
    });
    ui.dispatch(UiAction::ToggleStreamStats("stream_1".to_owned()));
    let cmds = ui.take_pending_commands();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, BackendCommand::SubscribeVdoStream(_)))
    );
    assert!(cmds.iter().any(|c| matches!(
        c,
        BackendCommand::SetVdoStreamGainMillis {
            gain_millis: 500,
            ..
        }
    )));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, BackendCommand::SetVdoStreamMuted { muted: true, .. }))
    );
    let effects = ui.take_pending_effects();
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, state::UiEffect::CopyText(url) if url.contains("vdo.ninja")))
    );

    // Share picker selection + start command.
    ui.dispatch(UiAction::OpenSharePicker);
    assert!(
        ui.take_pending_commands()
            .iter()
            .any(|c| matches!(c, BackendCommand::RefreshCaptureSources))
    );
    ui.dispatch(UiAction::SelectShareSource("monitor-1".to_owned()));
    ui.dispatch(UiAction::ToggleShareSystemAudio);
    ui.dispatch(UiAction::SetSharePassword("secret".to_owned()));
    assert!(ui.dispatch(UiAction::StartSharing));
    let cmds = ui.take_pending_commands();
    assert!(cmds.iter().any(|c| matches!(c, BackendCommand::StartScreenShare(dto) if dto.include_system_audio && dto.password.is_some())));

    // Settings draft and save.
    ui.dispatch(UiAction::OpenSettings);
    ui.dispatch(UiAction::SelectSettingsTab(SettingsTab::ScreenShare));
    let mut draft = ui.settings_panel.draft.clone();
    draft.ui.theme = UiTheme::Light;
    draft.ui.minimize_to_tray_on_close = true;
    draft.audio.ptt_shortcut = Some("ctrl+shift+t".to_owned());
    ui.dispatch(UiAction::UpdateSettingsDraft(Box::new(draft.clone())));
    assert!(ui.dispatch(UiAction::SaveSettings));
    assert_eq!(ui.settings, draft);
    assert!(
        ui.take_pending_commands()
            .iter()
            .any(|c| matches!(c, BackendCommand::ApplySettings(_)))
    );

    // TOFU actions queue decisions.
    let endpoint = ServerEndpointKey::new("voice.example.org", 64738).expect("endpoint");
    ui.apply_event(AppEvent::TofuChallenge {
        endpoint: endpoint.clone(),
        cert: emumble_core::TrustedServerCertSummary {
            sha256_hex: "deadbeef".to_owned(),
            sha1_hex: None,
            subject: None,
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
        previous_sha256: Some("0011".to_owned()),
    });
    assert!(ui.dispatch(UiAction::AcceptTofu { remember: true }));
    assert!(ui.take_pending_commands().iter().any(|c| matches!(
        c,
        BackendCommand::TofuDecision {
            remember: true,
            accept: true,
            ..
        }
    )));

    // Tray state/menu/icon.
    ui.dispatch(UiAction::SetSelfDeaf(true));
    assert_eq!(ui.tray_status(), TrayStatus::Deafened);
    assert!(
        ui.take_pending_commands()
            .iter()
            .any(|c| matches!(c, BackendCommand::SetSelfDeaf(true)))
    );
    assert!(
        tray_menu(&ui)
            .iter()
            .any(|item| matches!(item, rune::TrayItem::Action { id, .. } if id == MENU_QUIT))
    );
    assert_eq!(action_for_menu_id(MENU_QUIT), Some(UiAction::Quit));
    assert_eq!(tray_icon(TrayStatus::Sharing).bitmap_count(), 1);

    // Render both plain and with live frames.
    let _ = state::render(&ui);
    let store = emumble_app::services::VdoDecodedFrameStore::new();
    let frame1 = DecodedVideoFrame::new(2, 2, Arc::from(vec![1u8; 16]), 1).expect("frame1");
    store.insert("stream_1".to_owned(), frame1);
    let mut presenter = state::VideoFramePresenter::new();
    assert!(presenter.sync_from_store(&store));
    assert!(!presenter.sync_from_store(&store));
    let frame2 = DecodedVideoFrame::new(2, 2, Arc::from(vec![2u8; 16]), 2).expect("frame2");
    store.insert("stream_1".to_owned(), frame2);
    assert!(presenter.sync_from_store(&store));
    assert_eq!(presenter.len(), 1);
    let _ = state::render_with_frames(&ui, Some(&presenter));
}
