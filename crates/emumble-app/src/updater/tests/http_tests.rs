use crate::updater::http::resolve_redirect;
use crate::updater::{HttpResponse, UpdateError, parse_http_response};

#[test]
fn parses_status_headers_and_content_length_body() {
    let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Extra: value\r\nContent-Length: 5\r\n\r\nhelloextra";
    let response = parse_http_response(raw).expect("parse");
    assert_eq!(response.status, 200);
    assert!(response.is_success());
    assert_eq!(response.header("content-type"), Some("application/json"));
    assert_eq!(response.header("x-extra"), Some("value"));
    assert_eq!(response.body, b"hello");
    assert_eq!(response.header("missing"), None);
}

#[test]
fn decodes_chunked_bodies_with_extensions_and_trailers() {
    let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
    let response = parse_http_response(raw).expect("chunked");
    assert_eq!(response.body, b"hello world");
    assert_eq!(response.status, 200);
}

#[test]
fn rejects_malformed_or_truncated_responses() {
    let cases: &[&[u8]] = &[
        b"not http",
        b"HTTP/1.1 nope OK\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nmissing-colon\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nx\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nabc",
        b"HTTP/1.1 200 OK\r\nContent-Length: nope\r\n\r\n",
    ];
    for raw in cases {
        assert!(
            matches!(
                parse_http_response(raw),
                Err(UpdateError::InvalidResponse(_))
            ),
            "expected invalid response for {:?}",
            String::from_utf8_lossy(raw)
        );
    }
}

#[test]
fn resolves_relative_and_absolute_redirects_and_rejects_downgrade() {
    assert_eq!(
        resolve_redirect(
            "https://api.github.com/repos/a/b/releases/latest",
            "https://objects.example/asset?x=1"
        )
        .expect("absolute"),
        "https://objects.example/asset?x=1"
    );
    assert_eq!(
        resolve_redirect("https://github.com/a/b/releases/latest", "/next/path").expect("relative"),
        "https://github.com/next/path"
    );
    assert!(matches!(
        resolve_redirect("https://github.com/a", "http://insecure.example/x"),
        Err(UpdateError::Http(_))
    ));
    assert!(matches!(
        resolve_redirect("https://github.com/a", "ftp://example/x"),
        Err(UpdateError::Http(_))
    ));
}

#[test]
fn response_helpers_classify_success() {
    let ok = HttpResponse {
        status: 204,
        headers: Vec::new(),
        body: Vec::new(),
    };
    let err = HttpResponse {
        status: 404,
        headers: Vec::new(),
        body: Vec::new(),
    };
    assert!(ok.is_success());
    assert!(!err.is_success());
}
