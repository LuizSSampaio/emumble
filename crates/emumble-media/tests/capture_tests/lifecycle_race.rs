//! Regression tests for `LiveScreenCapture` start/stop/drop lifecycle races.

use std::sync::Arc;
use std::time::Duration;

use emumble_media::{LiveScreenCapture, MockScreenCaptureHal, ScreenCaptureProvider};

#[test]
fn immediate_start_stop_capture_never_deadlocks() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let cap = LiveScreenCapture::new(hal);

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..50 {
            cap.start_capture("mock-monitor-0").expect("start_capture");
            cap.stop_capture().expect("stop_capture");
        }
        let _ = done_tx.send(());
    });

    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("deadlock in immediate start_capture -> stop_capture");
}

#[test]
fn immediate_start_drop_capture_never_deadlocks() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..50 {
            let cap = LiveScreenCapture::new(Arc::clone(&hal) as _);
            cap.start_capture("mock-monitor-0").expect("start_capture");
            drop(cap);
        }
        let _ = done_tx.send(());
    });

    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("deadlock in immediate start_capture -> drop");
}

#[tokio::test]
async fn start_and_stop_inside_active_tokio_runtime_does_not_panic() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let cap = Arc::new(LiveScreenCapture::new(Arc::clone(&hal) as _));

    cap.start_capture("mock-monitor-0")
        .expect("start inside tokio");
    hal.push_solid_bgra_frame("mock-monitor-0", 32, 18, [1, 2, 3, 255], 0)
        .expect("push frame");
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(cap.is_capturing());
    cap.stop_capture().expect("stop inside tokio");
    assert!(!cap.is_capturing());
}

#[test]
fn concurrent_start_stop_calls_never_orphan_workers() {
    let hal = Arc::new(MockScreenCaptureHal::new());
    let cap = Arc::new(LiveScreenCapture::new(hal));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let cap = Arc::clone(&cap);
        handles.push(std::thread::spawn(move || {
            for _ in 0..20 {
                cap.start_capture("mock-monitor-0")
                    .expect("concurrent start");
                cap.stop_capture().expect("concurrent stop");
            }
        }));
    }
    for h in handles {
        h.join().expect("concurrent lifecycle thread panicked");
    }
    cap.stop_capture().expect("final stop");
    assert!(!cap.is_capturing());
}
