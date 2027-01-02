//! Panic-free finite-state parser and tag/entity helpers for sanitized Mumble HTML.

use emumble_core::events::{RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle};

use super::ALLOWED_URL_SCHEMES;
use super::autolink::autolink_text;
use super::sanitize::sanitize_mumble_html;

const MAX_INLINE_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
enum InlineKind {
    Bold,
    Italic,
    Underline,
    Code,
    Link,
    Span,
}

#[derive(Clone, Debug)]
struct InlineFrame {
    kind: InlineKind,
    link_href: Option<String>,
}

/// Sanitizes `raw` HTML and parses the result into structured [`RichTextBlock`]s.
pub fn sanitize_and_parse(raw: &str, allow_html: bool) -> (String, Vec<RichTextBlock>) {
    let sanitized = sanitize_mumble_html(raw, allow_html);
    let blocks = parse_sanitized_to_blocks(&sanitized);
    (sanitized, blocks)
}

/// Parses sanitized Mumble HTML into structured rich-text blocks without panicking on
/// malformed, truncated, or unclosed tags.
pub fn parse_sanitized_to_blocks(sanitized_html: &str) -> Vec<RichTextBlock> {
    let mut parser = ParserState::default();
    let mut pos = 0;

    while pos < sanitized_html.len() {
        let rest = &sanitized_html[pos..];
        let next_lt = rest.find('<');
        let next_amp = rest.find('&');
        match (next_lt, next_amp) {
            (Some(lt), Some(amp)) if lt < amp => {
                parser.push_text(&rest[..lt]);
                pos += lt + consume_tag(&rest[lt..], &mut parser);
            }
            (Some(lt), None) => {
                parser.push_text(&rest[..lt]);
                pos += lt + consume_tag(&rest[lt..], &mut parser);
            }
            (_, Some(amp)) => {
                parser.push_text(&rest[..amp]);
                let (ch, consumed) = decode_entity_at(&rest[amp..]);
                parser.push_char(ch);
                pos += amp + consumed;
            }
            (None, None) => {
                parser.push_text(rest);
                break;
            }
        }
    }

    parser.finish()
}

#[derive(Default)]
struct ParserState {
    blocks: Vec<RichTextBlock>,
    current_kind: Option<RichTextBlockKind>,
    spans: Vec<RichTextSpan>,
    text: String,
    stack: Vec<InlineFrame>,
}

impl ParserState {
    fn active_style(&self) -> (RichTextStyle, Option<String>) {
        let mut style = RichTextStyle {
            bold: false,
            italic: false,
            underline: false,
            code: self.current_kind == Some(RichTextBlockKind::CodeBlock),
        };
        let mut link_href = None;
        for frame in &self.stack {
            match frame.kind {
                InlineKind::Bold => style.bold = true,
                InlineKind::Italic => style.italic = true,
                InlineKind::Underline => style.underline = true,
                InlineKind::Code => style.code = true,
                InlineKind::Link => {
                    if frame.link_href.is_some() {
                        link_href.clone_from(&frame.link_href);
                    }
                }
                InlineKind::Span => {}
            }
        }
        (style, link_href)
    }

    fn push_text(&mut self, s: &str) {
        if !s.is_empty() {
            self.text.push_str(s);
        }
    }

    fn push_char(&mut self, c: char) {
        self.text.push(c);
    }

    fn flush_span(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        let (style, link_href) = self.active_style();
        if link_href.is_some() || style.code {
            self.push_span(text, style, link_href);
            return;
        }
        for part in autolink_text(&text) {
            self.push_span(part.text, style, part.href);
        }
    }

    fn push_span(&mut self, text: String, style: RichTextStyle, link_href: Option<String>) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.style == style
            && last.link_href == link_href
        {
            last.text.push_str(&text);
            return;
        }
        self.spans.push(RichTextSpan {
            text,
            style,
            link_href,
        });
    }

    fn flush_block(&mut self) {
        self.flush_span();
        if self.spans.is_empty() {
            return;
        }
        let kind = self.current_kind.unwrap_or(RichTextBlockKind::Paragraph);
        let spans = std::mem::take(&mut self.spans);
        self.blocks.push(RichTextBlock { kind, spans });
    }

    fn start_block(&mut self, kind: RichTextBlockKind) {
        self.flush_block();
        self.current_kind = Some(kind);
    }

    fn end_block(&mut self, kind: RichTextBlockKind) {
        self.flush_block();
        if self.current_kind == Some(kind) {
            self.current_kind = None;
        }
    }

    fn line_break(&mut self) {
        let resume_kind = self.current_kind;
        self.flush_block();
        self.blocks.push(RichTextBlock {
            kind: RichTextBlockKind::LineBreak,
            spans: Vec::new(),
        });
        self.current_kind = resume_kind;
    }

    fn push_inline(&mut self, kind: InlineKind, link_href: Option<String>) {
        self.flush_span();
        if self.stack.len() < MAX_INLINE_DEPTH {
            self.stack.push(InlineFrame { kind, link_href });
        }
    }

    fn pop_inline(&mut self, kind: InlineKind) {
        self.flush_span();
        if let Some(idx) = self.stack.iter().rposition(|frame| frame.kind == kind) {
            self.stack.remove(idx);
        }
    }

    fn finish(mut self) -> Vec<RichTextBlock> {
        self.flush_block();
        self.blocks
    }
}

