//! Live localhost UDP server ping integration tests (legacy, protobuf, and timeout).

use std::time::Duration;

use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::query::{
    LEGACY_PING_QUERY_LEN, LEGACY_PING_RESPONSE_LEN, PROTO_PING_HEADER, QueryError, ping_server_udp,
};
use mumble_client_protocol::{MumbleVersion, udp_proto};
use prost::Message;
use tokio::net::UdpSocket;

#[tokio::test]
async fn live_udp_ping_handles_legacy_response() {
    let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();

    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        loop {
            let (n, peer) = server.recv_from(&mut buf).await.unwrap();
            let pkt = &buf[..n];
            if pkt.len() == LEGACY_PING_QUERY_LEN && pkt[..4] == [0, 0, 0, 0] {
                let mut resp = [0u8; LEGACY_PING_RESPONSE_LEN];
                resp[0..4].copy_from_slice(&MumbleVersion::new(1, 4, 230).to_v1().to_be_bytes());
                resp[4..12].copy_from_slice(&pkt[4..12]);
                resp[12..16].copy_from_slice(&9u32.to_be_bytes());
                resp[16..20].copy_from_slice(&50u32.to_be_bytes());
                resp[20..24].copy_from_slice(&96_000u32.to_be_bytes());
                server.send_to(&resp, peer).await.unwrap();
                break;
            }
        }
    });

    let endpoint = ServerEndpointKey::new("127.0.0.1", port).unwrap();
    let info = ping_server_udp(&endpoint, Duration::from_secs(2))
        .await
        .expect("legacy UDP ping succeeds");
    assert_eq!(info.version, "1.4.230");
    assert_eq!(info.users, 9);
    assert_eq!(info.max_users, 50);
    assert_eq!(info.allowed_bandwidth, 96_000);
}

#[tokio::test]
async fn live_udp_ping_handles_protobuf_response_and_ignores_stale_echo() {
    let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();

    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        loop {
            let (n, peer) = server.recv_from(&mut buf).await.unwrap();
            let pkt = &buf[..n];
            if pkt.first() == Some(&PROTO_PING_HEADER)
                && let Ok(req) = udp_proto::Ping::decode(&pkt[1..])
                && req.request_extended_information
            {
                // Send a mismatched echo first to confirm client filters stale/wrong echo
                let bogus = udp_proto::Ping {
                    timestamp: req.timestamp ^ 0xFFFF,
                    request_extended_information: false,
                    server_version_v2: MumbleVersion::new(9, 9, 9).to_v2(),
                    user_count: 999,
                    max_user_count: 999,
                    max_bandwidth_per_user: 1,
                };
                let mut bogus_pkt = vec![PROTO_PING_HEADER];
                bogus.encode(&mut bogus_pkt).unwrap();
                server.send_to(&bogus_pkt, peer).await.unwrap();

                let real = udp_proto::Ping {
                    timestamp: req.timestamp,
                    request_extended_information: false,
                    server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
                    user_count: 14,
                    max_user_count: 100,
                    max_bandwidth_per_user: 128_000,
                };
                let mut real_pkt = vec![PROTO_PING_HEADER];
                real.encode(&mut real_pkt).unwrap();
                server.send_to(&real_pkt, peer).await.unwrap();
                break;
            }
        }
    });

    let endpoint = ServerEndpointKey::new("127.0.0.1", port).unwrap();
    let info = ping_server_udp(&endpoint, Duration::from_secs(2))
        .await
        .expect("proto UDP ping succeeds");
    assert_eq!(info.version, "1.5.735");
    assert_eq!(info.users, 14);
    assert_eq!(info.max_users, 100);
    assert_eq!(info.allowed_bandwidth, 128_000);
}

#[tokio::test]
async fn live_udp_ping_times_out_on_silent_server() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let endpoint = ServerEndpointKey::new("127.0.0.1", port).unwrap();

    let err = ping_server_udp(&endpoint, Duration::from_millis(80))
        .await
        .unwrap_err();
    assert!(matches!(err, QueryError::Timeout { .. }));
}
