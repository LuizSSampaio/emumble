//! Tests for capture pacing, static timeout re-pacing, transient AccessLost recovery,
//! dynamic resize/closed events, and pixel format conversion helpers.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_media::capture::convert::{
    frame_to_thumbnail, normalize_bgra_stride, normalize_bgrx_to_bgra, nv12_to_bgra_tight,
    nv12_to_rgba_tight, raw_bgra_to_thumbnail, rgba_to_bgra_tight,
};
use emumble_media::hal::CaptureSessionEvent;
use emumble_media::{
    CapturedVideoFrame, LiveScreenCapture, MockScreenCaptureHal, PixelFormat, ScreenCaptureConfig,
    ScreenCaptureProvider, VideoFrameMeta,
};

#[test]
fn repaces_last_frame_with_monotonic_pts_on_static_desktop() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    let mut rx = capture.subscribe_frames().expect("subscribe");

    let mut cfg = ScreenCaptureConfig::new("mock-monitor-0");
    cfg.target_fps = 30;
    capture.start_capture_with_config(cfg).expect("start");

    hal.push_solid_bgra_frame("mock-monitor-0", 32, 18, [1, 2, 3, 255], 999)
        .expect("push initial frame");

    std::thread::sleep(Duration::from_millis(160));

    let mut frames = Vec::new();
    while let Ok(f) = rx.try_recv() {
        frames.push(f);
    }

    assert!(
        frames.len() >= 3,
        "expected >= 3 paced frames, got {}",
        frames.len()
    );
    for pair in frames.windows(2) {
        assert!(
            pair[1].meta.pts_us > pair[0].meta.pts_us,
            "pts_us must be strictly monotonic: {} vs {}",
            pair[0].meta.pts_us,
            pair[1].meta.pts_us
        );
        assert_eq!(&pair[1].data[..4], &[1, 2, 3, 255]);
    }
    assert!(capture.status().repaced_frames >= 2);

    capture.stop_capture().expect("stop");
}

#[test]
fn recovers_from_transient_access_lost_and_handles_resize_and_closed() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    let mut frame_rx = capture.subscribe_frames().expect("subscribe_frames");
    let mut event_rx = capture.subscribe_events();

    let mut cfg = ScreenCaptureConfig::new("mock-monitor-0");
    cfg.target_fps = 30;
    capture.start_capture_with_config(cfg).expect("start");

    hal.push_solid_bgra_frame("mock-monitor-0", 64, 36, [20, 40, 60, 255], 0)
        .expect("push frame");
    std::thread::sleep(Duration::from_millis(30));

    assert!(hal.simulate_access_lost("dxgi mode switch"));
    std::thread::sleep(Duration::from_millis(60));
    assert!(capture.status().access_lost_count >= 1);
    assert!(capture.is_capturing());

    assert!(hal.simulate_resize("mock-monitor-0", 128, 72));
    hal.push_solid_bgra_frame("mock-monitor-0", 128, 72, [80, 90, 100, 255], 0)
        .expect("push resized recovery frame");

    let deadline = Instant::now() + Duration::from_millis(500);
    let mut saw_resized_frame = false;
    while Instant::now() < deadline {
        if let Ok(frame) = frame_rx.try_recv()
            && frame.meta.width == 128
            && frame.meta.height == 72
        {
            saw_resized_frame = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(saw_resized_frame, "expected resized frame after recovery");
    assert!(!capture.status().recovering);
    assert_eq!(capture.status().dimensions, Some((128, 72)));

    assert!(hal.simulate_portal_closed("user closed portal"));
    let close_deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < close_deadline && capture.is_capturing() {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!capture.is_capturing());

    let mut events = Vec::new();
    while let Ok(ev) = event_rx.try_recv() {
        events.push(ev);
    }
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CaptureSessionEvent::AccessLost { .. }))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        CaptureSessionEvent::Resized {
            width: 128,
            height: 72
        }
    )));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CaptureSessionEvent::Closed { .. }))
    );
}

