//! Unit tests for deterministic capture/loopback HAL mocks and FFmpeg initialization.

use tokio::sync::mpsc;

use crate::{
    CaptureSessionEvent, LoopbackAudioConfig, LoopbackHal, LoopbackSessionEvent,
    LoopbackSourceInfo, MockLoopbackHal, MockScreenCaptureHal, ScreenCaptureConfig,
    ScreenCaptureHal, init_ffmpeg,
};

#[test]
fn mock_hals_and_ffmpeg_init_work_deterministically() {
    init_ffmpeg().expect("ffmpeg init should succeed without panicking");

    let cap_hal = MockScreenCaptureHal::new();
    let sources = cap_hal.enumerate_sources().unwrap();
    assert_eq!(sources.len(), 2);
    assert!(cap_hal.grab_thumbnail("mock-monitor-0").unwrap().is_some());

    cap_hal.set_fail_next_start(1);
    let (ftx, mut frx) = mpsc::channel(4);
    let (etx, mut erx) = mpsc::channel(4);
    let mut cfg = ScreenCaptureConfig::new("mock-monitor-0");
    cfg.persist_token = Some("tok-init".to_owned());
    assert!(
        cap_hal
            .start_session(&cfg, ftx.clone(), etx.clone())
            .is_err()
    );

    let session = cap_hal.start_session(&cfg, ftx, etx).unwrap();
    assert_eq!(session.source_id(), "mock-monitor-0");
    assert_eq!(session.restore_token().as_deref(), Some("tok-init"));
    assert_eq!(cap_hal.start_count(), 1);
    assert!(matches!(
        erx.try_recv().unwrap(),
        CaptureSessionEvent::RestoreTokenUpdated { .. }
    ));
    assert!(
        cap_hal
            .push_solid_bgra_frame("mock-monitor-0", 16, 16, [1, 2, 3, 255], 1000)
            .unwrap()
    );
    assert_eq!(frx.try_recv().unwrap().meta.width, 16);
    assert!(cap_hal.simulate_resize("mock-monitor-0", 1280, 720));
    assert!(matches!(
        erx.try_recv().unwrap(),
        CaptureSessionEvent::Resized {
            width: 1280,
            height: 720
        }
    ));
    assert!(cap_hal.simulate_access_lost("lost"));
    assert!(cap_hal.simulate_portal_closed("closed"));
    drop(session);
    assert!(cap_hal.active_source_id().is_none());

    let lb_hal = MockLoopbackHal::new();
    assert_eq!(lb_hal.enumerate_sources().unwrap().len(), 1);
    let (rtx, mut rrx) = mpsc::channel(4);
    let (letx, mut lerx) = mpsc::channel(4);
    let lb_session = lb_hal
        .start_session(&LoopbackAudioConfig::default(), rtx, letx)
        .unwrap();
    assert_eq!(lb_session.sample_rate_hz(), 48_000);
    assert!(lb_hal.push_sine_wave(44_100, 2, 10, 440.0, 0.25));
    assert_eq!(rrx.try_recv().unwrap().sample_rate_hz, 44_100);
    assert!(lb_hal.simulate_silence_gap(48_000, 2, 10));
    assert!(rrx.try_recv().unwrap().is_silent);
    assert!(lb_hal.simulate_default_device_switch(LoopbackSourceInfo {
        id: "mock-usb-dac".to_owned(),
        name: "Mock USB DAC".to_owned(),
        is_default: true,
        sample_rate_hz: 96_000,
        channels: 6,
        is_monitor: true,
    }));
    assert!(matches!(
        lerx.try_recv().unwrap(),
        LoopbackSessionEvent::DefaultDeviceChanged {
            sample_rate_hz: 96_000,
            channels: 6,
            ..
        }
    ));
}
