use std::sync::Arc;

use emumble_app::services::Phase1Services;
use emumble_app::services::vdo_media_bridge::build_encoder_config;
use emumble_app::state::{self, AppState};
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::events::{VdoChannelSwitchPolicy, VdoPublishStartDto};
use emumble_core::{EmumbleError, NoopUiWaker};
use emumble_media::{VideoCodecKind, VideoEncoderBackend};
use emumble_vdo::{VdoRoomId, VdoSignalingConfig, VdoSignalingState};

#[test]
fn phase1_services_remains_on_stub_vdo_coordinator() {
    let phase1 = Phase1Services::with_waker(Arc::new(NoopUiWaker));
    assert_eq!(
        phase1.vdo.signaling_state(),
        VdoSignalingState::Disconnected
    );
    assert!(phase1.vdo.active_streams().is_empty());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build runtime");
    let err = rt
        .block_on(phase1.vdo.join_room(
            VdoSignalingConfig::default(),
            VdoRoomId::new("room1").unwrap(),
        ))
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
}

#[test]
fn vdo_encoder_config_mapping_and_validation() {
    let cfg = build_encoder_config(
        VideoCodecKind::H264,
        VideoEncoderBackend::Software,
        &VdoPreset::Custom { bitrate_kbps: 1500 },
        Some(9999),
        1281,
        721,
    )
    .expect("custom preset ignores non-custom override");
    assert_eq!(cfg.width, 1280);
    assert_eq!(cfg.height, 720);
    assert_eq!(cfg.bitrate_kbps, 1500);

    let cfg2 = build_encoder_config(
        VideoCodecKind::Vp8,
        VideoEncoderBackend::Auto,
        &VdoPreset::P720_30,
        Some(3200),
        1920,
        1080,
    )
    .expect("non-custom preset applies custom_bitrate_kbps override");
    assert_eq!(cfg2.bitrate_kbps, 3200);

    let invalid_dto = VdoPublishStartDto {
        source_id: "display-0".to_owned(),
        label: "Bad".to_owned(),
        channel_id: Some(10),
        preset: VdoPreset::P720_30,
        encoder: VdoEncoderPreference::Auto,
        codec: None,
        include_system_audio: false,
        password: Some("secret".to_owned()),
        no_password: true,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
    };
    assert!(invalid_dto.validate().is_err());

    let baseline = AppState::default();
    let _ = state::render(&baseline);
}
