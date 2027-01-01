use super::*;
use crate::config::{VdoEncoderPreference, VdoPreset};
use crate::error::EmumbleError;

fn assert_eq_serde_bounds<T>()
where
    T: Clone + Eq + serde::Serialize + for<'de> serde::Deserialize<'de>,
{
}

#[test]
fn vdo_dto_types_implement_eq_and_serde() {
    assert_eq_serde_bounds::<VdoSignalingStateDto>();
    assert_eq_serde_bounds::<VdoStreamStateDto>();
    assert_eq_serde_bounds::<VdoRoleDto>();
    assert_eq_serde_bounds::<VdoVideoCodecDto>();
    assert_eq_serde_bounds::<VdoMetricsDto>();
    assert_eq_serde_bounds::<VdoStreamInfoDto>();
    assert_eq_serde_bounds::<VdoChannelStreamDto>();
    assert_eq_serde_bounds::<VdoChannelSwitchPolicy>();
    assert_eq_serde_bounds::<VdoPublishStartDto>();
    assert_eq_serde_bounds::<VdoSubscribeArgsDto>();
}

#[test]
fn vdo_dtos_redact_passwords_in_debug() {
    let publish = VdoPublishStartDto {
        source_id: "screen-0".to_owned(),
        label: "Desktop".to_owned(),
        channel_id: Some(4),
        preset: VdoPreset::P1080_60,
        encoder: VdoEncoderPreference::Auto,
        codec: Some(VdoVideoCodecDto::H264),
        include_system_audio: true,
        password: Some("super-secret-publish-pw".to_owned()),
        no_password: false,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
    };

    let publish_dbg = format!("{publish:?}");
    assert!(!publish_dbg.contains("super-secret-publish-pw"));
    assert!(publish_dbg.contains("[REDACTED]"));

    let cmd_publish_dbg = format!("{:?}", BackendCommand::StartScreenShare(publish.clone()));
    assert!(!cmd_publish_dbg.contains("super-secret-publish-pw"));
    assert!(cmd_publish_dbg.contains("[REDACTED]"));

    let publish_no_pw = VdoPublishStartDto {
        password: None,
        no_password: true,
        ..publish
    };
    let no_pw_dbg = format!("{publish_no_pw:?}");
    assert!(!no_pw_dbg.contains("[REDACTED]"));
    assert!(no_pw_dbg.contains("None"));

    let subscribe = VdoSubscribeArgsDto {
        stream_id: "stream_abc".to_owned(),
        channel_id: Some(4),
        password: Some("super-secret-subscribe-pw".to_owned()),
        no_password: false,
        watch_gen: None,
    };
    let sub_dbg = format!("{subscribe:?}");
    assert!(!sub_dbg.contains("super-secret-subscribe-pw"));
    assert!(sub_dbg.contains("[REDACTED]"));

    let cmd_sub_dbg = format!(
        "{:?}",
        BackendCommand::SubscribeVdoStream(subscribe.clone())
    );
    assert!(!cmd_sub_dbg.contains("super-secret-subscribe-pw"));
    assert!(cmd_sub_dbg.contains("[REDACTED]"));

    let subscribe_no_pw = VdoSubscribeArgsDto {
        password: None,
        no_password: true,
        ..subscribe
    };
    let sub_no_pw_dbg = format!("{subscribe_no_pw:?}");
    assert!(!sub_no_pw_dbg.contains("[REDACTED]"));
    assert!(sub_no_pw_dbg.contains("None"));
}

#[test]
fn vdo_dtos_validate_no_password_vs_password_conflict() {
    let mut publish = VdoPublishStartDto {
        source_id: "display-1".to_owned(),
        label: "Demo".to_owned(),
        channel_id: None,
        preset: VdoPreset::P720_30,
        encoder: VdoEncoderPreference::Software,
        codec: None,
        include_system_audio: false,
        password: None,
        no_password: false,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::default(),
    };
    assert!(publish.validate().is_ok());

    publish.no_password = true;
    assert!(publish.validate().is_ok());

    publish.password = Some("conflict-pw".to_owned());
    assert!(matches!(
        publish.validate(),
        Err(EmumbleError::Validation(_))
    ));

    publish.no_password = false;
    assert!(publish.validate().is_ok());

    publish.preset = VdoPreset::Custom { bitrate_kbps: 10 };
    assert!(matches!(
        publish.validate(),
        Err(EmumbleError::Validation(_))
    ));

    let mut subscribe = VdoSubscribeArgsDto {
        stream_id: "stream_1".to_owned(),
        channel_id: Some(2),
        password: None,
        no_password: true,
        watch_gen: None,
    };
    assert!(subscribe.validate().is_ok());

    subscribe.password = Some("conflict-pw".to_owned());
    assert!(matches!(
        subscribe.validate(),
        Err(EmumbleError::Validation(_))
    ));

    subscribe.no_password = false;
    assert!(subscribe.validate().is_ok());
}

