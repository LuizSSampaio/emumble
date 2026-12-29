//! Panic-free finite-state parser turning sanitized Mumble HTML into `RichTextBlock`s.

use emumble_core::events::{RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle};

use super::autolink::autolink_text;
use super::parser_helpers::{decode_named_or_numeric, extract_safe_href, find_tag_end, tag_name};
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
                pos += amp + consume_entity(&rest[amp..], &mut parser);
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

fn consume_entity(rest: &str, parser: &mut ParserState) -> usize {
    if let Some(semi) = rest.bytes().take(16).position(|b| b == b';')
        && semi > 1
        && let Some(decoded) = decode_named_or_numeric(&rest[1..semi])
    {
        parser.push_char(decoded);
        return semi + 1;
    }
    parser.push_char('&');
    1
}
