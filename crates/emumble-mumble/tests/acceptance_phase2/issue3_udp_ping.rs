//! Acceptance tests for Issue #3: UDP ping (legacy 12-byte and protobuf 1.5+).

use std::sync::Arc;
use std::time::Duration;

use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::{
    InMemoryTofuStore, MumbleClient, NoopClientIdentityProvider, ping_server_udp,
};
use mumble_client_protocol::udp_proto;
use mumble_client_protocol::version::MumbleVersion;
use prost::Message;
use tokio::net::UdpSocket;

use super::harness::make_client;
use super::mock_server::MockMumbleServer;

#[tokio::test]
async fn udp_ping_supports_both_12_byte_legacy_and_protobuf_responders() {
    // 1. Legacy 12-byte query -> 24-byte response
    let legacy_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let legacy_port = legacy_sock.local_addr().unwrap().port();
    let legacy_task = tokio::spawn(async move {
        let mut buf = [0u8; 256];
        loop {
            let (n, peer) = legacy_sock.recv_from(&mut buf).await.unwrap();
            if n == 12 && buf[..4] == [0, 0, 0, 0] {
                let mut resp = [0u8; 24];
                resp[0..4].copy_from_slice(&MumbleVersion::new(1, 4, 230).to_v1().to_be_bytes());
                resp[4..12].copy_from_slice(&buf[4..12]);
                resp[12..16].copy_from_slice(&7u32.to_be_bytes());
                resp[16..20].copy_from_slice(&100u32.to_be_bytes());
                resp[20..24].copy_from_slice(&128_000u32.to_be_bytes());
                legacy_sock.send_to(&resp, peer).await.unwrap();
                break;
            }
        }
    });
    let legacy_ep = ServerEndpointKey::new("127.0.0.1", legacy_port).unwrap();
    let legacy_info = ping_server_udp(&legacy_ep, Duration::from_secs(1))
        .await
        .expect("legacy udp ping");
    assert_eq!(legacy_info.version, "1.4.230");
    assert_eq!(legacy_info.users, 7);
    assert_eq!(legacy_info.max_users, 100);
    assert_eq!(legacy_info.allowed_bandwidth, 128_000);
    legacy_task.await.unwrap();

    // 2. Protobuf 1.5+ query via LiveMumbleClient::ping_server
    let server = MockMumbleServer::start(None).await;
    let (client, _rx) = make_client(
        Arc::new(InMemoryTofuStore::new()),
        Arc::new(NoopClientIdentityProvider),
    );
    let proto_info = client
        .ping_server(server.endpoint())
        .await
        .expect("proto ping");
    assert_eq!(proto_info.version, "1.5.735");
    assert_eq!(proto_info.users, 2);
    assert_eq!(proto_info.max_users, 16);
    assert_eq!(proto_info.allowed_bandwidth, 72_000);
    let _ = udp_proto::Ping::default().encoded_len();
}
