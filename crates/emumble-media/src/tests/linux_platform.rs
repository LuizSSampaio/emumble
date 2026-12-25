//! Linux display server detection and media backend seam tests.

use emumble_core::error::EmumbleError;

use crate::platform::linux::{
    LinuxDisplayServer, LinuxLoopbackBackend, LinuxLoopbackBackendConfig,
    LinuxScreenCaptureBackend, WaylandPortalPipeWireConfig, X11MitShmConfig,
    detect_display_server_from,
};
use crate::{
    LoopbackAudioConfig, LoopbackBackendKind, LoopbackCaptureBackend, ScreenCaptureBackend,
    ScreenCaptureBackendKind, ScreenCaptureConfig,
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