#[test]
fn pixel_conversion_and_thumbnail_downscaling_work_for_all_formats() {
    // 2x2 BGRA with padded stride=16 -> tight stride=8
    let mut padded = vec![0u8; 16 * 2];
    padded[0..8].copy_from_slice(&[10, 20, 30, 0, 40, 50, 60, 0]);
    padded[16..24].copy_from_slice(&[70, 80, 90, 0, 100, 110, 120, 0]);
    let tight = normalize_bgra_stride(&padded, 2, 2, 16).expect("normalize_bgra_stride");
    assert_eq!(tight.len(), 16);
    assert_eq!(&tight[8..12], &[70, 80, 90, 0]);

    let opaque = normalize_bgrx_to_bgra(&padded, 2, 2, 16).expect("normalize_bgrx_to_bgra");
    assert!(opaque.as_chunks::<4>().0.iter().all(|px| px[3] == 0xFF));

    let bgra_from_rgba =
        rgba_to_bgra_tight(&[30, 20, 10, 255, 60, 50, 40, 128], 2, 1, 8).expect("rgba_to_bgra");
    assert_eq!(bgra_from_rgba, vec![10, 20, 30, 255, 40, 50, 60, 128]);

    // 4x2 NV12 white (Y=235, U=128, V=128)
    let mut nv12 = vec![235u8; 4 * 2];
    nv12.extend_from_slice(&[128u8; 4]);
    let nv12_bgra = nv12_to_bgra_tight(&nv12, 4, 2, 4).expect("nv12_to_bgra");
    assert_eq!(nv12_bgra.len(), 4 * 2 * 4);
    assert!(
        nv12_bgra
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[0] > 240 && px[1] > 240 && px[2] > 240)
    );
    let nv12_rgba = nv12_to_rgba_tight(&nv12, 4, 2, 4).expect("nv12_to_rgba");
    assert_eq!(nv12_rgba.len(), 4 * 2 * 4);

    // Downscale 8x4 BGRA [10, 20, 30, 255] -> max 4x4 => 4x2 RGBA [30, 20, 10, 255]
    let mut src_8x4 = Vec::with_capacity(8 * 4 * 4);
    for _ in 0..(8 * 4) {
        src_8x4.extend_from_slice(&[10, 20, 30, 255]);
    }
    let thumb = raw_bgra_to_thumbnail(&src_8x4, 8, 4, 32, 4, 4).expect("raw_bgra_to_thumbnail");
    assert_eq!((thumb.width, thumb.height), (4, 2));
    assert_eq!(&thumb.rgba8[..4], &[30, 20, 10, 255]);

    let meta = VideoFrameMeta::new(4, 2, 4, PixelFormat::Nv12, 10).expect("nv12 meta");
    let frame = CapturedVideoFrame::new(meta, Arc::from(nv12), false, "src").expect("nv12 frame");
    let nv12_thumb = frame_to_thumbnail(&frame, 2, 2).expect("nv12 thumbnail");
    assert_eq!((nv12_thumb.width, nv12_thumb.height), (2, 1));
    assert_eq!(nv12_thumb.rgba8.len(), 2 * 4);
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_hal_enumerates_portal_entry_without_opening_modal() {
    use emumble_media::hal::ScreenCaptureHal;
    use emumble_media::platform::linux::WaylandPortalPipeWireConfig;
    use emumble_media::platform::linux::wayland::WaylandScreenCaptureHal;

    let hal = WaylandScreenCaptureHal::new(WaylandPortalPipeWireConfig::default());
    let sources = hal.enumerate_sources().expect("wayland enumerate");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, "wayland-portal");
    assert_eq!(hal.grab_thumbnail("wayland-portal").expect("thumb"), None);
    assert!(hal.grab_thumbnail("unknown-id").is_err());
}
