//! Unit tests for [`StubVdoCoordinator`] and dyn-compatible [`VdoCoordinator`] dispatch.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use emumble_core::error::EmumbleError;
use emumble_core::events::UiWaker;

use super::{
    BoxFuture, StreamAnnouncement, StubVdoCoordinator, VdoCoordinator, VdoError, VdoIceServer,
    VdoPublishRequest, VdoRoomId, VdoSignalingConfig, VdoSignalingState, VdoStreamInfo,
    VdoSubscribeRequest, WebRtcMetrics,
};

struct CountingWaker(AtomicUsize);

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct MinimalM1Coordinator;

impl VdoCoordinator for MinimalM1Coordinator {
    fn start_publish(
        &self,
        _stream_id: String,
        _label: String,
    ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>> {
        Box::pin(async { Err(VdoError::Unimplemented("start_publish").into()) })
    }

    fn stop_publish(&self, _stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async { Err(VdoError::Unimplemented("stop_publish").into()) })
    }

    fn subscribe(
        &self,
        _stream_id: String,
        _password: Option<String>,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async { Err(VdoError::Unimplemented("subscribe").into()) })
    }

    fn metrics(&self, _stream_id: &str) -> Option<WebRtcMetrics> {
        None
    }
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn stub_reports_no_metrics() {
    let coordinator = StubVdoCoordinator::new();
    assert!(coordinator.metrics("stream-1").is_none());
}

#[tokio::test]
async fn stub_operations_return_vdo_error() {
    let coordinator = StubVdoCoordinator::new();
    let err = coordinator
        .start_publish("stream-1".to_owned(), "Screen".to_owned())
        .await
        .expect_err("stub start_publish must return Err");
    assert!(matches!(err, EmumbleError::Vdo(_)));

    let err = coordinator
        .subscribe("stream-1".to_owned(), Some("secret".to_owned()))
        .await
        .expect_err("stub subscribe must return Err");
    assert!(matches!(err, EmumbleError::Vdo(_)));
}

#[tokio::test]
async fn stub_validation_precedes_unimplemented() {
    let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let coord = StubVdoCoordinator::with_waker(waker.clone());
    let room = VdoRoomId::parse("room-1").unwrap();

    let err = coord
        .start_publish("bad/id".to_owned(), "Screen".to_owned())
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord
        .start_publish("stream-1".to_owned(), "   ".to_owned())
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord.stop_publish("".to_owned()).await.unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord
        .subscribe("stream-1".to_owned(), Some(String::new()))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord
        .join_room(
            VdoSignalingConfig {
                signaling_url: "http://bad".to_owned(),
                ..VdoSignalingConfig::default()
            },
            room.clone(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord
        .start_publish_request(VdoPublishRequest {
            room_id: room.clone(),
            stream_id: "stream-1".to_owned(),
            label: "   ".to_owned(),
            channel_id: None,
            has_audio: false,
            password: None,
            preferred_codec: None,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord
        .subscribe_request(VdoSubscribeRequest {
            room_id: room.clone(),
            stream_id: "bad id".to_owned(),
            password: None,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    let err = coord.unsubscribe("bad.id".to_owned()).await.unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

    // Valid calls return unimplemented.
    let err = coord.stop_publish("stream-1".to_owned()).await.unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
    let err = coord
        .join_room(VdoSignalingConfig::default(), room.clone())
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
    let err = coord.leave_room(room).await.unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
    let err = coord.disconnect().await.unwrap_err();
    assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));

    assert_eq!(waker.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn dyn_vdo_coordinator_send_sync_and_tokio_dispatch() {
    assert_send_sync::<VdoRoomId>();
    assert_send_sync::<VdoStreamInfo>();
    assert_send_sync::<VdoSignalingConfig>();
    assert_send_sync::<VdoIceServer>();
    assert_send_sync::<VdoPublishRequest>();
    assert_send_sync::<VdoSubscribeRequest>();
    assert_send_sync::<StubVdoCoordinator>();
    assert_send_sync::<Arc<dyn VdoCoordinator>>();

    let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let stub = Arc::new(StubVdoCoordinator::with_waker(waker.clone()));
    let rx = stub.subscribe_signaling_state();
    assert_eq!(*rx.borrow(), VdoSignalingState::Disconnected);
    assert_eq!(stub.signaling_state(), VdoSignalingState::Disconnected);
    assert!(stub.active_streams().is_empty());

    let coord: Arc<dyn VdoCoordinator> = stub;
    let handle = tokio::spawn(async move { coord.stop_publish("stream-1".to_owned()).await });
    let err = handle.await.expect("task joined").expect_err("returns err");
    assert!(matches!(err, EmumbleError::Vdo(_)));
    assert_eq!(waker.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn minimal_m1_implementor_uses_defaults() {
    let minimal = MinimalM1Coordinator;
    let coord: &dyn VdoCoordinator = &minimal;
    let room = VdoRoomId::parse("room-1").unwrap();
    assert_eq!(coord.signaling_state(), VdoSignalingState::Disconnected);
    assert!(coord.active_streams().is_empty());
    assert!(matches!(
        coord
            .join_room(VdoSignalingConfig::default(), room.clone())
            .await
            .unwrap_err(),
        EmumbleError::Vdo(_)
    ));
    assert!(matches!(
        coord.leave_room(room.clone()).await.unwrap_err(),
        EmumbleError::Vdo(_)
    ));
    assert!(matches!(
        coord
            .start_publish_request(VdoPublishRequest {
                room_id: room.clone(),
                stream_id: "s1".to_owned(),
                label: "Screen".to_owned(),
                channel_id: None,
                has_audio: false,
                password: None,
                preferred_codec: None,
            })
            .await
            .unwrap_err(),
        EmumbleError::Vdo(_)
    ));
    assert!(matches!(
        coord
            .subscribe_request(VdoSubscribeRequest {
                room_id: room,
                stream_id: "s1".to_owned(),
                password: None,
            })
            .await
            .unwrap_err(),
        EmumbleError::Vdo(_)
    ));
    assert!(matches!(
        coord.unsubscribe("s1".to_owned()).await.unwrap_err(),
        EmumbleError::Vdo(_)
    ));
    assert!(matches!(
        coord.disconnect().await.unwrap_err(),
        EmumbleError::Vdo(_)
    ));
}
