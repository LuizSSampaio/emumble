use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use emumble_vdo::{
    LiveVdoCoordinator, VdoCoordinatorEvent, VdoEncodedVideoFrame, VdoInboundAudioPacket,
    VdoInboundAudioSink, VdoInboundVideoPacket, VdoInboundVideoSink, VdoKeyframeRequestSink,
    VdoPublishRequest, VdoRoomId, VdoSignalingConfig, VdoStreamState, VdoSubscribeRequest,
    VdoVideoCodec, WebRtcMetrics,
};
use tokio::sync::{Notify, broadcast};

#[derive(Default)]
pub struct RecordingVideoSink {
    pub frames: Mutex<Vec<VdoInboundVideoPacket>>,
    pub notify: Notify,
}

impl RecordingVideoSink {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn count_for(&self, stream_id: &str) -> usize {
        self.frames
            .lock()
            .unwrap()
            .iter()
            .filter(|f| f.stream_id == stream_id)
            .count()
    }
}

impl VdoInboundVideoSink for RecordingVideoSink {
    fn on_video_frame(&self, frame: VdoInboundVideoPacket) {
        self.frames.lock().unwrap().push(frame);
        self.notify.notify_waiters();
    }
}

#[derive(Default)]
pub struct RecordingAudioSink {
    pub packets: Mutex<Vec<VdoInboundAudioPacket>>,
    pub notify: Notify,
}

impl RecordingAudioSink {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn count_for(&self, stream_id: &str) -> usize {
        self.packets
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.stream_id == stream_id)
            .count()
    }
}

impl VdoInboundAudioSink for RecordingAudioSink {
    fn on_audio_packet(&self, packet: VdoInboundAudioPacket) {
        self.packets.lock().unwrap().push(packet);
        self.notify.notify_waiters();
    }
}

#[derive(Default)]
pub struct RecordingKeyframeSink {
    pub requests: Mutex<Vec<String>>,
    pub notify: Notify,
}

impl RecordingKeyframeSink {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
}

impl VdoKeyframeRequestSink for RecordingKeyframeSink {
    fn on_keyframe_requested(&self, stream_id: &str) {
        self.requests.lock().unwrap().push(stream_id.to_owned());
        self.notify.notify_waiters();
    }
}

pub fn local_config(url: String) -> VdoSignalingConfig {
    VdoSignalingConfig {
        signaling_url: url,
        ice_servers: Vec::new(),
        connect_timeout_ms: 5_000,
    }
}

pub fn room(name: &str) -> VdoRoomId {
    VdoRoomId::new(name).expect("valid room id")
}

pub fn h264_frame(pts_us: u64, keyframe: bool) -> VdoEncodedVideoFrame {
    let data = if keyframe {
        Bytes::from_static(&[
            0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1f, 0xe9, 0x01, 0x40, 0x7b, 0x20, 0x00,
            0x00, 0x00, 0x01, 0x68, 0xce, 0x3c, 0x80, 0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84,
            0x21, 0xa0, 0x00, 0x11, 0x22,
        ])
    } else {
        Bytes::from_static(&[
            0x00, 0x00, 0x00, 0x01, 0x41, 0x9a, 0x24, 0x6c, 0x00, 0x11, 0x22, 0x33,
        ])
    };
    VdoEncodedVideoFrame {
        codec: VdoVideoCodec::H264,
        data,
        pts_us,
        is_keyframe: keyframe,
        width: 1280,
        height: 720,
        duration_us: 33_333,
    }
}

pub fn vp8_frame(pts_us: u64, keyframe: bool) -> VdoEncodedVideoFrame {
    let data = if keyframe {
        Bytes::from_static(&[
            0x10, 0x00, 0x01, 0x9d, 0x01, 0x2a, 0x80, 0x02, 0xe0, 0x01, 0x00,
        ])
    } else {
        Bytes::from_static(&[0x11, 0x00, 0x02, 0xaa, 0xbb, 0xcc, 0xdd])
    };
    VdoEncodedVideoFrame {
        codec: VdoVideoCodec::Vp8,
        data,
        pts_us,
        is_keyframe: keyframe,
        width: 640,
        height: 480,
        duration_us: 33_333,
    }
}

pub fn opus_packet() -> Bytes {
    Bytes::from_static(&[0xf8, 0xff, 0xfe, 0x11, 0x22, 0x33, 0x44])
}

pub async fn wait_stream_active(
    rx: &mut broadcast::Receiver<VdoCoordinatorEvent>,
    stream_id: &str,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(VdoCoordinatorEvent::StreamUpdated(info)) = rx.recv().await
                && info.stream_id == stream_id
                && info.state == VdoStreamState::Active
            {
                return;
            }
        }
    })
    .await
    .expect("timed out waiting for stream Active");
}

pub async fn wait_metrics(
    rx: &mut broadcast::Receiver<VdoCoordinatorEvent>,
    stream_id: &str,
) -> (WebRtcMetrics, String) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(VdoCoordinatorEvent::MetricsUpdated {
                stream_id: sid,
                metrics,
                ice_state,
            }) = rx.recv().await
                && sid == stream_id
            {
                return (metrics, ice_state);
            }
        }
    })
    .await
    .expect("timed out waiting for MetricsUpdated")
}

pub async fn wait_video_frames(sink: &RecordingVideoSink, stream_id: &str, min_count: usize) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if sink.count_for(stream_id) >= min_count {
                return;
            }
            sink.notify.notified().await;
        }
    })
    .await
    .expect("timed out waiting for inbound video frames");
}

pub async fn wait_audio_packets(sink: &RecordingAudioSink, stream_id: &str, min_count: usize) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if sink.count_for(stream_id) >= min_count {
                return;
            }
            sink.notify.notified().await;
        }
    })
    .await
    .expect("timed out waiting for inbound audio packets");
}

pub fn pub_req(
    room_name: &str,
    stream_id: &str,
    codec: VdoVideoCodec,
    has_audio: bool,
    password: Option<&str>,
) -> VdoPublishRequest {
    VdoPublishRequest {
        room_id: room(room_name),
        stream_id: stream_id.to_owned(),
        label: stream_id.to_owned(),
        channel_id: Some(10),
        has_audio,
        password: password.map(str::to_owned),
        preferred_codec: Some(codec),
    }
}

pub fn sub_req(room_name: &str, stream_id: &str, password: Option<&str>) -> VdoSubscribeRequest {
    VdoSubscribeRequest {
        room_id: room(room_name),
        stream_id: stream_id.to_owned(),
        password: password.map(str::to_owned),
    }
}

pub async fn push_sample_burst(
    coord: &LiveVdoCoordinator,
    codec: VdoVideoCodec,
    count: usize,
    with_audio: bool,
) {
    for i in 0..count {
        let pts = (i as u64) * 33_333;
        let frame = match codec {
            VdoVideoCodec::H264 => h264_frame(pts, i == 0),
            VdoVideoCodec::Vp8 => vp8_frame(pts, i == 0),
            _ => h264_frame(pts, i == 0),
        };
        coord.push_video_frame(frame).unwrap();
        if with_audio {
            coord
                .push_opus_audio(opus_packet(), Duration::from_millis(20))
                .unwrap();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