#[test]
fn vdo_defaults_and_commands_events_roundtrip_serde() {
    assert_eq!(
        VdoSignalingStateDto::default(),
        VdoSignalingStateDto::Disconnected
    );
    assert_eq!(VdoStreamStateDto::default(), VdoStreamStateDto::Announced);
    assert_eq!(
        VdoChannelSwitchPolicy::default(),
        VdoChannelSwitchPolicy::TearDown
    );

    let legacy_sub_json = r#"{"stream_id":"s1","channel_id":null,"password":null}"#;
    let decoded_sub: VdoSubscribeArgsDto =
        serde_json::from_str(legacy_sub_json).expect("deserialize legacy subscribe dto");
    assert!(!decoded_sub.no_password);

    let cmds = [
        BackendCommand::StartScreenShare(VdoPublishStartDto {
            source_id: "win-1".to_owned(),
            label: "Game".to_owned(),
            channel_id: Some(1),
            preset: VdoPreset::Custom { bitrate_kbps: 4500 },
            encoder: VdoEncoderPreference::Nvenc,
            codec: Some(VdoVideoCodecDto::Av1),
            include_system_audio: true,
            password: Some("room-pw".to_owned()),
            no_password: false,
            include_password_in_invite: true,
            channel_switch_policy: VdoChannelSwitchPolicy::ReAdvertise,
        }),
        BackendCommand::StopScreenShare,
        BackendCommand::SetLocalSharePreviewPaused(true),
        BackendCommand::SubscribeVdoStream(VdoSubscribeArgsDto {
            stream_id: "stream_xyz".to_owned(),
            channel_id: Some(1),
            password: None,
            no_password: true,
            watch_gen: None,
        }),
        BackendCommand::UnsubscribeVdoStream {
            stream_id: "stream_xyz".to_owned(),
        },
        BackendCommand::SetVdoStreamGainMillis {
            stream_id: "stream_xyz".to_owned(),
            gain_millis: 1_250,
        },
        BackendCommand::SetVdoStreamMuted {
            stream_id: "stream_xyz".to_owned(),
            muted: true,
        },
    ];

    for cmd in cmds {
        let dbg = format!("{cmd:?}");
        assert!(!dbg.is_empty());
        let json = serde_json::to_string(&cmd).expect("serialize vdo cmd");
        let back: BackendCommand = serde_json::from_str(&json).expect("deserialize vdo cmd");
        assert_eq!(back, cmd);
    }

    let events = [
        AppEvent::VdoSignalingStateChanged(VdoSignalingStateDto::Connected),
        AppEvent::VdoDiscoveredStreamsUpdated {
            channel_id: 7,
            streams: vec![VdoChannelStreamDto {
                stream_id: "stream_xyz".to_owned(),
                channel_id: 7,
                publisher_session: Some(42),
                publisher_name: Some("alice".to_owned()),
                label: "Code Review".to_owned(),
                quality_summary: "1080p60".to_owned(),
                has_audio: true,
                password_protected: true,
                unlocked: false,
                subscribed: false,
                local_owned: false,
                invite_url: "https://vdo.ninja/?view=stream_xyz".to_owned(),
                audio_gain_millis: 1_000,
                audio_muted: false,
            }],
        },
        AppEvent::VdoStreamUpdated(VdoStreamInfoDto {
            stream_id: "stream_xyz".to_owned(),
            room_id: "room_1".to_owned(),
            label: "Code Review".to_owned(),
            peer_id: Some("peer-7".to_owned()),
            publisher_name: Some("alice".to_owned()),
            role: VdoRoleDto::Subscribe,
            state: VdoStreamStateDto::Active,
            channel_id: Some(7),
            has_audio: true,
            password_protected: false,
            video_codec: Some(VdoVideoCodecDto::Vp9),
            width: Some(1920),
            height: Some(1080),
            generation: None,
        }),
        AppEvent::VdoStreamMetricsUpdated {
            stream_id: "stream_xyz".to_owned(),
            metrics: VdoMetricsDto {
                rtt_ms: 18,
                bitrate_kbps: 4200,
                fps_centi: 6000,
                width: 1920,
                height: 1080,
                packet_loss_bp: 12,
                ice_state: "connected".to_owned(),
            },
        },
        AppEvent::VdoStreamFrameAvailable {
            stream_id: "stream_xyz".to_owned(),
            width: 1920,
            height: 1080,
            pts_us: 123_456,
        },
        AppEvent::VdoPasswordRequired {
            stream_id: "stream_xyz".to_owned(),
        },
        AppEvent::CaptureSourcesUpdated {
            sources: Vec::new(),
            has_native_display_selector: true,
        },
    ];

    for ev in events {
        let dbg = format!("{ev:?}");
        assert!(!dbg.is_empty());
        let json = serde_json::to_string(&ev).expect("serialize vdo ev");
        let back: AppEvent = serde_json::from_str(&json).expect("deserialize vdo ev");
        assert_eq!(back, ev);
    }

    let legacy_sources_json = r#"{"type":"capture_sources_updated","payload":{"sources":[]}}"#;
    let decoded_sources: AppEvent =
        serde_json::from_str(legacy_sources_json).expect("deserialize legacy capture sources");
    assert_eq!(
        decoded_sources,
        AppEvent::CaptureSourcesUpdated {
            sources: Vec::new(),
            has_native_display_selector: false,
        }
    );
}
