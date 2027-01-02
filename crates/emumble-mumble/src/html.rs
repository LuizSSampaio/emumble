//! HTML sanitization and structured rich-text span parsing for Mumble messages.

mod autolink;
#[cfg(test)]
mod autolink_tests;
#[cfg(test)]
mod image_tests;
mod rich_text;
mod sanitize;
#[cfg(test)]
mod tests;

pub(super) const ALLOWED_URL_SCHEMES: [&str; 3] = ["http://", "https://", "mumble://"];

pub use autolink::{AutolinkPart, autolink_text};
pub use rich_text::{parse_sanitized_to_blocks, sanitize_and_parse};
pub use sanitize::{
    MAX_CHAT_IMAGE_BYTES, SUPPORTED_IMAGE_MIMES, contains_image_message, decode_image_data_uri,
    encode_image_data_uri, extract_image_sources, image_message_html, sanitize_mumble_html,
    sniff_image_mime,
};
