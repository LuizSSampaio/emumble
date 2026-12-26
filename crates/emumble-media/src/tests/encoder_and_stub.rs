//! Unit tests for video encoder presets, backend fallback orders, and `StubMediaPipeline`.

use emumble_core::error::EmumbleError;

use crate::{
    DEFAULT_KEYFRAME_INTERVAL_SECS, LoopbackAudioConfig, LoopbackCaptureProvider, MediaPipeline,
    MediaPipelineState, ResolvedVideoPreset, ScreenCaptureProvider, StubMediaPipeline,
    VideoCodecKind, VideoDecoderBackend, VideoEncoderBackend, VideoEncoderConfig,
    VideoEncoderPreset, current_platform_media_info, round_down_even,
};

#[test]
fn encoder_presets_configs_and_backend_orders() {
    assert_eq!(round_down_even(1921), 1920);
    assert_eq!(round_down_even(1920), 1920);
    assert_eq!(VideoCodecKind::H264.rfc_name(), "H264");
    assert_eq!(VideoCodecKind::Vp8.rfc_name(), "VP8");
    assert_eq!(VideoCodecKind::Vp9.rfc_name(), "VP9");
    assert_eq!(VideoCodecKind::Av1.rfc_name(), "AV1");

    assert_eq!(
        VideoEncoderPreset::P720_30.resolve(1920, 1080).unwrap(),
        ResolvedVideoPreset {
            width: 1280,
            height: 720,
            fps: 30,
            bitrate_kbps: 2500
        }
    );
    assert_eq!(
        VideoEncoderPreset::P720_60.resolve(1920, 1080).unwrap(),
        ResolvedVideoPreset {
            width: 1280,
            height: 720,
            fps: 60,
            bitrate_kbps: 4000
        }
    );
    assert_eq!(
        VideoEncoderPreset::P1080_30.resolve(1920, 1080).unwrap(),
        ResolvedVideoPreset {
            width: 1920,
            height: 1080,
            fps: 30,
            bitrate_kbps: 4500
        }
    );
    assert_eq!(
        VideoEncoderPreset::P1080_60.resolve(1920, 1080).unwrap(),
        ResolvedVideoPreset {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 6500
        }
    );
    assert!(VideoEncoderPreset::Source.resolve(0, 1080).is_err());
    assert_eq!(
        VideoEncoderPreset::Source
            .resolve(1921, 1080)
            .unwrap()
            .width,
        1921
    );
    assert!(
        VideoEncoderConfig::from_preset(
            VideoCodecKind::H264,
            VideoEncoderBackend::Auto,
            VideoEncoderPreset::Source,
            1921,
            1080,
        )
        .is_err()
    );
    assert!(
        VideoEncoderPreset::Custom {
            width: 1280,
            height: 720,
            fps: 0,
            bitrate_kbps: 2000
        }
        .resolve(0, 0)
        .is_err()
    );
    assert!(
        VideoEncoderPreset::Custom {
            width: 1280,
            height: 720,
            fps: 30,
            bitrate_kbps: 50
        }
        .resolve(0, 0)
        .is_err()
    );

    let cfg = VideoEncoderConfig::from_preset(
        VideoCodecKind::H264,
        VideoEncoderBackend::Auto,
        VideoEncoderPreset::P1080_60,
        1920,
        1080,
    )
    .expect("valid preset config");
    assert_eq!(cfg.max_b_frames, 0);
    assert!(cfg.zero_latency);
    assert!(cfg.repeat_headers);
    assert_eq!(cfg.keyframe_interval_secs, DEFAULT_KEYFRAME_INTERVAL_SECS);

    assert_eq!(
        VideoEncoderBackend::fallback_order_for_linux(),
        &[
            VideoEncoderBackend::Nvenc,
            VideoEncoderBackend::Vaapi,
            VideoEncoderBackend::Qsv,
            VideoEncoderBackend::Software
        ]
    );
    assert_eq!(
        VideoEncoderBackend::fallback_order_for_windows(),
        &[
            VideoEncoderBackend::Nvenc,
            VideoEncoderBackend::Qsv,
            VideoEncoderBackend::Amf,
            VideoEncoderBackend::MediaFoundation,
            VideoEncoderBackend::Software
        ]
    );
    assert_eq!(
        VideoDecoderBackend::fallback_order_for_linux(),
        &[
            VideoDecoderBackend::NvdecCuda,
            VideoDecoderBackend::Vaapi,
            VideoDecoderBackend::Software
        ]
    );
    assert_eq!(
        VideoDecoderBackend::fallback_order_for_windows(),
        &[
            VideoDecoderBackend::NvdecCuda,
            VideoDecoderBackend::D3d11va,
            VideoDecoderBackend::Dxva2,
            VideoDecoderBackend::Software
        ]
    );
    assert!(VideoEncoderBackend::Nvenc.is_hardware());
    assert!(!VideoEncoderBackend::Auto.is_hardware());
    assert!(!VideoEncoderBackend::Software.is_hardware());
    assert!(VideoDecoderBackend::D3d11va.is_hardware());
    assert!(!VideoDecoderBackend::Software.is_hardware());
}

#[test]
fn stub_is_honest_and_validates_before_unimplemented() {
    let pipeline = StubMediaPipeline::new();
    assert_eq!(pipeline.pipeline_state(), MediaPipelineState::Idle);
    assert!(pipeline.list_loopback_sources().unwrap().is_empty());
    assert!(!pipeline.loopback_status().active);
    assert!(pipeline.encoder_capabilities().is_empty());
    assert_eq!(pipeline.platform_info(), current_platform_media_info());

    let err = pipeline.start_capture("   ").unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
    let err = pipeline.start_capture("display-0").unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("not yet implemented")));

    let err = pipeline.start_loopback(Some("\0")).unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));

    let bad_lb = LoopbackAudioConfig {
        gain: f32::NAN,
        ..Default::default()
    };
    let err = pipeline.configure_loopback(bad_lb).unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
    let err = pipeline
        .configure_loopback(LoopbackAudioConfig::default())
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("not yet implemented")));

    let mut bad_enc = VideoEncoderConfig::from_preset(
        VideoCodecKind::H264,
        VideoEncoderBackend::Auto,
        VideoEncoderPreset::P720_30,
        1280,
        720,
    )
    .unwrap();
    bad_enc.keyframe_interval_secs = 0;
    let err = pipeline.configure_encoder(bad_enc).unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
    let err = pipeline
        .configure_encoder(
            VideoEncoderConfig::from_preset(
                VideoCodecKind::H264,
                VideoEncoderBackend::Auto,
                VideoEncoderPreset::P720_30,
                1280,
                720,
            )
            .unwrap(),
        )
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("not yet implemented")));

    assert!(matches!(
        pipeline.stop_capture().unwrap_err(),
        EmumbleError::Media(_)
    ));
    assert!(matches!(
        pipeline.request_keyframe().unwrap_err(),
        EmumbleError::Media(_)
    ));
    assert!(pipeline.subscribe_frames().is_none());
    assert!(matches!(
        pipeline.grab_thumbnail("  ").unwrap_err(),
        EmumbleError::Media(ref msg) if msg.contains("invalid")
    ));
    assert!(matches!(
        pipeline.grab_thumbnail("mon-0").unwrap_err(),
        EmumbleError::Media(ref msg) if msg.contains("not yet implemented")
    ));
}
