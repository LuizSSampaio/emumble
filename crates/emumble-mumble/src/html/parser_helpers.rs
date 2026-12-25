//! Low-level HTML tag scanning and entity decoding helpers for the rich-text parser.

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

pub(super) fn tag_name(s: &str) -> String {
    s.split(|c: char| c.is_ascii_whitespace() || c == '/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub(super) fn extract_safe_href(raw_tag: &str) -> Option<String> {
    let mut rest = raw_tag.trim_start();
    let ws_idx = rest.find(|c: char| c.is_ascii_whitespace())?;
    rest = &rest[ws_idx..];
    let mut had_leading_ws = true;

    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if rest.is_empty() {
            break;
        }
        let name_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let attr_name = &rest[..name_end];
        rest = rest[name_end..].trim_start_matches(|c: char| c.is_ascii_whitespace());

        let Some(after_eq) = rest.strip_prefix('=') else {
            if name_end == 0 {
                let ch = rest.chars().next()?;
                rest = &rest[ch.len_utf8()..];
            }
            had_leading_ws = true;
            continue;
        };
        let after_eq = after_eq.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let (value, next_rest, next_ws) = if let Some(quoted) = after_eq.strip_prefix('"') {
            match quoted.find('"') {
                Some(end) => {
                    let rem = &quoted[end + 1..];
                    let ws = rem.bytes().next().is_some_and(|b| b.is_ascii_whitespace());
                    (&quoted[..end], rem, ws)
                }
                None => (quoted, "", false),
            }
        } else if let Some(quoted) = after_eq.strip_prefix('\'') {
            match quoted.find('\'') {
                Some(end) => {
                    let rem = &quoted[end + 1..];
                    let ws = rem.bytes().next().is_some_and(|b| b.is_ascii_whitespace());
                    (&quoted[..end], rem, ws)
                }
                None => (quoted, "", false),
            }
        } else {
            match after_eq.find(|c: char| c.is_ascii_whitespace()) {
                Some(end) => (&after_eq[..end], &after_eq[end..], true),
                None => (after_eq, "", false),
            }
        };

        if had_leading_ws && attr_name.eq_ignore_ascii_case("href") {
            let decoded = decode_entities(value.trim());
            let scheme_ok = ["http://", "https://", "mumble://"].iter().any(|prefix| {
                decoded
                    .get(..prefix.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
            });
            return scheme_ok.then_some(decoded);
        }

        rest = next_rest;
        had_leading_ws = next_ws;
    }
    None
}

pub(super) fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while pos < input.len() {
        let rest = &input[pos..];
        if let Some(amp) = rest.find('&') {
            out.push_str(&rest[..amp]);
            let after = &rest[amp..];
            if let Some(semi) = after.bytes().take(16).position(|b| b == b';')
                && semi > 1
                && let Some(ch) = decode_named_or_numeric(&after[1..semi])
            {
                out.push(ch);
                pos += amp + semi + 1;
                continue;
            }
            out.push('&');
            pos += amp + 1;
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

pub(super) fn decode_named_or_numeric(body: &str) -> Option<char> {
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
