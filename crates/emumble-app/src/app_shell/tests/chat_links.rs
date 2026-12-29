//! Regression tests for clickable hyperlinks in chat messages.

use emumble_app::state::{AppState, UiAction};
use emumble_core::{
    AppEvent, ChatTarget, RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle,
    SanitizedTextMessage,
};
use rune::Runtime;

use super::chat_support::snapshot;
use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

fn chat_runtime() -> Runtime<AppState> {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(5_000), None)));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    rt
}

fn incoming(rt: &mut Runtime<AppState>, raw: &str) {
    let (html, spans) = emumble_mumble::sanitize_and_parse(raw, true);
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..ChatTarget::default()
            },
            html,
            spans,
        }));
    });
    rt.frame(DT);
}

fn link_element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing link element {key}"))
}

#[test]
fn sent_plain_urls_render_clickable_and_open_without_trailing_punctuation() {
    let mut rt = chat_runtime();
    rt.update(|state, _| {
        state.dispatch(UiAction::SetComposer(
            "check https://example.com/docs?x=1&y=2.".to_owned(),
        ));
        state.dispatch(UiAction::SendChat);
    });
    rt.frame(DT);

    let message = rt.state.chat_messages.back().expect("local echo");
    let spans = &message.spans[0].spans;
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0].text, "check ");
    assert_eq!(spans[0].link_href, None);
    assert_eq!(spans[1].text, "https://example.com/docs?x=1&y=2");
    assert_eq!(
        spans[1].link_href.as_deref(),
        Some("https://example.com/docs?x=1&y=2")
    );
    assert_eq!(spans[2].text, ".");
    assert_eq!(spans[2].link_href, None);

    let link = link_element(&rt, "chat-span-0-0-1");
    assert_eq!(link.role, "link");
    assert_eq!(
        link.text.as_deref(),
        Some("https://example.com/docs?x=1&y=2")
    );

    rt.click("chat-span-0-0-1");
    rt.frame(DT);
    assert_eq!(
        rt.take_url_requests(),
        vec!["https://example.com/docs?x=1&y=2".to_owned()]
    );
}

#[test]
fn incoming_urls_and_www_links_are_clickable_in_each_message() {
    let mut rt = chat_runtime();
    incoming(&mut rt, "<p>a https://one.test b http://two.test</p>");
    incoming(&mut rt, "<p>join www.example.com now</p>");

    let first = link_element(&rt, "chat-span-0-0-1");
    assert_eq!(first.role, "link");
    assert_eq!(first.text.as_deref(), Some("https://one.test"));
    rt.click("chat-span-0-0-1");
    rt.frame(DT);
    assert_eq!(rt.take_url_requests(), vec!["https://one.test".to_owned()]);

    let second = link_element(&rt, "chat-span-1-0-1");
    assert_eq!(second.role, "link");
    assert_eq!(second.text.as_deref(), Some("www.example.com"));
    rt.click("chat-span-1-0-1");
    rt.frame(DT);
    assert_eq!(
        rt.take_url_requests(),
        vec!["https://www.example.com".to_owned()]
    );
}

#[test]
fn explicit_anchors_and_raw_plain_spans_are_also_clickable() {
    let mut rt = chat_runtime();
    incoming(
        &mut rt,
        r#"<p><a href="https://target.test">https://display.test</a></p>"#,
    );
    let explicit = link_element(&rt, "chat-span-0-0-0");
    assert_eq!(explicit.role, "link");
    assert_eq!(explicit.text.as_deref(), Some("https://display.test"));
    rt.click("chat-span-0-0-0");
    rt.frame(DT);
    assert_eq!(
        rt.take_url_requests(),
        vec!["https://target.test".to_owned()]
    );

    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..ChatTarget::default()
            },
            html: "raw https://raw.test".to_owned(),
            spans: vec![RichTextBlock {
                kind: RichTextBlockKind::Paragraph,
                spans: vec![RichTextSpan {
                    text: "raw https://raw.test".to_owned(),
                    style: RichTextStyle::default(),
                    link_href: None,
                }],
            }],
        }));
    });
    rt.frame(DT);
    let fallback = link_element(&rt, "chat-span-1-0-0-link-1");
    assert_eq!(fallback.role, "link");
    assert_eq!(fallback.text.as_deref(), Some("https://raw.test"));
    rt.click("chat-span-1-0-0-link-1");
    rt.frame(DT);
    assert_eq!(rt.take_url_requests(), vec!["https://raw.test".to_owned()]);
}

#[test]
fn code_and_unsafe_schemes_are_not_rendered_as_links() {
    let mut rt = chat_runtime();
    incoming(
        &mut rt,
        "<p><code>https://code.test</code> javascript:alert(1) ftp://files.test</p>",
    );
    assert!(
        rt.elements().iter().all(|el| el.role != "link"),
        "no span should become a link"
    );
    let message = rt.state.chat_messages.back().expect("message");
    assert!(
        message
            .spans
            .iter()
            .flat_map(|block| block.spans.iter())
            .all(|span| span.link_href.is_none())
    );
    assert!(rt.take_url_requests().is_empty());
}
