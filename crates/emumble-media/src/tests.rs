//! Unit tests for `emumble-media` DTOs, validation, and trait contracts.

mod encoder_and_stub;
#[cfg(target_os = "linux")]
mod linux_platform;

use std::sync::Arc;

use emumble_core::error::EmumbleError;

use super::{
    CaptureSource, CaptureSourceInfo, CaptureSourceKind, LoopbackAudioConfig,
    LoopbackCaptureBackend, LoopbackCaptureProvider, LoopbackSampleFormat, MAX_FPS,
    MAX_VIDEO_DIMENSION, MediaPipeline, PixelFormat, ScreenCaptureBackend, ScreenCaptureConfig,
    ScreenCaptureProvider, StubMediaPipeline, VideoFrameDescriptor, VideoFrameMeta,
    validate_loopback_gain,
};

fn assert_send_sync_static<T: Send + Sync + 'static>() {}

#[test]
fn stub_lists_no_capture_sources() {
    let pipeline = StubMediaPipeline::new();
    assert!(
        pipeline
            .list_sources()
            .expect("stub list_sources returns empty vec")
            .is_empty()
    );
}

#[test]
fn stub_capture_returns_media_error() {
    let pipeline = StubMediaPipeline::new();
    let err = pipeline
        .start_capture("display-0")
        .expect_err("stub start_capture must return Err");
    assert!(matches!(err, EmumbleError::Media(_)));

    let err = pipeline
        .start_loopback(None)
        .expect_err("stub start_loopback must return Err");
    assert!(matches!(err, EmumbleError::Media(_)));
}

#[test]
fn m1_type_aliases_preserve_struct_literal_compatibility() {
    let src: CaptureSource = CaptureSourceInfo {
        id: "display-0".to_owned(),
        title: "Primary".to_owned(),
        kind: CaptureSourceKind::Monitor,
        width: 1920,
        height: 1080,
    };
    assert_eq!(src.width, 1920);

    let desc: VideoFrameDescriptor = VideoFrameMeta {
        width: 1280,
        height: 720,
        stride: 1280 * 4,
        format: PixelFormat::Rgba8,
        pts_us: 16_666,
    };
    desc.validate().expect("valid frame");
}

#[test]
fn traits_are_dyn_compatible_send_sync_and_upcastable() {
    assert_send_sync_static::<StubMediaPipeline>();
    assert_send_sync_static::<Box<dyn ScreenCaptureProvider>>();
    assert_send_sync_static::<Box<dyn LoopbackCaptureProvider>>();
    assert_send_sync_static::<Arc<dyn MediaPipeline>>();
    assert_send_sync_static::<Box<dyn ScreenCaptureBackend>>();
    assert_send_sync_static::<Box<dyn LoopbackCaptureBackend>>();

    let pipeline: Arc<dyn MediaPipeline> = Arc::new(StubMediaPipeline::new());
    let mp_ref: &dyn MediaPipeline = pipeline.as_ref();
    let sc_ref: &dyn ScreenCaptureProvider = mp_ref;
    let lb_ref: &dyn LoopbackCaptureProvider = mp_ref;
    assert!(sc_ref.list_sources().unwrap().is_empty());
    assert!(matches!(
        lb_ref.stop_loopback().unwrap_err(),
        EmumbleError::Media(_)
    ));

    let sc_arc: Arc<dyn ScreenCaptureProvider> = pipeline.clone();
    let lb_arc: Arc<dyn LoopbackCaptureProvider> = pipeline;
    assert!(sc_arc.list_sources().unwrap().is_empty());
    assert!(matches!(
        lb_arc.start_loopback(None).unwrap_err(),
        EmumbleError::Media(_)
    ));
}

