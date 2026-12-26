//! Synthetic BGRA -> H.264 / VP8 encode -> RGBA8 decode round-trip acceptance tests.

use emumble_media::{
    EncodedVideoPacket, FfmpegVideoDecoder, FfmpegVideoEncoder, VideoCodecKind, VideoDecoder,
    VideoDecoderBackend, VideoEncoder, VideoEncoderBackend, VideoEncoderConfig, VideoEncoderPreset,
};

use super::{
    assert_quadrant_colors, has_annexb_start_code, has_h264_sps_and_pps, make_quadrant_bgra_frame,
};

fn run_roundtrip(
    codec: VideoCodecKind,
    enc_backend: VideoEncoderBackend,
    dec_backend: VideoDecoderBackend,
    width: u32,
    height: u32,
) {
    let config = VideoEncoderConfig::from_preset(
        codec,
        enc_backend,
        VideoEncoderPreset::Custom {
            width,
            height,
            fps: 30,
            bitrate_kbps: 1_500,
        },
        width,
        height,
    )
    .expect("valid encoder config");

    let mut encoder = FfmpegVideoEncoder::new(config).expect("create encoder");
    let mut decoder = FfmpegVideoDecoder::new(codec, dec_backend).expect("create decoder");

    let mut packets: Vec<EncodedVideoPacket> = Vec::new();
    for idx in 0..6u32 {
        let pts_us = u64::from(idx) * 33_333;
        let frame = make_quadrant_bgra_frame(width, height, pts_us, idx);
        packets.extend(encoder.encode(&frame).expect("encode frame"));
    }
    packets.extend(encoder.flush().expect("flush encoder"));

    assert!(!packets.is_empty(), "encoder must emit at least one packet");
    assert!(
        packets[0].is_keyframe,
        "first emitted packet must be a keyframe"
    );
    assert!(
        packets
            .iter()
            .all(|p| !p.data.is_empty() && p.width == width && p.height == height),
        "all emitted packets must be non-empty with matching dimensions"
    );

    if codec == VideoCodecKind::H264 {
        assert!(
            has_annexb_start_code(&packets[0].data),
            "H.264 keyframe must start with Annex-B start code"
        );
        let (has_sps, has_pps) = has_h264_sps_and_pps(&packets[0].data);
        assert!(
            has_sps && has_pps,
            "H.264 keyframe must contain SPS and PPS (has_sps={has_sps}, has_pps={has_pps})"
        );
    }

    let mut decoded_frames = Vec::new();
    for pkt in &packets {
        decoded_frames.extend(
            decoder
                .decode(&pkt.data, pkt.pts_us)
                .expect("decode packet"),
        );
    }
    decoded_frames.extend(decoder.flush().expect("flush decoder"));

    assert_eq!(
        decoded_frames.len(),
        6,
        "expected all 6 encoded frames to decode cleanly"
    );
    for df in &decoded_frames {
        assert_eq!(df.width, width);
        assert_eq!(df.height, height);
        assert_eq!(df.rgba8.len(), (width * height * 4) as usize);
        assert_quadrant_colors(&df.rgba8, width, height);
    }
}

#[test]
fn roundtrip_h264_320x240_auto_and_software() {
    run_roundtrip(
        VideoCodecKind::H264,
        VideoEncoderBackend::Auto,
        VideoDecoderBackend::Auto,
        320,
        240,
    );
    run_roundtrip(
        VideoCodecKind::H264,
        VideoEncoderBackend::Software,
        VideoDecoderBackend::Software,
        320,
        240,
    );
}

#[test]
fn roundtrip_h264_64x64_small_block() {
    run_roundtrip(
        VideoCodecKind::H264,
        VideoEncoderBackend::Auto,
        VideoDecoderBackend::Auto,
        64,
        64,
    );
}

#[test]
fn roundtrip_vp8_320x240_and_64x64() {
    run_roundtrip(
        VideoCodecKind::Vp8,
        VideoEncoderBackend::Auto,
        VideoDecoderBackend::Auto,
        320,
        240,
    );
    run_roundtrip(
        VideoCodecKind::Vp8,
        VideoEncoderBackend::Software,
        VideoDecoderBackend::Software,
        64,
        64,
    );
}
