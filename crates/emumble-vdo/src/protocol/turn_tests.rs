use super::turn::{
    DEFAULT_STUN_SERVERS, TurnServerCandidate, fallback_turn_servers, select_turn_servers,
    should_discover_turn,
};

#[test]
fn turn_selection_handles_extreme_timezone_offsets_and_force_tcp() {
    let candidate = |url: &str, tz: i32| TurnServerCandidate {
        urls: vec![url.to_owned()],
        username: None,
        credential: None,
        tz_offset_minutes: tz,
    };
    let cands = vec![
        candidate("turn:min.example:3478", i32::MIN),
        candidate("turn:max.example:3478", i32::MAX),
        candidate("turn:zero.example:3478", 0),
        candidate("turns:tls.example:443", 720),
        candidate("turn:udp_tcp.example:3478?transport=tcp", -720),
    ];

    let selected = select_turn_servers(&cands, 0, false);
    assert_eq!(selected.len(), 3);
    assert_eq!(selected[0].urls[0], "turn:zero.example:3478");

    let tcp_only = select_turn_servers(&cands, 0, true);
    assert_eq!(tcp_only.len(), 2);
    assert!(
        tcp_only
            .iter()
            .all(|s| s.urls[0].starts_with("turns:") || s.urls[0].contains("transport=tcp"))
    );

    let empty_urls = vec![TurnServerCandidate {
        urls: Vec::new(),
        username: None,
        credential: None,
        tz_offset_minutes: 0,
    }];
    let fallback = select_turn_servers(&empty_urls, 0, false);
    assert_eq!(
        fallback[0].urls,
        DEFAULT_STUN_SERVERS
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(fallback_turn_servers().len(), 1);

    assert!(!should_discover_turn(&[], true, "not-a-url"));
    assert!(!should_discover_turn(&[], true, "wss://[::1]:9000"));
    assert!(should_discover_turn(&[], true, "wss://[2001:db8::1]:443"));
}
