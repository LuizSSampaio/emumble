use super::{AutolinkPart, autolink_text, parse_sanitized_to_blocks, sanitize_and_parse};
use emumble_core::events::{RichTextBlockKind, RichTextSpan};

fn part(text: &str, href: Option<&str>) -> AutolinkPart {
    AutolinkPart {
        text: text.to_owned(),
        href: href.map(str::to_owned),
    }
}

fn linked_texts(spans: &[RichTextSpan]) -> Vec<(&str, &str)> {
    spans
        .iter()
        .filter_map(|span| {
            span.link_href
                .as_deref()
                .map(|href| (span.text.as_str(), href))
        })
        .collect()
}

#[test]
fn bare_http_https_and_mumble_urls_are_split_into_clickable_parts() {
    let parts = autolink_text(
        "see https://example.com/a?x=1&y=2 and http://localhost:8080 ok, \
         mumble://voice.example/Lobby",
    );
    assert_eq!(
        parts,
        vec![
            part("see ", None),
            part(
                "https://example.com/a?x=1&y=2",
                Some("https://example.com/a?x=1&y=2")
            ),
            part(" and ", None),
            part("http://localhost:8080", Some("http://localhost:8080")),
            part(" ok, ", None),
            part(
                "mumble://voice.example/Lobby",
                Some("mumble://voice.example/Lobby")
            ),
        ]
    );
}

#[test]
fn plain_text_and_html_messages_autolink_without_changing_symbols() {
    let (_, blocks) = sanitize_and_parse("Visit https://example.com/docs.", true);
    assert_eq!(
        blocks[0].spans,
        vec![
            RichTextSpan {
                text: "Visit ".to_owned(),
                style: Default::default(),
                link_href: None,
            },
            RichTextSpan {
                text: "https://example.com/docs".to_owned(),
                style: Default::default(),
                link_href: Some("https://example.com/docs".to_owned()),
            },
            RichTextSpan {
                text: ".".to_owned(),
                style: Default::default(),
                link_href: None,
            },
        ]
    );

    let (_, plain_blocks) = sanitize_and_parse("check https://example.com/?a=1&b=2 <tag>", false);
    assert_eq!(
        linked_texts(&plain_blocks[0].spans),
        vec![(
            "https://example.com/?a=1&b=2",
            "https://example.com/?a=1&b=2"
        )]
    );
    let joined: String = plain_blocks[0]
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(joined, "check https://example.com/?a=1&b=2 <tag>");
}

#[test]
fn www_urls_get_https_hrefs_and_unsafe_or_embedded_schemes_are_ignored() {
    assert_eq!(
        autolink_text("www.example.com/path"),
        vec![part(
            "www.example.com/path",
            Some("https://www.example.com/path")
        )]
    );
    assert_eq!(
        autolink_text("WWW.Example.COM"),
        vec![part("WWW.Example.COM", Some("https://WWW.Example.COM"))]
    );

    for text in [
        "ftp://example.com",
        "javascript:alert(1)",
        "mailto:user@example.com",
        "awww.example.com",
        "foohttps://example.com",
        "http://",
        "https://...",
        "www.",
    ] {
        assert!(
            autolink_text(text).iter().all(|part| part.href.is_none()),
            "should not autolink {text:?}: {:?}",
            autolink_text(text)
        );
    }
}

#[test]
fn trailing_punctuation_is_trimmed_while_balanced_parentheses_survive() {
    let cases = [
        (
            "See (https://example.com/a).",
            "https://example.com/a",
            "See (",
            ").",
        ),
        (
            "https://en.wikipedia.org/wiki/Rust_(programming_language).",
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
            "",
            ".",
        ),
        (
            "https://example.com/path, next",
            "https://example.com/path",
            "",
            ", next",
        ),
        (
            "https://example.com/foo)",
            "https://example.com/foo",
            "",
            ")",
        ),
        ("<https://example.com>", "https://example.com", "<", ">"),
        (
            "\u{201c}https://example.com\u{201d}",
            "https://example.com",
            "\u{201c}",
            "\u{201d}",
        ),
    ];
    for (input, expected_link, expected_before, expected_after) in cases {
        let parts = autolink_text(input);
        let linked: Vec<_> = parts
            .iter()
            .filter_map(|part| part.href.as_deref().map(|href| (part.text.as_str(), href)))
            .collect();
        assert_eq!(linked, vec![(expected_link, expected_link)], "{input:?}");
        let before: String = parts
            .iter()
            .filter(|part| part.href.is_none())
            .map(|part| part.text.as_str())
            .collect::<Vec<_>>()
            .concat();
        assert!(before.starts_with(expected_before), "{input:?}: {before:?}");
        assert!(before.ends_with(expected_after), "{input:?}: {before:?}");
    }
}

#[test]
fn multiple_urls_and_code_spans_are_handled_safely() {
    let (_, blocks) = sanitize_and_parse(
        "<p>a https://one.test b http://two.test c</p>\
         <pre>https://code.test</pre>\
         <p><code>https://inline.test</code></p>",
        true,
    );
    assert_eq!(blocks.len(), 3);
    assert_eq!(
        linked_texts(&blocks[0].spans),
        vec![
            ("https://one.test", "https://one.test"),
            ("http://two.test", "http://two.test"),
        ]
    );
    assert_eq!(blocks[1].kind, RichTextBlockKind::CodeBlock);
    assert!(blocks[1].spans[0].style.code);
    assert!(blocks[1].spans.iter().all(|span| span.link_href.is_none()));
    assert!(blocks[2].spans[0].style.code);
    assert!(blocks[2].spans[0].link_href.is_none());
}

#[test]
fn explicit_anchor_links_are_preserved_without_double_linkification() {
    let blocks = parse_sanitized_to_blocks(
        r#"<p><a href="https://target.test">https://display.test</a></p>"#,
    );
    assert_eq!(
        linked_texts(&blocks[0].spans),
        vec![("https://display.test", "https://target.test")]
    );
}