fn consume_tag(rest: &str, parser: &mut ParserState) -> usize {
    let Some(end) = find_tag_end(rest) else {
        parser.push_text(rest);
        return rest.len();
    };
    let inside = rest[1..end].trim();
    if let Some(tag_body) = inside.strip_prefix('/') {
        handle_close_tag(&tag_name(tag_body), parser);
    } else if !inside.is_empty() && !inside.starts_with('!') && !inside.starts_with('?') {
        let trimmed = inside.trim_end_matches('/').trim();
        handle_open_tag(&tag_name(trimmed), trimmed, parser);
    }
    end + 1
}

fn handle_open_tag(name: &str, raw_tag: &str, parser: &mut ParserState) {
    match name {
        "p" => parser.start_block(RichTextBlockKind::Paragraph),
        "blockquote" => parser.start_block(RichTextBlockKind::Quote),
        "pre" => parser.start_block(RichTextBlockKind::CodeBlock),
        "li" => parser.start_block(RichTextBlockKind::ListItem),
        "ul" | "ol" => {
            parser.flush_block();
            parser.current_kind = None;
        }
        "br" => parser.line_break(),
        "b" | "strong" => parser.push_inline(InlineKind::Bold, None),
        "i" | "em" => parser.push_inline(InlineKind::Italic, None),
        "u" => parser.push_inline(InlineKind::Underline, None),
        "code" => parser.push_inline(InlineKind::Code, None),
        "span" => parser.push_inline(InlineKind::Span, None),
        "a" => parser.push_inline(InlineKind::Link, extract_safe_href(raw_tag)),
        _ => {}
    }
}

fn handle_close_tag(name: &str, parser: &mut ParserState) {
    match name {
        "p" => parser.end_block(RichTextBlockKind::Paragraph),
        "blockquote" => parser.end_block(RichTextBlockKind::Quote),
        "pre" => parser.end_block(RichTextBlockKind::CodeBlock),
        "li" => parser.end_block(RichTextBlockKind::ListItem),
        "ul" | "ol" => {
            parser.flush_block();
            parser.current_kind = None;
        }
        "b" | "strong" => parser.pop_inline(InlineKind::Bold),
        "i" | "em" => parser.pop_inline(InlineKind::Italic),
        "u" => parser.pop_inline(InlineKind::Underline),
        "code" => parser.pop_inline(InlineKind::Code),
        "span" => parser.pop_inline(InlineKind::Span),
        "a" => parser.pop_inline(InlineKind::Link),
        _ => {}
    }
}

pub(super) fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate().skip(1) {
        match (quote, b) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Some(idx),
            (None, b'<') => return None,
            _ => {}
        }
    }
    None
}

fn tag_name(s: &str) -> String {
    s.split(|c: char| c.is_ascii_whitespace() || c == '/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub(super) fn extract_attribute(raw_tag: &str, wanted: &str) -> Option<String> {
    let mut rest = raw_tag.trim_start();
    let name_end = rest
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .unwrap_or(rest.len());
    let after_name = rest.get(name_end..)?;
    if !after_name.starts_with(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    rest = after_name;

    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if rest.is_empty() || rest.starts_with('/') || rest.starts_with('>') {
            break;
        }
        let name_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/' || c == '>')
            .unwrap_or(rest.len());
        let attr_name = &rest[..name_end];
        rest = rest[name_end..].trim_start_matches(|c: char| c.is_ascii_whitespace());

        let Some(after_eq) = rest.strip_prefix('=') else {
            if name_end == 0 {
                let Some(ch) = rest.chars().next() else {
                    break;
                };
                rest = &rest[ch.len_utf8()..];
            }
            continue;
        };
        let after_eq = after_eq.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let (value, next_rest) = if let Some(quoted) = after_eq.strip_prefix('"') {
            match quoted.find('"') {
                Some(end) => (&quoted[..end], &quoted[end + 1..]),
                None => (quoted, ""),
            }
        } else if let Some(quoted) = after_eq.strip_prefix('\'') {
            match quoted.find('\'') {
                Some(end) => (&quoted[..end], &quoted[end + 1..]),
                None => (quoted, ""),
            }
        } else {
            match after_eq.find(|c: char| c.is_ascii_whitespace()) {
                Some(end) => (&after_eq[..end], &after_eq[end..]),
                None => (after_eq, ""),
            }
        };

        if attr_name.eq_ignore_ascii_case(wanted) {
            return Some(decode_entities(value.trim()));
        }
        rest = next_rest;
    }
    None
}

fn extract_safe_href(raw_tag: &str) -> Option<String> {
    let decoded = extract_attribute(raw_tag, "href")?;
    let scheme_ok = ALLOWED_URL_SCHEMES.iter().any(|prefix| {
        decoded
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    });
    scheme_ok.then_some(decoded)
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while pos < input.len() {
        let rest = &input[pos..];
        let Some(amp) = rest.find('&') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..amp]);
        let (ch, consumed) = decode_entity_at(&rest[amp..]);
        out.push(ch);
        pos += amp + consumed;
    }
    out
}

fn decode_entity_at(rest: &str) -> (char, usize) {
    if let Some(semi) = rest.bytes().take(16).position(|b| b == b';')
        && semi > 1
        && let Some(ch) = decode_named_or_numeric(&rest[1..semi])
    {
        return (ch, semi + 1);
    }
    ('&', 1)
}

fn decode_named_or_numeric(body: &str) -> Option<char> {
    match body {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00a0}'),
        _ if body.starts_with("#x") || body.starts_with("#X") => {
            u32::from_str_radix(&body[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        _ if body.starts_with('#') => body[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}
