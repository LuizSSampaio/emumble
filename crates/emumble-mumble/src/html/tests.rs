use emumble_core::events::{RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle};

use super::{parse_sanitized_to_blocks, sanitize_and_parse, sanitize_mumble_html};

#[test]
fn strips_active_xss_and_unsafe_attributes_when_html_allowed() {
    let raw = r#"<p onclick="evil()" style="color:red">Hello <b>world</b><script>alert(1)</script><style>body{display:none}</style><iframe src="https://evil.test">bad</iframe><object data="x">obj</object><embed src="x"><img src="https://evil.test/x.png" onerror="boom()"></p>"#;
    let clean = sanitize_mumble_html(raw, true);

    assert!(!clean.contains("script"));
    assert!(!clean.contains("alert"));
    assert!(!clean.contains("style"));
    assert!(!clean.contains("display:none"));
    assert!(!clean.contains("iframe"));
    assert!(!clean.contains("object"));
    assert!(!clean.contains("embed"));
    assert!(!clean.contains("img"));
    assert!(!clean.contains("onclick"));
    assert!(!clean.contains("onerror"));
    assert_eq!(clean, "<p>Hello <b>world</b></p>");
}

#[test]
fn enforces_allowed_link_schemes_only() {
    let raw = concat!(
        r#"<a href="https://example.org/a?x=1&y=2" onclick="x()">https</a> "#,
        r#"<a href="http://example.org">http</a> "#,
        r#"<a href="mumble://voice.example.org:64738/Lobby">mumble</a> "#,
        r#"<a href="javascript:alert(1)">js</a> "#,
        r#"<a href="data:text/html,hi">data</a> "#,
        r#"<a href="/relative/path">rel</a>"#,
    );
    let clean = sanitize_mumble_html(raw, true);
    assert!(clean.contains("https://example.org/a?x=1&amp;y=2"));
    assert!(clean.contains("http://example.org"));
    assert!(clean.contains("mumble://voice.example.org:64738/Lobby"));
    assert!(!clean.contains("javascript:"));
    assert!(!clean.contains("data:"));
    assert!(!clean.contains("/relative/path"));
}

#[test]
fn plain_text_mode_escapes_tags_and_parses_unstyled() {
    let raw = r#"<b>bold</b> & <script>alert(1)</script> 2 < 3"#;
    let (clean, blocks) = sanitize_and_parse(raw, false);

    assert!(!clean.contains("<b>"));
    assert!(!clean.contains("<script>"));
    assert_eq!(
        blocks,
        vec![RichTextBlock {
            kind: RichTextBlockKind::Paragraph,
            spans: vec![RichTextSpan {
                text: raw.to_owned(),
                style: RichTextStyle::default(),
                link_href: None,
            }],
        }]
    );
}

#[test]
fn parses_blocks_styles_and_links() {
    let raw = concat!(
        "<p>Hi <strong>Alice</strong> and <em><u>Bob</u></em></p>",
        "<blockquote>quoted <code>let x = 1;</code></blockquote>",
        "<pre>fn main() {}</pre>",
        "<ul><li>item <a href=\"mumble://host/Lobby\">Lobby</a></li></ul>",
        "<br/><span>end</span>",
    );
    let (clean, blocks) = sanitize_and_parse(raw, true);
    assert!(clean.contains("<blockquote>"));

    assert_eq!(blocks.len(), 6);
    assert_eq!(blocks[0].kind, RichTextBlockKind::Paragraph);
    assert_eq!(blocks[0].spans.len(), 4);
    assert!(blocks[0].spans[1].style.bold);
    assert!(blocks[0].spans[3].style.italic && blocks[0].spans[3].style.underline);

    assert_eq!(blocks[1].kind, RichTextBlockKind::Quote);
    assert!(blocks[1].spans[1].style.code);

    assert_eq!(blocks[2].kind, RichTextBlockKind::CodeBlock);
    assert!(blocks[2].spans[0].style.code);
    assert_eq!(blocks[2].spans[0].text, "fn main() {}");

    assert_eq!(blocks[3].kind, RichTextBlockKind::ListItem);
    assert_eq!(
        blocks[3].spans[1].link_href.as_deref(),
        Some("mumble://host/Lobby")
    );

    assert_eq!(blocks[4].kind, RichTextBlockKind::LineBreak);
    assert_eq!(blocks[5].kind, RichTextBlockKind::Paragraph);
    assert_eq!(blocks[5].spans[0].text, "end");
}

#[test]
fn parser_is_panic_free_on_malformed_and_utf8_inputs() {
    let malformed_cases = [
        "",
        "<unclosed",
        "</b></i></u></code></a></p></blockquote></pre></li>",
        "<p><b>unclosed bold <i>and italic",
        "<a href=\"€€€€€€€€€€\">utf8-href</a>",
        "&unknown; &#999999999999; &#xZZZZ; &€€€€€€€€€€€€€€;",
        &"<b>".repeat(128),
        "<p title=\"a>b\">text &amp; &#65; &#x42;</p>",
    ];

    for case in malformed_cases {
        let blocks = parse_sanitized_to_blocks(case);
        // Must never panic; verify basic sanity on entity decoding case.
        if case.contains("a>b") {
            assert_eq!(blocks[0].spans[0].text, "text & A B");
        }
    }
}

#[test]
fn extract_safe_href_enforces_attribute_boundaries() {
    let cases = [
        (r#"<a data-href="https://evil.test">x</a>"#, None),
        (r#"<a myhref="https://evil.test">x</a>"#, None),
        (r#"<a/href="https://evil.test">x</a>"#, None),
        (r#"<a title=" href=https://evil.test">x</a>"#, None),
        (
            r#"<a data-href="https://evil.test" href="https://good.test">x</a>"#,
            Some("https://good.test"),
        ),
        (
            r#"<a title=" href=https://evil.test" HREF = 'http://good.test/a'>x</a>"#,
            Some("http://good.test/a"),
        ),
        (
            r#"<a disabled href=mumble://voice.test/Lobby>x</a>"#,
            Some("mumble://voice.test/Lobby"),
        ),
    ];

    for (raw, expected) in cases {
        let blocks = parse_sanitized_to_blocks(raw);
        assert_eq!(blocks[0].spans[0].link_href.as_deref(), expected, "{raw}");
    }
}
