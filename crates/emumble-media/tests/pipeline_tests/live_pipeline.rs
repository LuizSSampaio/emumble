//! End-to-end headless tests for [`LiveMediaPipeline`] using mock HALs and live FFmpeg/rubato.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_media::{
    CapturedVideoFrame, FfmpegVideoDecoder, FfmpegVideoEncoder, LOOPBACK_CHANNELS,
    LOOPBACK_SAMPLE_RATE_HZ, LiveMediaPipeline, LoopbackCaptureProvider, LoopbackPcmSink,
    LoopbackSourceInfo, MediaPipeline, MediaPipelineState, MockLoopbackHal, MockScreenCaptureHal,
    PixelFormat, ScreenCaptureProvider, SystemAudioCapture, ThumbnailPreview, VideoCodecKind,
    VideoDecoder, VideoDecoderBackend, VideoEncoder, VideoEncoderBackend, VideoEncoderConfig,
    VideoEncoderPreset, current_platform_media_info,
};

fn recv_frame_with_timeout(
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

struct CountingPcmSink {
    frames: AtomicUsize,
    last_len: Mutex<usize>,
}

impl CountingPcmSink {
    fn new() -> Self {
        Self {
            frames: AtomicUsize::new(0),
            last_len: Mutex::new(0),
        }
    }

    fn count(&self) -> usize {
        self.frames.load(Ordering::Acquire)
    }
}

impl LoopbackPcmSink for CountingPcmSink {
    fn on_loopback_pcm(&self, interleaved_48khz_stereo: &[f32], _pts_us: u64, _is_silence: bool) {
        self.frames.fetch_add(1, Ordering::AcqRel);
        *self.last_len.lock().expect("last_len lock") = interleaved_48khz_stereo.len();
    }
}

#[test]
fn live_pipeline_constructs_lazily_and_supports_all_trait_boundaries() {
    let pipeline = Arc::new(LiveMediaPipeline::new());
    assert_eq!(pipeline.pipeline_state(), MediaPipelineState::Idle);
    assert!(!pipeline.loopback_status().active);
    assert_eq!(pipeline.platform_info(), current_platform_media_info());

    let as_media: Arc<dyn MediaPipeline> = pipeline.clone();
    let as_capture: Arc<dyn ScreenCaptureProvider> = pipeline.clone();
    let as_loopback: Arc<dyn LoopbackCaptureProvider> = pipeline.clone();
    let as_sys_audio: Arc<dyn SystemAudioCapture> = pipeline;

    assert_eq!(as_media.pipeline_state(), MediaPipelineState::Idle);
    assert!(!as_sys_audio.loopback_status().active);
    assert!(as_capture.stop_capture().is_ok());
    assert!(as_loopback.stop_loopback().is_ok());
}

#[test]
fn end_to_end_capture_thumbnail_encode_and_decode_rgba8_roundtrip() {
    let cap_hal = Arc::new(MockScreenCaptureHal::new());
    let expected_thumb =
        ThumbnailPreview::new(4, 2, Arc::from(vec![0x33u8; 4 * 2 * 4])).expect("valid thumb");
    cap_hal.set_thumbnail("mock-monitor-0", expected_thumb.clone());
    let lb_hal = Arc::new(MockLoopbackHal::new());

    let pipeline =
        LiveMediaPipeline::with_hals(Arc::clone(&cap_hal) as _, Arc::clone(&lb_hal) as _);

    // Thumbnail grab must work without starting a capture session.
    let thumb = pipeline
        .grab_thumbnail("mock-monitor-0")
        .expect("grab_thumbnail")
        .expect("thumbnail present");
    assert_eq!(thumb, expected_thumb);
    assert_eq!(cap_hal.start_count(), 0);

    // Probing must return non-empty encoder & decoder capabilities without panicking.
    let enc_caps = pipeline.encoder_capabilities();
    let dec_caps = pipeline.decoder_capabilities();
    assert!(
        !enc_caps.is_empty(),
        "encoder capabilities must not be empty"
    );
    assert!(
        !dec_caps.is_empty(),
        "decoder capabilities must not be empty"
    );

    let enc_cfg = VideoEncoderConfig::from_preset(
        VideoCodecKind::H264,
        VideoEncoderBackend::Auto,
        VideoEncoderPreset::Custom {
            width: 128,
            height: 96,
            fps: 30,
            bitrate_kbps: 1_200,
        },
        128,
        96,
    )
    .expect("valid encoder config");
    pipeline
        .configure_encoder(enc_cfg.clone())
        .expect("configure_encoder");
    assert_eq!(pipeline.active_encoder_config(), Some(enc_cfg.clone()));

    let mut rx = pipeline.subscribe_frames().expect("subscribe_frames");
    pipeline
        .start_capture("mock-monitor-0")
        .expect("start_capture");
    assert_eq!(pipeline.pipeline_state(), MediaPipelineState::Encoding);

    // Push synthetic BGRA8 frames (blue=200, green=40, red=20, alpha=255).
    for idx in 0..4u64 {
        let pushed = cap_hal
            .push_solid_bgra_frame("mock-monitor-0", 128, 96, [200, 40, 20, 255], idx * 33_333)
            .expect("push solid bgra frame");
        assert!(pushed);
    }

    let mut standalone_encoder: FfmpegVideoEncoder =
        pipeline.create_encoder(enc_cfg).expect("create_encoder");
    let mut decoder: FfmpegVideoDecoder = pipeline
        .create_decoder(VideoCodecKind::H264, VideoDecoderBackend::Auto)
        .expect("create_decoder");

    pipeline.request_keyframe().expect("request_keyframe");
    let mut packets = Vec::new();
    for idx in 0..4u32 {
        let frame =
            recv_frame_with_timeout(&mut rx, Duration::from_millis(500)).expect("captured frame");
        assert_eq!(frame.meta.format, PixelFormat::Bgra8);
        assert_eq!(frame.meta.width, 128);
        assert_eq!(frame.meta.height, 96);

        if idx == 0 {
            packets.extend(
                pipeline
                    .encode_frame(&frame)
                    .expect("pipeline encode_frame"),
            );
        } else {
            let _ = standalone_encoder
                .encode(&frame)
                .expect("standalone encode");
        }
    }
    packets.extend(pipeline.flush_encoder().expect("flush_encoder"));
    assert!(!packets.is_empty(), "must produce encoded H.264 packets");
    assert!(packets[0].is_keyframe, "first packet must be keyframe");

    let mut decoded = Vec::new();
    for pkt in &packets {
        decoded.extend(decoder.decode(&pkt.data, pkt.pts_us).expect("decode"));
    }
    decoded.extend(decoder.flush().expect("flush decoder"));
    assert!(!decoded.is_empty(), "must decode at least one RGBA8 frame");

    let df = &decoded[0];
    assert_eq!(df.width, 128);
    assert_eq!(df.height, 96);
    assert_eq!(df.rgba8.len(), 128 * 96 * 4);
    // BGRA(200, 40, 20) -> RGBA(R~20, G~40, B~200, A=255)
    let center = ((48 * 128 + 64) * 4) as usize;
    let r = df.rgba8[center];
    let g = df.rgba8[center + 1];
    let b = df.rgba8[center + 2];
    let a = df.rgba8[center + 3];
    assert_eq!(a, 255);
    assert!(
        b > r.saturating_add(80) && b > g.saturating_add(80),
        "expected strong blue channel in RGBA8 output, got R={r} G={g} B={b}"
    );

    pipeline.stop_all().expect("stop_all");
    assert_eq!(pipeline.pipeline_state(), MediaPipelineState::Idle);
}

#[test]
fn end_to_end_loopback_resamples_to_48khz_stereo_and_shuts_down_cleanly() {
    let cap_hal = Arc::new(MockScreenCaptureHal::new());
    let lb_hal = Arc::new(MockLoopbackHal::new());
    lb_hal.add_source(LoopbackSourceInfo {
        id: "mock-44k-mono".to_owned(),
        name: "Mock 44.1 kHz Mono Monitor".to_owned(),
        is_default: true,
        sample_rate_hz: 44_100,
        channels: 1,
        is_monitor: true,
    });

    let pipeline =
        LiveMediaPipeline::with_hals(Arc::clone(&cap_hal) as _, Arc::clone(&lb_hal) as _);
    let sink = Arc::new(CountingPcmSink::new());
    pipeline.set_pcm_sink(Some(Arc::clone(&sink) as _));

    pipeline.start_loopback(None).expect("start_loopback");
    let status = pipeline.loopback_status();
    assert!(status.active);
    assert_eq!(status.sample_rate_hz, LOOPBACK_SAMPLE_RATE_HZ);
    assert_eq!(status.channels, LOOPBACK_CHANNELS);

    for _ in 0..8 {
        assert!(lb_hal.push_sine_wave(44_100, 1, 10, 440.0, 0.35));
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut pulled = Vec::new();
    let mut scratch = vec![0.0f32; 960];
    let mut saw_non_silent = false;
    while Instant::now() < deadline && (pulled.len() < 1920 || !saw_non_silent) {
        let n = pipeline.pull_48khz_stereo(&mut scratch);
        if n > 0 {
            saw_non_silent |= scratch[..n].iter().any(|s| s.abs() > 0.01);
            pulled.extend_from_slice(&scratch[..n]);
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    assert!(
        !pulled.is_empty(),
        "expected resampled 48 kHz stereo PCM samples"
    );
    assert!(
        saw_non_silent,
        "expected non-silent resampled sine wave output"
    );
    assert!(sink.count() >= 1);

    pipeline.set_gain(0.5).expect("set_gain");
    pipeline.set_muted(true);
    assert!(pipeline.loopback_status().muted);
    assert!((pipeline.loopback_status().gain - 0.5).abs() < 1e-5);

    drop(pipeline);
    assert!(lb_hal.active_device_id().is_none());
}
