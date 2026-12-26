//! Non-panicking FFmpeg init and encoder/decoder capability probe tests.

use emumble_media::codec::{init_ffmpeg, probe_decoder_capabilities, probe_encoder_capabilities};
use emumble_media::{VideoCodecKind, VideoDecoderBackend, VideoEncoderBackend};

#[test]
fn init_ffmpeg_is_idempotent_and_non_panicking() {
    let handles: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| init_ffmpeg().expect("ffmpeg init should succeed")))
        .collect();
    for handle in handles {
        handle.join().expect("thread should not panic");
    }
}

#[test]
fn probe_capabilities_never_panics_and_finds_software_codecs() {
    let enc_caps = probe_encoder_capabilities();
    assert!(
        !enc_caps.is_empty(),
        "expected at least one probed FFmpeg encoder"
    );

    let has_sw_h264 = enc_caps.iter().any(|cap| {
        cap.codec == VideoCodecKind::H264
            && cap.backend == VideoEncoderBackend::Software
            && cap.available
            && !cap.hardware_accelerated
            && (cap.encoder_name == "libx264" || cap.encoder_name == "libopenh264")
    });
    assert!(
        has_sw_h264,
        "expected libx264 or libopenh264 software H.264 encoder, got: {enc_caps:?}"
    );

    let has_sw_vp8 = enc_caps.iter().any(|cap| {
        cap.codec == VideoCodecKind::Vp8
            && cap.backend == VideoEncoderBackend::Software
            && cap.available
            && cap.encoder_name == "libvpx"
    });
    assert!(
        has_sw_vp8,
        "expected libvpx software VP8 encoder, got: {enc_caps:?}"
    );

    for cap in &enc_caps {
        assert_eq!(cap.hardware_accelerated, cap.backend.is_hardware());
        assert!(!cap.encoder_name.is_empty());
    }

    let dec_caps = probe_decoder_capabilities();
    assert!(
        dec_caps
            .iter()
            .any(|&(c, b, avail)| c == VideoCodecKind::H264
                && b == VideoDecoderBackend::Software
                && avail),
        "expected software H.264 decoder to be available: {dec_caps:?}"
    );
    assert!(
        dec_caps
            .iter()
            .any(|&(c, b, avail)| c == VideoCodecKind::Vp8
                && b == VideoDecoderBackend::Software
                && avail),
        "expected software VP8 decoder to be available: {dec_caps:?}"
    );
}
