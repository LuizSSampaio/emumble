use std::collections::HashSet;

use super::super::ServerEndpointKey;

#[test]
fn server_endpoint_key_normalization_ipv6_validation_and_serde() {
    let domain = ServerEndpointKey::new("  Mumble.Example.COM  ", 64738).expect("valid domain");
    assert_eq!(domain.host(), "mumble.example.com");
    assert_eq!(domain.port(), 64738);
    assert_eq!(AsRef::<str>::as_ref(&domain), "mumble.example.com");
    assert_eq!(domain.to_string(), "mumble.example.com:64738");
    assert_eq!(
        "mumble.example.com:64738"
            .parse::<ServerEndpointKey>()
            .expect("FromStr domain"),
        domain
    );

    let v6_bracketed = ServerEndpointKey::new("[2001:0DB8:0:0::1]", 64738).expect("bracketed ipv6");
    let v6_unbracketed = ServerEndpointKey::new("2001:db8::1", 64738).expect("unbracketed ipv6");
    assert_eq!(v6_bracketed.host(), "2001:db8::1");
    assert_eq!(v6_bracketed, v6_unbracketed);
    assert_eq!(v6_bracketed.to_string(), "[2001:db8::1]:64738");
    assert_eq!(
        "[2001:0DB8::1]:64738"
            .parse::<ServerEndpointKey>()
            .expect("FromStr ipv6"),
        v6_bracketed
    );

    let lo_a = ServerEndpointKey::new("[::1]", 64738).expect("bracketed ::1");
    let lo_b = ServerEndpointKey::new("::1", 64738).expect("unbracketed ::1");
    assert_eq!(lo_a, lo_b);
    assert_eq!(lo_a.cmp(&lo_b), std::cmp::Ordering::Equal);
    assert_eq!(lo_a.to_string(), "[::1]:64738");
    let mut set = HashSet::new();
    set.insert(lo_a);
    assert!(!set.insert(lo_b));

    assert_eq!(
        ServerEndpointKey::try_from(("Example.ORG".to_owned(), 64738))
            .expect("TryFrom String tuple")
            .host,
        "example.org"
    );
    assert_eq!(
        ServerEndpointKey::try_from(("127.0.0.1", 64738))
            .expect("TryFrom &str tuple")
            .to_string(),
        "127.0.0.1:64738"
    );

    // Serde round-trip & normalization
    let json = serde_json::to_string(&v6_bracketed).expect("json serialize");
    assert_eq!(
        serde_json::from_str::<ServerEndpointKey>(&json).expect("json deserialize"),
        v6_bracketed
    );
    let normalized_from_json: ServerEndpointKey =
        serde_json::from_str(r#"{"host":"  HOST.Example.COM ","port":64738}"#)
            .expect("json normalization");
    assert_eq!(normalized_from_json.host, "host.example.com");

    let toml_text = toml::to_string(&domain).expect("toml serialize");
    assert_eq!(
        toml::from_str::<ServerEndpointKey>(&toml_text).expect("toml deserialize"),
        domain
    );
    let normalized_from_toml: ServerEndpointKey =
        toml::from_str("host = \"[2001:0DB8::1]\"\nport = 64738\n")
            .expect("toml ipv6 normalization");
    assert_eq!(normalized_from_toml, v6_bracketed);

    // Invalid port
    assert!(ServerEndpointKey::new("example.com", 0).is_err());
    assert!(
        serde_json::from_str::<ServerEndpointKey>(r#"{"host":"example.com","port":0}"#).is_err()
    );
    assert!(toml::from_str::<ServerEndpointKey>("host = \"example.com\"\nport = 0\n").is_err());

    let invalid_hosts = [
        "",
        "   ",
        "bad host.com",
        "host\t.com",
        "host\0",
        "host/path",
        "host\\path",
        "example.com:64738",
        "[::1",
        "::1]",
        "[not-ipv6]",
        "[]",
        "mid[bracket]",
        ".",
        "..",
        "a..b",
        ".example.com",
        "example.com.",
    ];
    for bad_host in invalid_hosts {
        assert!(
            ServerEndpointKey::new(bad_host, 64738).is_err(),
            "ServerEndpointKey::new accepted {bad_host:?}"
        );
        let json_bad = serde_json::json!({ "host": bad_host, "port": 64738 }).to_string();
        assert!(
            serde_json::from_str::<ServerEndpointKey>(&json_bad).is_err(),
            "JSON ServerEndpointKey accepted {bad_host:?}"
        );
        let host_toml = serde_json::to_string(bad_host).expect("escaped string");
        let toml_bad = format!("host = {host_toml}\nport = 64738\n");
        assert!(
            toml::from_str::<ServerEndpointKey>(&toml_bad).is_err(),
            "TOML ServerEndpointKey accepted {bad_host:?}"
        );
    }

    let invalid_from_str = [
        "",
        "example.com",
        "::1:64738",
        " example.com:64738",
        "example.com:64738 ",
        "example.com:0",
        "example.com:",
        "example.com:+64738",
        "example.com:abc",
        "example.com:99999",
        "[example.com]:64738",
        "[::1:64738",
    ];
    for bad in invalid_from_str {
        assert!(
            bad.parse::<ServerEndpointKey>().is_err(),
            "FromStr ServerEndpointKey accepted {bad:?}"
        );
    }
}
