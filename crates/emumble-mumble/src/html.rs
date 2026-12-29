//! HTML sanitization and structured rich-text span parsing for Mumble messages.

mod autolink;
#[cfg(test)]
mod autolink_tests;
mod image;
#[cfg(test)]
mod image_tests;
mod parser_helpers;
mod rich_text;
mod sanitize;
#[cfg(test)]
mod tests;

pub use autolink::{AutolinkPart, autolink_text};
pub use image::{
    MAX_CHAT_IMAGE_BYTES, SUPPORTED_IMAGE_MIMES, contains_image_message, decode_image_data_uri,
    encode_image_data_uri, extract_image_sources, image_message_html, sniff_image_mime,
};
pub use rich_text::{parse_sanitized_to_blocks, sanitize_and_parse};
pub use sanitize::sanitize_mumble_html;
