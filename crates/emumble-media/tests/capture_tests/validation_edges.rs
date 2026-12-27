use std::sync::Arc;

use emumble_media::capture::convert::scale_dimensions_fit;
use emumble_media::{
    MediaError, PixelFormat, ScreenCaptureConfig, ThumbnailPreview, VideoCodecKind,
    VideoEncoderBackend, VideoEncoderConfig, VideoEncoderPreset, VideoFrameMeta,
};

#[test]
fn capture_config_pixel_formats_and_thumbnail_validation_edges() {
    let mut cfg = ScreenCaptureConfig::new("monitor-1");
    cfg.persist_token = Some("restore-token".to_owned());
    cfg.validate().expect("valid capture config");

    let mut invalid = ScreenCaptureConfig::new("   ");
    assert!(matches!(
        invalid.validate(),
        Err(MediaError::InvalidParameter(_))
    ));
    invalid = ScreenCaptureConfig::new("bad\nid");
    assert!(invalid.validate().is_err());

    let mut fps = ScreenCaptureConfig::new("monitor-1");
    fps.target_fps = 0;
    assert!(fps.validate().is_err());
    fps.target_fps = 241;
    assert!(fps.validate().is_err());

    let mut token = ScreenCaptureConfig::new("monitor-1");
    for bad in ["", "   ", "bad\nid"] {
        token.persist_token = Some(bad.to_owned());
        assert!(token.validate().is_err(), "persist_token={bad:?}");
    }

    assert!(PixelFormat::Nv12.required_buffer_bytes(3, 4, 3).is_err());
    assert!(PixelFormat::Nv12.required_buffer_bytes(4, 3, 4).is_err());
    assert!(PixelFormat::Nv12.required_buffer_bytes(4, 2, 3).is_err());
    assert_eq!(
        PixelFormat::Nv12.required_buffer_bytes(4, 2, 5).unwrap(),
        15
    );
    assert!(PixelFormat::Bgra8.min_row_stride(0).is_err());
    assert_eq!(PixelFormat::Bgra8.min_row_stride(1920).unwrap(), 7680);
    assert!(VideoFrameMeta::new(0, 2, 0, PixelFormat::Bgra8, 0).is_err());

    assert_eq!(scale_dimensions_fit(0, 1080, 320, 180), (1, 1));
    assert_eq!(scale_dimensions_fit(1920, 1080, 320, 320), (320, 180));
    assert_eq!(scale_dimensions_fit(1080, 1920, 320, 320), (180, 320));
    assert_eq!(scale_dimensions_fit(100, 50, 320, 180), (100, 50));

    assert!(ThumbnailPreview::new(0, 1, Arc::from(Vec::<u8>::new())).is_err());
    assert!(ThumbnailPreview::new(2, 2, Arc::from(vec![0u8; 15])).is_err());
    assert!(ThumbnailPreview::new(2, 2, Arc::from(vec![0u8; 16])).is_ok());

    assert!(VideoEncoderPreset::Source.resolve(16_384, 16_384).is_ok());
    assert!(VideoEncoderPreset::Source.resolve(16_385, 1080).is_err());
    assert!(
        VideoEncoderConfig::from_preset(
            VideoCodecKind::H264,
            VideoEncoderBackend::Auto,
            VideoEncoderPreset::Source,
            1921,
            1080,
        )
        .is_err()
    );
}
