//! Screen/window capture, system audio loopback, and video codec boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, validation, and `target_os` platform seam
//! contracts; concrete DXGI/WGC, Wayland Portal + PipeWire, X11 MIT-SHM, WASAPI loopback,
//! and FFmpeg codecs land in Phase 4 (`#8`, `#9`, `#10`).

pub mod platform;
pub mod traits;

use emumble_core::error::EmumbleError;
use tracing::debug;

pub use platform::{
    DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
    ScreenCaptureBackend, ScreenCaptureBackendKind, current_platform_media_info,
};
pub use traits::{
    CaptureSource, CaptureSourceInfo, CaptureSourceKind, DEFAULT_KEYFRAME_INTERVAL_SECS,
    EncoderCapability, LOOPBACK_CHANNELS, LOOPBACK_FRAME_MS, LOOPBACK_FRAME_SAMPLES_PER_CHANNEL,
    LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackCaptureProvider, LoopbackCaptureStatus,
    LoopbackSampleFormat, LoopbackSourceInfo, MAX_BITRATE_KBPS, MAX_FPS,
    MAX_KEYFRAME_INTERVAL_SECS, MAX_LOOPBACK_CHANNELS, MAX_LOOPBACK_FRAME_MS, MAX_LOOPBACK_GAIN,
    MAX_LOOPBACK_SAMPLE_RATE_HZ, MAX_VIDEO_DIMENSION, MIN_BITRATE_KBPS, MIN_LOOPBACK_FRAME_MS,
    MIN_LOOPBACK_GAIN, MIN_LOOPBACK_SAMPLE_RATE_HZ, MediaError, MediaPipeline, MediaPipelineState,
    PixelFormat, ResolvedVideoPreset, ScreenCaptureConfig, ScreenCaptureProvider, VideoCodecKind,
    VideoDecoderBackend, VideoEncoderBackend, VideoEncoderConfig, VideoEncoderPreset,
    VideoFrameDescriptor, VideoFrameMeta, round_down_even, validate_loopback_gain,
    validate_non_empty_id,
};

/// Placeholder media pipeline implementation used until Phase 4 backend wiring lands.
#[derive(Debug, Default)]
pub struct StubMediaPipeline;

impl StubMediaPipeline {
    /// Creates a new stub media pipeline.
    pub fn new() -> Self {
        Self
    }
}

impl ScreenCaptureProvider for StubMediaPipeline {
    fn list_sources(&self) -> Result<Vec<CaptureSource>, EmumbleError> {
        debug!("stub media list_sources invoked");
        Ok(Vec::new())
    }

    fn start_capture(&self, source_id: &str) -> Result<(), EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        debug!(source_id, "stub media start_capture invoked");
        Err(MediaError::Unimplemented("start_capture").into())
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        debug!("stub media stop_capture invoked");
        Err(MediaError::Unimplemented("stop_capture").into())
    }
}

impl LoopbackCaptureProvider for StubMediaPipeline {
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError> {
        if let Some(id) = device_id {
            validate_non_empty_id("device_id", id)?;
        }
        debug!(?device_id, "stub media start_loopback invoked");
        Err(MediaError::Unimplemented("start_loopback").into())
    }

    fn stop_loopback(&self) -> Result<(), EmumbleError> {
        debug!("stub media stop_loopback invoked");
        Err(MediaError::Unimplemented("stop_loopback").into())
    }
}

