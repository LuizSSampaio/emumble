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

#[test]
fn parser_handles_entities_malformed_nesting_and_plain_escape_exactly() {
    let blocks = parse_sanitized_to_blocks("<p>&amp;lt; &#65; &#x42; &notanentity; &a&#x42;</p>");
    assert_eq!(blocks[0].spans[0].text, "&lt; A B &notanentity; &aB");

    let plain = sanitize_mumble_html("<b>a & \"b\" 'c'</b>", false);
    assert_eq!(
        plain,
        "&lt;b&gt;a &amp; &quot;b&quot; &#39;c&#39;&lt;/b&gt;"
    );
    let (_, parsed_plain) = sanitize_and_parse("<b>x</b>", false);
    assert_eq!(parsed_plain[0].spans[0].text, "<b>x</b>");

    let clean = sanitize_mumble_html(
        "<!-- hidden --><div><b>bold</b><u>under</u><a href=\"https://example.org/?a=1&b=2\" target=\"_blank\">x</a></div>",
        true,
    );
    assert!(!clean.contains("hidden"));
    assert!(!clean.contains("<div"));
    assert!(!clean.contains("target"));
    assert!(clean.contains("<b>bold</b>"));
    assert!(clean.contains("<u>under</u>"));
    assert!(clean.contains("href=\"https://example.org/?a=1&amp;b=2\""));

    let blocks = parse_sanitized_to_blocks("<b>a<i>b</b>c</i>");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].spans.len(), 3);
    assert_eq!(blocks[0].spans[0].text, "a");
    assert!(blocks[0].spans[0].style.bold && !blocks[0].spans[0].style.italic);
    assert_eq!(blocks[0].spans[1].text, "b");
    assert!(blocks[0].spans[1].style.bold && blocks[0].spans[1].style.italic);
    assert_eq!(blocks[0].spans[2].text, "c");
    assert!(!blocks[0].spans[2].style.bold && blocks[0].spans[2].style.italic);

    let blocks = parse_sanitized_to_blocks("<a HREF = \"mumble://voice.example/Lobby\">join</a>");
    assert_eq!(
        blocks[0].spans[0].link_href.as_deref(),
        Some("mumble://voice.example/Lobby")
    );
}

#[test]
fn unicode_emoji_survive_html_sanitization_and_plain_text_parsing() {
    let raw = "<p>Hello 👋🏽 ❤️ 🎉 家族</p>";
    let (clean, blocks) = sanitize_and_parse(raw, true);
    assert_eq!(clean, raw);
    assert_eq!(blocks[0].spans[0].text, "Hello 👋🏽 ❤️ 🎉 家族");

    let (plain, plain_blocks) = sanitize_and_parse("emoji 😀 & <tag>", false);
    assert_eq!(plain, "emoji 😀 &amp; &lt;tag&gt;");
    assert_eq!(plain_blocks[0].spans[0].text, "emoji 😀 & <tag>");
}
