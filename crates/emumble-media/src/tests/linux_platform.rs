//! Linux display server detection and media backend wiring tests.

use emumble_core::error::EmumbleError;

use crate::platform::linux::{
    LinuxDisplayServer, LinuxLoopbackBackend, LinuxLoopbackBackendConfig,
    LinuxScreenCaptureBackend, WaylandPortalPipeWireConfig, X11MitShmConfig, default_loopback_hal,
    default_screen_capture_hal, detect_display_server_from,
};
use crate::{
    LiveMediaPipeline, LoopbackAudioConfig, LoopbackBackendKind, LoopbackCaptureBackend,
    MediaPipeline, MediaPipelineState, ScreenCaptureBackend, ScreenCaptureBackendKind,
    ScreenCaptureConfig,
};

#[test]
fn linux_display_server_detection_and_backend_seams() {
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
    assert_eq!(
        wayland.build_hal().backend_kind(),
        ScreenCaptureBackendKind::WaylandPortalPipeWire
    );
    let sources = wayland
        .enumerate_sources()
        .expect("wayland portal enumeration returns logical portal source");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, "wayland-portal");
    let err = wayland
        .begin_capture(&ScreenCaptureConfig::new("mon-0"))
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Media(_)));
    wayland.end_capture().expect("end_capture on idle succeeds");

    let x11 = LinuxScreenCaptureBackend::new(
        LinuxDisplayServer::X11,
        WaylandPortalPipeWireConfig::default(),
        X11MitShmConfig::default(),
    );
    assert_eq!(x11.backend_kind(), ScreenCaptureBackendKind::X11MitShm);
    assert_eq!(
        x11.build_hal().backend_kind(),
        ScreenCaptureBackendKind::X11MitShm
    );
    let err = x11
        .begin_capture(&ScreenCaptureConfig::new("   "))
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
    x11.end_capture().expect("end_capture on idle succeeds");

    let unknown = LinuxScreenCaptureBackend::new(
        LinuxDisplayServer::Unknown,
        WaylandPortalPipeWireConfig::default(),
        X11MitShmConfig::default(),
    );
    assert_eq!(
        unknown.backend_kind(),
        ScreenCaptureBackendKind::Unsupported
    );
    assert_eq!(
        unknown.build_hal().backend_kind(),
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
    assert_eq!(
        pw.build_hal().backend_kind(),
        LoopbackBackendKind::PipeWireMonitor
    );
    assert!(pw.config().exclude_emumble_node);
    let bad_lb = LoopbackAudioConfig {
        channels: 0,
        ..Default::default()
    };
    let err = pw.begin_loopback(&bad_lb).unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));
    pw.end_loopback()
        .expect("end_loopback on idle succeeds cleanly");

    let pa = LinuxLoopbackBackend::new(LinuxLoopbackBackendConfig {
        prefer_pipewire: false,
        ..LinuxLoopbackBackendConfig::default()
    });
    assert_eq!(pa.backend_kind(), LoopbackBackendKind::PulseAudioMonitor);
    assert_eq!(
        pa.build_hal().backend_kind(),
        LoopbackBackendKind::PulseAudioMonitor
    );

    let _ = default_screen_capture_hal();
    let _ = default_loopback_hal();
}

#[test]
fn live_media_pipeline_constructs_lazily_without_display_or_audio_daemons() {
    let pipeline = LiveMediaPipeline::new();
    assert_eq!(pipeline.pipeline_state(), MediaPipelineState::Idle);
    assert!(!pipeline.loopback_status().active);
    assert!(pipeline.active_encoder_config().is_none());
}