impl MediaPipeline for StubMediaPipeline {
    fn pipeline_state(&self) -> MediaPipelineState {
        MediaPipelineState::Idle
    }

    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        debug!("stub media list_loopback_sources invoked");
        Ok(Vec::new())
    }

    fn loopback_status(&self) -> LoopbackCaptureStatus {
        LoopbackCaptureStatus::default()
    }

    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub media configure_loopback invoked");
        Err(MediaError::Unimplemented("configure_loopback").into())
    }

    fn encoder_capabilities(&self) -> Vec<EncoderCapability> {
        Vec::new()
    }

    fn configure_encoder(&self, config: VideoEncoderConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub media configure_encoder invoked");
        Err(MediaError::Unimplemented("configure_encoder").into())
    }

    fn request_keyframe(&self) -> Result<(), EmumbleError> {
        debug!("stub media request_keyframe invoked");
        Err(MediaError::Unimplemented("request_keyframe").into())
    }

    fn platform_info(&self) -> MediaPlatformInfo {
        current_platform_media_info()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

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
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_display_server_detection_and_backend_seams() {
        use platform::linux::{
            LinuxDisplayServer, LinuxLoopbackBackend, LinuxLoopbackBackendConfig,
            LinuxScreenCaptureBackend, WaylandPortalPipeWireConfig, X11MitShmConfig,
            detect_display_server_from,
        };

        assert_eq!(
            detect_display_server_from(None, Some("wayland"), None),
            LinuxDisplayServer::Wayland
        );
        assert_eq!(
            detect_display_server_from(None, Some("  WayLand "), None),
            LinuxDisplayServer::Wayland
        );
        assert_eq!(
            detect_display_server_from(Some("wayland-0"), Some("x11"), Some(":0")),
            LinuxDisplayServer::X11
        );
        assert_eq!(
            detect_display_server_from(Some("wayland-0"), None, Some(":0")),
            LinuxDisplayServer::Wayland
        );
        assert_eq!(
            detect_display_server_from(Some("   "), Some(""), Some(":0")),
            LinuxDisplayServer::X11
        );
        assert_eq!(
            detect_display_server_from(None, Some("tty"), Some(":1")),
            LinuxDisplayServer::X11
        );
        assert_eq!(
            detect_display_server_from(Some(""), Some("tty"), Some("  ")),
            LinuxDisplayServer::Unknown
        );
        assert_eq!(
            detect_display_server_from(None, None, None),
            LinuxDisplayServer::Unknown
        );

        let wayland = LinuxScreenCaptureBackend::new(
            LinuxDisplayServer::Wayland,
            WaylandPortalPipeWireConfig::default(),
            X11MitShmConfig::default(),
        );
        assert_eq!(
            wayland.backend_kind(),
            ScreenCaptureBackendKind::WaylandPortalPipeWire
        );
        assert_eq!(wayland.display_server(), LinuxDisplayServer::Wayland);
        assert!(wayland.wayland_config().persist_restore_token);
        assert!(wayland.x11_config().use_xrandr);
        let err = wayland
            .begin_capture(&ScreenCaptureConfig::new("mon-0"))
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("not yet implemented")));
        assert!(matches!(
            wayland.enumerate_sources().unwrap_err(),
            EmumbleError::Media(_)
        ));
        assert!(matches!(
            wayland.end_capture().unwrap_err(),
            EmumbleError::Media(_)
        ));

        let x11 = LinuxScreenCaptureBackend::new(
            LinuxDisplayServer::X11,
            WaylandPortalPipeWireConfig::default(),
            X11MitShmConfig::default(),
        );
        assert_eq!(x11.backend_kind(), ScreenCaptureBackendKind::X11MitShm);
        let err = x11
            .begin_capture(&ScreenCaptureConfig::new("   "))
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
        assert!(matches!(
            x11.enumerate_sources().unwrap_err(),
            EmumbleError::Media(_)
        ));
        assert!(matches!(
            x11.end_capture().unwrap_err(),
            EmumbleError::Media(_)
        ));

        let unknown = LinuxScreenCaptureBackend::new(
            LinuxDisplayServer::Unknown,
            WaylandPortalPipeWireConfig::default(),
            X11MitShmConfig::default(),
        );
        assert_eq!(
            unknown.backend_kind(),
            ScreenCaptureBackendKind::Unsupported
        );
        let err = unknown.enumerate_sources().unwrap_err();
        assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("unavailable")));
        let err = unknown
            .begin_capture(&ScreenCaptureConfig::new("mon-0"))
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("unavailable")));
        let err = unknown.end_capture().unwrap_err();
        assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("unavailable")));

        let pw = LinuxLoopbackBackend::new(LinuxLoopbackBackendConfig::default());
        assert_eq!(pw.backend_kind(), LoopbackBackendKind::PipeWireMonitor);
        assert!(pw.config().exclude_emumble_node);
        assert!(matches!(
            pw.enumerate_loopback_sources().unwrap_err(),
            EmumbleError::Media(_)
        ));
        let bad_lb = LoopbackAudioConfig {
            channels: 0,
            ..Default::default()
        };
        let err = pw.begin_loopback(&bad_lb).unwrap_err();
        assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
        assert!(matches!(
            pw.begin_loopback(&LoopbackAudioConfig::default())
                .unwrap_err(),
            EmumbleError::Media(_)
        ));
        assert!(matches!(
            pw.end_loopback().unwrap_err(),
            EmumbleError::Media(_)
        ));

        let pa = LinuxLoopbackBackend::new(LinuxLoopbackBackendConfig {
            prefer_pipewire: false,
            ..LinuxLoopbackBackendConfig::default()
        });
        assert_eq!(pa.backend_kind(), LoopbackBackendKind::PulseAudioMonitor);
    }
}
