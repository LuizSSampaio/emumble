use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::{
    MAX_CHAT_IMAGE_BYTES, contains_image_message, decode_image_data_uri, encode_image_data_uri,
    extract_image_sources, image_message_html, parse_sanitized_to_blocks, sanitize_and_parse,
    sanitize_mumble_html, sniff_image_mime,
};

const PNG_HEADER: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];

fn png_data_uri() -> String {
    encode_image_data_uri("image/png", PNG_HEADER).expect("valid png data uri")
}

#[test]
fn image_helpers_validate_sniff_and_roundtrip_data_uris() {
    assert_eq!(sniff_image_mime(PNG_HEADER), Some("image/png"));
    assert_eq!(
        sniff_image_mime(&[0xff, 0xd8, 0xff, 0xe0]),
        Some("image/jpeg")
    );
    assert_eq!(sniff_image_mime(b"GIF89a123"), Some("image/gif"));
    assert_eq!(
        sniff_image_mime(b"RIFF\x10\x00\x00\x00WEBP"),
        Some("image/webp")
    );
    assert_eq!(sniff_image_mime(b"<svg></svg>"), None);

    let uri = png_data_uri();
    let (mime, decoded) = decode_image_data_uri(&uri).expect("roundtrip");
    assert_eq!(mime, "image/png");
    assert_eq!(decoded, PNG_HEADER);
    assert_eq!(
        image_message_html("image/png", PNG_HEADER).as_deref(),
        Some(format!("<img src=\"{uri}\"/>").as_str())
    );
    assert_eq!(
        decode_image_data_uri("data:image/jpg;base64,/9j/4A==").map(|(m, _)| m),
        Some("image/jpeg")
    );
}

#[test]
fn image_helpers_reject_mismatched_oversized_and_unsafe_payloads() {
    let png_b64 = STANDARD.encode(PNG_HEADER);
    assert!(decode_image_data_uri("data:image/svg+xml;base64,PHN2Zz4=").is_none());
    assert!(decode_image_data_uri("data:text/html;base64,PGgxPmhpPC9oMT4=").is_none());
    assert!(decode_image_data_uri("https://example.org/pixel.png").is_none());
    assert!(decode_image_data_uri(&format!("data:image/png;base64,{png_b64}!")).is_none());
    // Declared PNG but payload is JPEG magic.
    let jpeg_b64 = STANDARD.encode(b"\xff\xd8\xff\xe0jpeg");
    assert!(decode_image_data_uri(&format!("data:image/png;base64,{jpeg_b64}")).is_none());
    // Oversized payload is rejected before decoding.
    let mut huge = vec![0u8; MAX_CHAT_IMAGE_BYTES + 4];
    huge[..4].copy_from_slice(&PNG_HEADER[..4]);
    assert!(encode_image_data_uri("image/png", &huge).is_none());
}

#[test]
fn sanitizer_keeps_only_valid_inline_images_and_strips_remote_or_scripted_ones() {
    let uri = png_data_uri();
    let raw = format!(
        "<p>before <img src=\"{uri}\" onerror=\"boom()\"> after</p>\
         <img src=\"https://evil.test/x.png\">\
         <img src=\"data:image/svg+xml;base64,PHN2Zz4=\">\
         <img src=\"data:image/png;base64,not-valid\">\
         <script>alert(1)</script>"
    );
    let (clean, blocks) = sanitize_and_parse(&raw, true);
    assert_eq!(clean.matches("<img ").count(), 1);
    assert!(clean.contains(&format!("src=\"{uri}\"")));
    assert!(!clean.contains("onerror"));
    assert!(!clean.contains("evil.test"));
    assert!(!clean.contains("svg+xml"));
    assert!(!clean.contains("script"));
    assert_eq!(extract_image_sources(&clean), vec![uri.clone()]);
    assert!(contains_image_message(&clean));
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].spans[0].text, "before  after");
    // Parsing a sanitized image-only message yields no fake text spans.
    assert!(parse_sanitized_to_blocks(&format!("<img src=\"{uri}\"/>")).is_empty());
}

#[test]
fn plain_text_policy_escapes_image_markup_and_never_extracts_images() {
    let uri = png_data_uri();
    let raw = format!("<img src=\"{uri}\">");
    let clean = sanitize_mumble_html(&raw, false);
    assert!(!clean.contains("<img"));
    assert!(extract_image_sources(&clean).is_empty());
    assert!(!contains_image_message(&clean));
}

#[test]
fn image_scanning_handles_quotes_case_whitespace_and_multiple_images() {
    let uri = png_data_uri();
    let html =
        format!("<IMG SRC='{uri}'><img alt=\"x\" src=\"{uri}\"><img src=\"{uri}\" alt=\"y\"/>");
    assert_eq!(
        extract_image_sources(&html),
        vec![uri.clone(), uri.clone(), uri]
    );
}

#[test]
fn gif_inline_images_roundtrip_and_sanitize_for_mumble_messages() {
    let gif = b"GIF89a\x02\x00\x02\x00\x80\x00\x00\xff\x00\x00\x00\xff\x00\x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x02\x00\x02\x00\x00\x02\x02\x84\x51\x00\x3b";
    assert_eq!(sniff_image_mime(gif), Some("image/gif"));
    let uri = encode_image_data_uri("image/gif", gif).expect("gif data uri");
    assert!(uri.starts_with("data:image/gif;base64,"));
    let (mime, decoded) = decode_image_data_uri(&uri).expect("gif roundtrip");
    assert_eq!(mime, "image/gif");
    assert_eq!(decoded, gif);

    let html = image_message_html("image/gif", gif).expect("gif html");
    assert_eq!(html, format!("<img src=\"{uri}\"/>"));
    assert!(contains_image_message(&html));
    assert_eq!(extract_image_sources(&html), vec![uri.clone()]);

    let raw = format!("<p>cat</p><img src=\"{uri}\" onerror=\"boom()\">");
    let (clean, blocks) = sanitize_and_parse(&raw, true);
    assert_eq!(blocks[0].spans[0].text, "cat");
    assert!(!clean.contains("onerror"));
    assert_eq!(extract_image_sources(&clean), vec![uri]);
}
