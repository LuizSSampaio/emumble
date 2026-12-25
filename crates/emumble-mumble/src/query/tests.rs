//! Unit tests for Mumble UDP ping query codec and async probe client.

use std::time::Duration;

use emumble_core::ids::ServerEndpointKey;
use mumble_client_protocol::{MumbleVersion, udp_proto};
use prost::Message;
use tokio::net::UdpSocket;

use super::{
    LEGACY_PING_QUERY_LEN, LEGACY_PING_RESPONSE_LEN, PROTO_PING_HEADER, QueryError,
    decode_ping_response, encode_legacy_ping, encode_proto_ping, ping_server_udp,
};

fn build_legacy_response(
    version: MumbleVersion,
    echo: u64,
    users: u32,
    max_users: u32,
    allowed_bandwidth: u32,
) -> [u8; LEGACY_PING_RESPONSE_LEN] {
    let mut out = [0u8; LEGACY_PING_RESPONSE_LEN];
    out[0..4].copy_from_slice(&version.to_v1().to_be_bytes());
    out[4..12].copy_from_slice(&echo.to_be_bytes());
    out[12..16].copy_from_slice(&users.to_be_bytes());
    out[16..20].copy_from_slice(&max_users.to_be_bytes());
    out[20..24].copy_from_slice(&allowed_bandwidth.to_be_bytes());
    out
}

#[test]
fn legacy_ping_encode_and_decode_round_trip() {
    let echo = 0x1122_3344_5566_7788;
    let query = encode_legacy_ping(echo);
    assert_eq!(query.len(), LEGACY_PING_QUERY_LEN);
    assert_eq!(&query[0..4], &[0, 0, 0, 0]);
    assert_eq!(&query[4..12], &echo.to_be_bytes());

    let resp = build_legacy_response(MumbleVersion::new(1, 4, 230), echo, 12, 64, 96_000);
    let info = decode_ping_response(&resp, echo, 18).expect("decode legacy response");
    assert_eq!(info.version, "1.4.230");
    assert_eq!(info.users, 12);
    assert_eq!(info.max_users, 64);
    assert_eq!(info.allowed_bandwidth, 96_000);
    assert_eq!(info.rtt_ms, 18);

    // Echo mismatch or zero version must be rejected
    assert_eq!(decode_ping_response(&resp, echo ^ 1, 18), None);
    let zero_ver = build_legacy_response(MumbleVersion::new(0, 0, 0), echo, 1, 2, 3);
    assert_eq!(decode_ping_response(&zero_ver, echo, 18), None);
}

#[test]
fn proto_ping_encode_and_decode_round_trip() {
    let echo = 0xCAFE_BABE_1234_5678;
    let query = encode_proto_ping(echo);
    assert_eq!(query[0], PROTO_PING_HEADER);
    // Outbound query has server_version_v2 == 0 so it must not decode as a response
    assert_eq!(decode_ping_response(&query, echo, 5), None);

    let msg = udp_proto::Ping {
        timestamp: echo,
        request_extended_information: false,
        server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
        user_count: 19,
        max_user_count: 100,
        max_bandwidth_per_user: 128_000,
    };
    let mut pkt = vec![PROTO_PING_HEADER];
    msg.encode(&mut pkt).unwrap();

    let info = decode_ping_response(&pkt, echo, 9).expect("decode proto response");
    assert_eq!(info.version, "1.5.735");
    assert_eq!(info.users, 19);
    assert_eq!(info.max_users, 100);
    assert_eq!(info.allowed_bandwidth, 128_000);
    assert_eq!(info.rtt_ms, 9);

    assert_eq!(decode_ping_response(&pkt, echo + 1, 9), None);
    assert_eq!(decode_ping_response(&[0x02, 0x00], echo, 9), None);
}

#[tokio::test]
async fn ping_server_udp_rejects_zero_timeout_and_times_out_when_silent() {
    let endpoint = ServerEndpointKey::new("127.0.0.1", 64738).unwrap();
    let err = ping_server_udp(&endpoint, Duration::ZERO)
        .await
        .unwrap_err();
    assert!(matches!(err, QueryError::InvalidTimeout));

    // Bind silent UDP socket that consumes nothing
    let blackhole = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = blackhole.local_addr().unwrap().port();
    let silent_endpoint = ServerEndpointKey::new("127.0.0.1", port).unwrap();
    let timeout_err = ping_server_udp(&silent_endpoint, Duration::from_millis(60))
        .await
        .unwrap_err();
    assert!(matches!(timeout_err, QueryError::Timeout { .. }));
}

#[tokio::test]
async fn exact_24_byte_proto_ping_decodes_and_succeeds_over_udp() {
    let echo: u64 = 0x0011_2233_4455_6677;
    let msg = udp_proto::Ping {
        timestamp: echo,
        request_extended_information: false,
        server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
        user_count: 0,
        max_user_count: 100,
        max_bandwidth_per_user: 72_000,
    };
    let mut pkt = vec![PROTO_PING_HEADER];
    msg.encode(&mut pkt).unwrap();
    assert_eq!(pkt.len(), LEGACY_PING_RESPONSE_LEN);

    let info = decode_ping_response(&pkt, echo, 12).expect("24-byte proto ping must decode");
    assert_eq!(info.version, "1.5.735");
    assert_eq!(info.max_users, 100);
    assert_eq!(info.allowed_bandwidth, 72_000);

    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = sock.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let mut buf = [0u8; 256];
        let mut peer_addr = None;
        for _ in 0..2 {
            let (len, peer) = sock.recv_from(&mut buf).await.unwrap();
            peer_addr = Some(peer);
            if buf[0] == PROTO_PING_HEADER {
                let req = udp_proto::Ping::decode(&buf[1..len]).unwrap();
                let _ = sock.send_to(&[0x00, 0x01, 0x02], peer).await;
                let _ = sock.send_to(&[0xff; 24], peer).await;
                let mut out = vec![PROTO_PING_HEADER];
                udp_proto::Ping {
                    timestamp: req.timestamp,
                    request_extended_information: false,
                    server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
                    user_count: 0,
                    max_user_count: 50,
                    max_bandwidth_per_user: 72_000,
                }
                .encode(&mut out)
                .unwrap();
                let _ = sock.send_to(&out, peer).await;
                return;
            }
        }
        panic!("expected protobuf ping packet from {peer_addr:?}");
    });

    let ep = ServerEndpointKey::new("127.0.0.1", port).unwrap();
    let info = ping_server_udp(&ep, Duration::from_millis(400))
        .await
        .expect("live UDP ping should decode 24-byte protobuf reply");
    srv.await.unwrap();
    assert_eq!(info.version, "1.5.735");
    assert_eq!(info.max_users, 50);
    assert_eq!(info.allowed_bandwidth, 72_000);
}
