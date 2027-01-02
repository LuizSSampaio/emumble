//! Linux display server detection and media HAL wiring tests.

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::hal::ScreenCaptureHal;
use crate::platform::UnsupportedScreenCaptureHal;
use crate::platform::linux::{
    LinuxDisplayServer, LinuxLoopbackBackendConfig, WaylandPortalPipeWireConfig, X11MitShmConfig,
    default_loopback_hal, default_screen_capture_hal, detect_display_server_from,
    pa_loopback::PulseAudioLoopbackHal, pw_loopback::PipeWireLoopbackHal,
    wayland::WaylandScreenCaptureHal, x11::X11ScreenCaptureHal,
};
use crate::{
    LiveMediaPipeline, LoopbackBackendKind, LoopbackHal, MediaPipeline, MediaPipelineState,
    ScreenCaptureBackendKind, ScreenCaptureConfig,
};

#[test]
fn linux_display_server_detection_and_hal_seams() {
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

    let wayland = WaylandScreenCaptureHal::new(WaylandPortalPipeWireConfig::default());
    assert_eq!(
        wayland.backend_kind(),
        ScreenCaptureBackendKind::WaylandPortalPipeWire
    );
    assert!(wayland.config().persist_restore_token);
    let sources = wayland
        .enumerate_sources()
        .expect("wayland portal enumeration returns logical portal source");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, "wayland-portal");
    let (frame_tx, _frame_rx) = mpsc::channel(1);
    let (event_tx, _event_rx) = mpsc::channel(1);
    let err = wayland
        .start_session(&ScreenCaptureConfig::new("mon-0"), frame_tx, event_tx)
        .err()
        .expect("non-portal source id must fail");
    assert!(matches!(err, EmumbleError::Media(_)));

    let x11 = X11ScreenCaptureHal::new(X11MitShmConfig::default());
    assert_eq!(x11.backend_kind(), ScreenCaptureBackendKind::X11MitShm);
    assert!(x11.config().use_xrandr);
    let (frame_tx, _frame_rx) = mpsc::channel(1);
    let (event_tx, _event_rx) = mpsc::channel(1);
    let err = x11
        .start_session(&ScreenCaptureConfig::new("   "), frame_tx, event_tx)
        .err()
        .expect("blank source id must fail validation");
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("invalid")));

    let unknown = UnsupportedScreenCaptureHal::new("no display server");
    assert_eq!(
        unknown.backend_kind(),
        ScreenCaptureBackendKind::Unsupported
    );
    let err = unknown.enumerate_sources().unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("no display server")));
    let (frame_tx, _frame_rx) = mpsc::channel(1);
    let (event_tx, _event_rx) = mpsc::channel(1);
    let err = unknown
        .start_session(&ScreenCaptureConfig::new("mon-0"), frame_tx, event_tx)
        .err()
        .expect("unsupported HAL start_session must fail");
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("no display server")));

    let pw = PipeWireLoopbackHal::new(LinuxLoopbackBackendConfig::default());
    assert_eq!(pw.backend_kind(), LoopbackBackendKind::PipeWireMonitor);
    assert!(pw.config().exclude_emumble_node);

    let pa = PulseAudioLoopbackHal::new(LinuxLoopbackBackendConfig {
        prefer_pipewire: false,
        ..LinuxLoopbackBackendConfig::default()
    });
    assert_eq!(pa.backend_kind(), LoopbackBackendKind::PulseAudioMonitor);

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