#[test]
fn pixel_format_and_video_frame_meta_math() {
    assert!(PixelFormat::Bgra8.is_packed());
    assert!(PixelFormat::Rgba8.is_packed());
    assert!(!PixelFormat::Nv12.is_packed());

    let tight_rgba = VideoFrameMeta::new(1280, 720, 1280 * 4, PixelFormat::Rgba8, 0).unwrap();
    assert_eq!(tight_rgba.required_buffer_bytes().unwrap(), 1280 * 4 * 720);
    assert!((tight_rgba.aspect_ratio().unwrap() - (16.0 / 9.0)).abs() < 1e-4);

    let padded_bgra = VideoFrameMeta::new(1280, 720, 1280 * 4 + 64, PixelFormat::Bgra8, 10)
        .expect("padded stride valid");
    assert_eq!(
        padded_bgra.required_buffer_bytes().unwrap(),
        (1280 * 4 + 64) * 720
    );

    let nv12_tight = VideoFrameMeta::new(1920, 1080, 1920, PixelFormat::Nv12, 0).unwrap();
    assert_eq!(
        nv12_tight.required_buffer_bytes().unwrap(),
        1920 * (1080 + 540)
    );
    let nv12_padded = VideoFrameMeta::new(1920, 1080, 2048, PixelFormat::Nv12, 0).unwrap();
    assert_eq!(
        nv12_padded.required_buffer_bytes().unwrap(),
        2048 * (1080 + 540)
    );

    assert!(PixelFormat::Rgba8.required_buffer_bytes(0, 720, 4).is_err());
    assert!(
        PixelFormat::Rgba8
            .required_buffer_bytes(1280, 0, 1280 * 4)
            .is_err()
    );
    assert!(
        PixelFormat::Rgba8
            .required_buffer_bytes(1280, 720, 1280 * 4 - 1)
            .is_err()
    );
    assert!(
        PixelFormat::Rgba8
            .required_buffer_bytes(u32::MAX, 1, u32::MAX)
            .is_err()
    );
    assert!(
        PixelFormat::Nv12
            .required_buffer_bytes(1281, 720, 1282)
            .is_err()
    );
    assert!(
        PixelFormat::Nv12
            .required_buffer_bytes(1280, 721, 1280)
            .is_err()
    );
    assert!(
        PixelFormat::Bgra8
            .required_buffer_bytes(MAX_VIDEO_DIMENSION + 1, 720, (MAX_VIDEO_DIMENSION + 1) * 4)
            .is_err()
    );

    let zero_meta = VideoFrameMeta {
        width: 0,
        height: 0,
        stride: 0,
        format: PixelFormat::Rgba8,
        pts_us: 0,
    };
    assert!(zero_meta.aspect_ratio().is_none());
}

#[test]
fn screen_and_loopback_config_validation() {
    let mut sc = ScreenCaptureConfig::new("mon-1");
    sc.validate().expect("default screen capture config valid");
    sc.target_fps = 0;
    assert!(sc.validate().is_err());
    sc.target_fps = MAX_FPS + 1;
    assert!(sc.validate().is_err());
    sc.target_fps = 60;
    sc.persist_token = Some("   ".to_owned());
    assert!(sc.validate().is_err());
    sc.persist_token = Some("tok-123".to_owned());
    assert!(sc.validate().is_ok());

    let lb = LoopbackAudioConfig::default();
    assert_eq!(lb.sample_rate_hz, 48_000);
    assert_eq!(lb.channels, 2);
    assert_eq!(lb.sample_format, LoopbackSampleFormat::F32);
    assert_eq!(lb.frame_duration_ms, 10);
    assert!(lb.silence_padding);
    assert!(lb.exclude_self_output);
    assert_eq!(lb.gain, 1.0);
    assert!(!lb.muted);
    lb.validate().expect("default loopback config valid");

    assert_eq!(
        validate_loopback_gain(-0.0).unwrap().to_bits(),
        0.0_f32.to_bits()
    );
    for bad_gain in [f32::NAN, -0.1, 2.1, f32::INFINITY] {
        let mut bad = lb.clone();
        bad.gain = bad_gain;
        assert!(bad.validate().is_err(), "gain {bad_gain} should fail");
    }
    let mut bad_rate = lb.clone();
    bad_rate.sample_rate_hz = 4_000;
    assert!(bad_rate.validate().is_err());
    let mut bad_ch = lb.clone();
    bad_ch.channels = 9;
    assert!(bad_ch.validate().is_err());
    let mut bad_ms = lb;
    bad_ms.frame_duration_ms = 101;
    assert!(bad_ms.validate().is_err());
}
