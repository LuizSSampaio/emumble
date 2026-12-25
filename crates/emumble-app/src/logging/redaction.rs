//! Secret, URL, and PEM block redaction helpers for structured logs.

use std::fmt;

use super::REDACTED;

/// Placeholder substituted for redacted PEM blocks.
const REDACTED_PEM: &str = "[REDACTED PEM BLOCK]";

/// Sensitive URL query/fragment parameter names compared case-insensitively.
const SENSITIVE_URL_KEYS: &[&str] = &[
    "password",
    "pass",
    "pwd",
    "token",
    "access_token",
    "refresh_token",
    "auth",
    "secret",
    "key",
    "apikey",
    "api_key",
    "room_password",
    "sig",
    "signature",
    "credential",
    "credentials",
];

/// Redacts any secret string to [`REDACTED`].
pub fn redact_secret(_value: &str) -> &'static str {
    REDACTED
}

/// Redacts an optional secret string while preserving presence (`Some` vs `None`).
pub fn redact_opt(value: Option<&str>) -> Option<&'static str> {
    value.map(|_| REDACTED)
}

/// Wrapper type whose [`fmt::Debug`] and [`fmt::Display`] always emit [`REDACTED`].
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

fn is_sensitive_url_key(key: &str) -> bool {
    SENSITIVE_URL_KEYS
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn redact_kv_segment(segment: &str, out: &mut String) {
    let mut start = 0;
    for (idx, ch) in segment.char_indices() {
        if ch == '&' || ch == ';' {
            redact_single_param(&segment[start..idx], out);
            out.push(ch);
            start = idx + ch.len_utf8();
        }
    }
    redact_single_param(&segment[start..], out);
}

fn redact_single_param(param: &str, out: &mut String) {
    if let Some((key, _value)) = param.split_once('=')
        && is_sensitive_url_key(key)
    {
        out.push_str(key);
        out.push('=');
        out.push_str(REDACTED);
        return;
    }
    out.push_str(param);
}

/// Redacts URL userinfo (`user[:pass]@`, including IPv6 hosts) and sensitive query/fragment keys.
pub fn redact_url(url: &str) -> String {
    let scheme_end = url.find("://").map_or(0, |pos| pos + 3);
    let after_scheme = &url[scheme_end..];
    let authority_len = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_len];
    let tail = &after_scheme[authority_len..];

    let mut out = String::with_capacity(url.len());
    out.push_str(&url[..scheme_end]);

    if let Some(at_pos) = authority.rfind('@') {
        out.push_str(REDACTED);
        out.push('@');
        out.push_str(&authority[at_pos + 1..]);
    } else {
        out.push_str(authority);
    }

    let (before_frag, fragment) = match tail.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (tail, None),
    };

    if let Some((path, query)) = before_frag.split_once('?') {
        out.push_str(path);
        out.push('?');
        redact_kv_segment(query, &mut out);
    } else {
        out.push_str(before_frag);
    }

    if let Some(frag) = fragment {
        out.push('#');
        if let Some((frag_path, frag_query)) = frag.split_once('?') {
            out.push_str(frag_path);
            out.push('?');
            redact_kv_segment(frag_query, &mut out);
        } else {
            redact_kv_segment(frag, &mut out);
        }
    }

    out
}

/// Redacts closed `-----BEGIN ...-----`..`-----END ...-----` PEM blocks and unclosed `BEGIN` tails.
pub fn redact_pem(input: &str) -> String {
    const BEGIN_MARKER: &str = "-----BEGIN ";
    const END_MARKER: &str = "-----END ";

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(BEGIN_MARKER) {
        out.push_str(&rest[..start]);
        out.push_str(REDACTED_PEM);
        let after_begin = &rest[start + BEGIN_MARKER.len()..];
        if let Some(end_rel) = after_begin.find(END_MARKER) {
            let after_end_marker = &after_begin[end_rel + END_MARKER.len()..];
            if let Some(close_rel) = after_end_marker.find("-----") {
                rest = &after_end_marker[close_rel + 5..];
                continue;
            }
        }
        return out;
    }
    out.push_str(rest);
    out
}
