//! Tests for `LiveScreenCapture` with `MockScreenCaptureHal`: enumeration, thumbnails,
//! streaming, sink fanout, restore tokens, and bounded backpressure.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_media::capture::FRAME_CHANNEL_CAPACITY;
use emumble_media::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, LiveScreenCapture,
    MockScreenCaptureHal, PixelFormat, ScreenCaptureConfig, ScreenCaptureProvider,
    ThumbnailPreview, VideoFrameSink,
};

struct RecordingSink {
    frames: Mutex<Vec<CapturedVideoFrame>>,
}

impl RecordingSink {
    fn new() -> Self {
        Self {
            frames: Mutex::new(Vec::new()),
        }
    }

    fn count(&self) -> usize {
        self.frames.lock().expect("sink lock").len()
    }
}

impl VideoFrameSink for RecordingSink {
    fn on_frame(&self, frame: CapturedVideoFrame) {
        self.frames.lock().expect("sink lock").push(frame);
    }
}

fn recv_with_timeout(
    rx: &mut tokio::sync::mpsc::Receiver<CapturedVideoFrame>,
    timeout: Duration,
) -> Option<CapturedVideoFrame> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(frame) = rx.try_recv() {
            return Some(frame);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
fn enumerates_sources_and_grabs_thumbnail_without_starting_capture() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    hal.add_source(CaptureSourceInfo {
        id: "monitor-2".to_owned(),
        title: "Secondary Monitor".to_owned(),
        kind: CaptureSourceKind::Monitor,
        width: 2560,
        height: 1440,
    });
    let expected = ThumbnailPreview::new(4, 2, Arc::from(vec![0x44u8; 4 * 2 * 4])).unwrap();
    hal.set_thumbnail("monitor-2", expected.clone());

    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    let sources = capture.list_sources().expect("enumerate sources");
    assert!(sources.iter().any(|s| s.id == "mock-monitor-0"));
    assert!(sources.iter().any(|s| s.id == "mock-window-1"));
    assert!(sources.iter().any(|s| s.id == "monitor-2"));

    let thumb = capture
        .grab_thumbnail("monitor-2")
        .expect("grab_thumbnail")
        .expect("thumbnail present");
    assert_eq!(thumb, expected);
    assert_eq!(hal.start_count(), 0);
    assert!(!capture.is_capturing());
}

#[test]
fn rejects_invalid_or_missing_sources() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let capture = LiveScreenCapture::new(hal);

    assert!(capture.grab_thumbnail("").is_err());
    assert!(capture.grab_thumbnail("bad\nid").is_err());
    assert!(capture.grab_thumbnail("does-not-exist").is_err());
    assert!(capture.start_capture("").is_err());
    assert!(capture.start_capture("does-not-exist").is_err());
    assert!(!capture.is_capturing());
}

#[test]
fn streams_frames_to_subscriber_and_sink_and_tracks_restore_token() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    hal.set_restore_token(Some("restore-tok-abc".to_owned()));

    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    let sink = Arc::new(RecordingSink::new());
    capture.set_frame_sink(Some(Arc::clone(&sink) as _));
    let mut rx = capture.subscribe_frames().expect("subscribe_frames");

    let mut cfg = ScreenCaptureConfig::new("mock-monitor-0");
    cfg.target_fps = 60;
    capture
        .start_capture_with_config(cfg)
        .expect("start_capture_with_config");
    assert!(capture.is_capturing());

    hal.push_solid_bgra_frame("mock-monitor-0", 64, 36, [10, 20, 30, 255], 0)
        .expect("push frame");

    let frame = recv_with_timeout(&mut rx, Duration::from_millis(500)).expect("received frame");
    frame.meta.validate().expect("valid frame meta");
    assert_eq!(frame.meta.width, 64);
    assert_eq!(frame.meta.height, 36);
    assert_eq!(frame.meta.format, PixelFormat::Bgra8);
    assert_eq!(&frame.data[..4], &[10, 20, 30, 255]);
    assert!(sink.count() >= 1);

    let deadline = Instant::now() + Duration::from_millis(300);
    while Instant::now() < deadline && capture.status().restore_token.is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        capture.status().restore_token.as_deref(),
        Some("restore-tok-abc")
    );

    capture.stop_capture().expect("stop_capture");
    assert!(!capture.is_capturing());
}

#[test]
fn bounded_channel_backpressure_never_blocks_or_ooms_slow_consumer() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    let mut slow_rx = capture.subscribe_frames().expect("subscribe_frames");

    let mut cfg = ScreenCaptureConfig::new("mock-monitor-0");
    cfg.target_fps = 30;
    capture.start_capture_with_config(cfg).expect("start");

    for idx in 0..32u8 {
        let pushed = hal
            .push_solid_bgra_frame("mock-monitor-0", 16, 16, [idx, 0, 0, 255], u64::from(idx))
            .expect("push");
        assert!(pushed);
        std::thread::sleep(Duration::from_millis(2));
    }

    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline && capture.status().published_frames < 32 {
        std::thread::sleep(Duration::from_millis(5));
    }

    let mut drained = Vec::new();
    while let Ok(frame) = slow_rx.try_recv() {
        drained.push(frame);
    }

    assert!(drained.len() <= FRAME_CHANNEL_CAPACITY);
    assert!(!drained.is_empty());
    assert!(capture.status().dropped_frames > 0);

    capture.stop_capture().expect("stop");
}

#[test]
fn restore_token_is_reused_across_capture_sessions() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    hal.set_restore_token(Some("restore-tok-xyz".to_owned()));
    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);

    capture
        .start_capture_with_config(ScreenCaptureConfig::new("mock-monitor-0"))
        .expect("first start");
    assert_eq!(
        capture.status().restore_token.as_deref(),
        Some("restore-tok-xyz")
    );
    capture.stop_capture().expect("stop first");

    hal.set_restore_token(None);
    capture
        .start_capture_with_config(ScreenCaptureConfig::new("mock-monitor-0"))
        .expect("second start");
    assert_eq!(
        hal.last_config()
            .expect("last config")
            .persist_token
            .as_deref(),
        Some("restore-tok-xyz"),
        "previous portal restore token must be passed to the next session"
    );
    capture.stop_capture().expect("stop second");
}
