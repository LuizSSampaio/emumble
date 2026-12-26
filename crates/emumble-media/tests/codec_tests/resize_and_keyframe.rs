//! Tests for on-demand PLI/FIR keyframes and clean mid-stream encoder resize.

use emumble_media::{
    EncodedVideoPacket, FfmpegVideoDecoder, FfmpegVideoEncoder, VideoCodecKind, VideoDecoder,
    VideoDecoderBackend, VideoEncoder, VideoEncoderBackend, VideoEncoderConfig, VideoEncoderPreset,
};

use super::{
    assert_quadrant_colors, has_annexb_start_code, has_h264_sps_and_pps, make_quadrant_bgra_frame,
};

fn build_config(codec: VideoCodecKind, width: u32, height: u32) -> VideoEncoderConfig {
    let mut config = VideoEncoderConfig::from_preset(
        codec,
        VideoEncoderBackend::Auto,
        VideoEncoderPreset::Custom {
            width,
            height,
            fps: 30,
            bitrate_kbps: 1_500,
        },
        width,
        height,
    )
    .expect("valid config");
    config.keyframe_interval_secs = 20;
    config
}

#[test]
fn request_keyframe_forces_intra_frame_with_headers() {
    for codec in [VideoCodecKind::H264, VideoCodecKind::Vp8] {
        let mut encoder =
            FfmpegVideoEncoder::new(build_config(codec, 320, 240)).expect("open encoder");

        let mut packets = Vec::new();
        for idx in 0..8u32 {
            if idx == 5 {
                encoder.request_keyframe();
            }
            let frame = make_quadrant_bgra_frame(320, 240, u64::from(idx) * 33_333, idx);
            let emitted = encoder.encode(&frame).expect("encode frame");
            packets.extend(emitted);
        }
        packets.extend(encoder.flush().expect("flush encoder"));

        assert_eq!(packets.len(), 8);
        assert!(packets[0].is_keyframe, "initial frame must be keyframe");
        assert!(
            packets[5].is_keyframe,
            "frame 5 after request_keyframe() must be keyframe for {codec:?}"
        );
        if codec == VideoCodecKind::H264 {
            assert!(has_annexb_start_code(&packets[5].data));
            let (has_sps, has_pps) = has_h264_sps_and_pps(&packets[5].data);
            assert!(
                has_sps && has_pps,
                "forced H.264 keyframe must include SPS and PPS"
            );
        }
    }
}

#[test]
fn mid_stream_resize_320x240_to_192x144_roundtrips_cleanly() {
    for codec in [VideoCodecKind::H264, VideoCodecKind::Vp8] {
        let mut encoder =
            FfmpegVideoEncoder::new(build_config(codec, 320, 240)).expect("open encoder");
        let mut decoder =
            FfmpegVideoDecoder::new(codec, VideoDecoderBackend::Auto).expect("open decoder");

        let mut packets: Vec<EncodedVideoPacket> = Vec::new();
        for idx in 0..3u32 {
            let frame = make_quadrant_bgra_frame(320, 240, u64::from(idx) * 33_333, idx);
            packets.extend(encoder.encode(&frame).expect("encode 320x240"));
        }
        for idx in 3..6u32 {
            let frame = make_quadrant_bgra_frame(192, 144, u64::from(idx) * 33_333, idx);
            packets.extend(encoder.encode(&frame).expect("encode 192x144"));
        }
        packets.extend(encoder.flush().expect("flush encoder"));

        let small_pkts: Vec<_> = packets
            .iter()
            .filter(|p| p.width == 192 && p.height == 144)
            .collect();
        assert_eq!(small_pkts.len(), 3, "expected 3 packets at 192x144");
        assert!(
            small_pkts[0].is_keyframe,
            "first packet after mid-stream resize must be a keyframe"
        );
        assert_eq!(encoder.active_config().width, 192);
        assert_eq!(encoder.active_config().height, 144);

        let mut decoded = Vec::new();
        for pkt in &packets {
            decoded.extend(decoder.decode(&pkt.data, pkt.pts_us).expect("decode"));
        }
        decoded.extend(decoder.flush().expect("flush decoder"));

        assert_eq!(decoded.len(), 6);
        for (idx, df) in decoded.iter().enumerate() {
            let (exp_w, exp_h) = if idx < 3 { (320, 240) } else { (192, 144) };
            assert_eq!((df.width, df.height), (exp_w, exp_h));
            assert_quadrant_colors(&df.rgba8, exp_w, exp_h);
        }
    }
}

#[test]
fn reconfigure_updates_dimensions_and_bitrate() {
    let mut encoder =
        FfmpegVideoEncoder::new(build_config(VideoCodecKind::H264, 320, 240)).expect("open");
    let mut initial_pkts = Vec::new();
    for idx in 0..3u32 {
        let frame = make_quadrant_bgra_frame(320, 240, u64::from(idx) * 33_333, idx);
        initial_pkts.extend(encoder.encode(&frame).expect("encode initial"));
    }
    assert!(
        !initial_pkts.is_empty(),
        "expected packets across initial 320x240 frames"
    );

    let mut next_cfg = build_config(VideoCodecKind::H264, 192, 144);
    next_cfg.bitrate_kbps = 900;
    encoder.reconfigure(next_cfg).expect("reconfigure");
    assert_eq!(encoder.active_config().width, 192);
    assert_eq!(encoder.active_config().bitrate_kbps, 900);

    let mut pkts = Vec::new();
    for idx in 3..6u32 {
        let frame = make_quadrant_bgra_frame(192, 144, u64::from(idx) * 33_333, idx);
        pkts.extend(encoder.encode(&frame).expect("encode after reconfigure"));
    }
    pkts.extend(encoder.flush().expect("flush after reconfigure"));
    assert!(!pkts.is_empty());
    assert!(pkts[0].is_keyframe);
    assert_eq!((pkts[0].width, pkts[0].height), (192, 144));
}

#[test]
fn invalid_resize_preserves_existing_encoder_state() {
    let mut encoder =
        FfmpegVideoEncoder::new(build_config(VideoCodecKind::H264, 320, 240)).expect("open");
    let mut initial_pkts = Vec::new();
    for idx in 0..3u32 {
        let frame = make_quadrant_bgra_frame(320, 240, u64::from(idx) * 33_333, idx);
        initial_pkts.extend(encoder.encode(&frame).expect("encode initial"));
    }
    assert!(
        !initial_pkts.is_empty(),
        "expected packets across initial 320x240 frames"
    );

    let frame_1x1 = make_quadrant_bgra_frame(1, 1, 100_000, 3);
    assert!(
        encoder.encode(&frame_1x1).is_err(),
        "1x1 resize must return Err"
    );

    let mut after_pkts = Vec::new();
    for idx in 4..7u32 {
        let frame = make_quadrant_bgra_frame(320, 240, u64::from(idx) * 33_333, idx);
        after_pkts.extend(
            encoder
                .encode(&frame)
                .expect("encoder must remain usable after failed resize"),
        );
    }
    after_pkts.extend(encoder.flush().expect("flush after failed resize"));
    assert!(!after_pkts.is_empty());
    assert!(
        after_pkts.iter().all(|p| p.width == 320 && p.height == 240),
        "remaining packets must keep 320x240 geometry"
    );
}
