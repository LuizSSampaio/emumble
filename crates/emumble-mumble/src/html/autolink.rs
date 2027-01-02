//! Bare URL detection for plain-text rich-text spans.

use super::ALLOWED_URL_SCHEMES;

/// One text piece from [`autolink_text`], with a link target when it is a URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutolinkPart {
    pub text: String,
    pub href: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UrlKind {
    Scheme,
    Www,
}

impl UrlKind {
    fn match_prefix(s: &str) -> Option<(Self, &'static str)> {
        for prefix in ALLOWED_URL_SCHEMES {
            if s.get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            {
                return Some((Self::Scheme, prefix));
            }
        }
        let www = "www.";
        if s.get(..www.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(www))
        {
            return Some((Self::Www, www));
        }
        None
    }
}

/// Splits plain text into alternating plain and clickable URL pieces.
pub fn autolink_text(text: &str) -> Vec<AutolinkPart> {
    let mut parts = Vec::new();
    let mut pos = 0;
    let mut plain_start = 0;

    while pos < text.len() {
        let ch = text[pos..].chars().next().expect("char boundary");
        if is_url_boundary(text, pos)
            && let Some((len, href)) = match_url_at(&text[pos..])
        {
            if pos > plain_start {
                parts.push(AutolinkPart {
                    text: text[plain_start..pos].to_owned(),
                    href: None,
                });
            }
            parts.push(AutolinkPart {
                text: text[pos..pos + len].to_owned(),
                href: Some(href),
            });
            pos += len;
            plain_start = pos;
            continue;
        }
        pos += ch.len_utf8();
    }
    if plain_start < text.len() {
        parts.push(AutolinkPart {
            text: text[plain_start..].to_owned(),
            href: None,
        });
    }
    parts
}

fn is_url_boundary(text: &str, pos: usize) -> bool {
    text[..pos]
        .chars()
        .next_back()
        .is_none_or(|prev| !(prev.is_alphanumeric() || matches!(prev, '_' | '.' | '-')))
}

fn match_url_at(slice: &str) -> Option<(usize, String)> {
    let (kind, prefix) = UrlKind::match_prefix(slice)?;
    let content_start = prefix.len();
    let next = slice[content_start..].chars().next()?;
    if next.is_whitespace() || next.is_control() || is_url_terminator(next) {
        return None;
    }

    let rest = &slice[content_start..];
    let raw_len = rest
        .char_indices()
        .find(|&(_, ch)| ch.is_whitespace() || ch.is_control() || is_url_terminator(ch))
        .map_or(slice.len(), |(idx, _)| content_start + idx);
    let candidate = trim_trailing_punctuation(&slice[..raw_len]);
    if candidate.len() <= content_start
        || !candidate
            .get(..content_start)
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    {
        return None;
    }

    let after_prefix = &candidate[content_start..];
    let authority = if kind == UrlKind::Www {
        candidate
    } else {
        after_prefix
    };
    let host_end = authority.find(['/', '?', '#']).unwrap_or(authority.len());
    if !valid_host(&authority[..host_end]) {
        return None;
    }

    let href = match kind {
        UrlKind::Www => format!("https://{candidate}"),
        UrlKind::Scheme => candidate.to_owned(),
    };
    Some((candidate.len(), href))
}

fn is_url_terminator(ch: char) -> bool {
    matches!(
        ch,
        '<' | '>' | '"' | '\'' | '`' | '|' | '\\' | '^' | '{' | '}'
    )
}

fn trim_trailing_punctuation(s: &str) -> &str {
    let (mut open_paren, mut close_paren, mut open_bracket, mut close_bracket) = (0, 0, 0, 0);
    for ch in s.chars() {
        match ch {
            '(' => open_paren += 1,
            ')' => close_paren += 1,
            '[' => open_bracket += 1,
            ']' => close_bracket += 1,
            _ => {}
        }
    }

    let mut end = s.len();
    while end > 0 {
        let ch = s[..end].chars().next_back().expect("non-empty prefix");
        let trim = match ch {
            '.' | ',' | ';' | ':' | '!' | '?' | '\u{2026}' | '\u{201d}' | '\u{2019}'
            | '\u{00bb}' => true,
            ')' => close_paren > open_paren,
            ']' => close_bracket > open_bracket,
            _ => false,
        };
        if !trim {
            break;
        }
        match ch {
            ')' => close_paren -= 1,
            ']' => close_bracket -= 1,
            _ => {}
        }
        end -= ch.len_utf8();
    }
    &s[..end]
}

fn valid_host(host: &str) -> bool {
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let mut has_alnum = false;
    for ch in host.chars() {
        if ch.is_alphanumeric() {
            has_alnum = true;
        } else if !matches!(ch, '-' | '.' | '_' | ':' | '@' | '[' | ']' | '%') {
            return false;
        }
    }
    has_alnum
}
