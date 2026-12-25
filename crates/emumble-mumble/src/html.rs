//! HTML sanitization and structured rich-text span parsing for Mumble messages.

mod parser_helpers;
mod rich_text;
mod sanitize;
#[cfg(test)]
mod tests;

pub use rich_text::{parse_sanitized_to_blocks, sanitize_and_parse};
pub use sanitize::sanitize_mumble_html;
