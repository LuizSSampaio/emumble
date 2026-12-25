//! Mock server connection framing and login helper for `live_client_tests`.

use bytes::{Bytes, BytesMut};
use mumble_client_protocol::framing::{Frame, MessageType, decode};
use mumble_client_protocol::proto;
use mumble_client_protocol::version::MumbleVersion;
use prost::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio_rustls::server::TlsStream;

use super::mock_server::MockLiveServer;

pub struct MockLiveConn {
    reader: ReadHalf<TlsStream<TcpStream>>,
    writer: WriteHalf<TlsStream<TcpStream>>,
    buf: BytesMut,
    pub peer_certs: Vec<Vec<u8>>,
}

impl MockLiveConn {
    pub fn new(tls: TlsStream<TcpStream>) -> Self {
        let peer_certs = tls
            .get_ref()
            .1
            .peer_certificates()
            .map(|c| c.iter().map(|d| d.as_ref().to_vec()).collect())
            .unwrap_or_default();
        let (reader, writer) = tokio::io::split(tls);
        Self {
            reader,
            writer,
            buf: BytesMut::with_capacity(4096),
            peer_certs,
        }
    }

    pub async fn recv_frame(&mut self) -> Option<Frame> {
        loop {
            if let Some(frame) = decode(&mut self.buf).ok().flatten() {
                return Some(frame);
            }
            match self.reader.read_buf(&mut self.buf).await {
                Ok(0) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }

    pub async fn recv_non_ping(&mut self) -> Option<Frame> {
        loop {
            let frame = self.recv_frame().await?;
            if frame.kind != MessageType::Ping as u16 {
                return Some(frame);
            }
        }
    }

    pub async fn read_auth(&mut self) -> proto::Authenticate {
        let ver = self.recv_frame().await.expect("Version");
        assert_eq!(ver.kind, MessageType::Version as u16);
        let auth = self.recv_frame().await.expect("Authenticate");
        assert_eq!(auth.kind, MessageType::Authenticate as u16);
        proto::Authenticate::decode(auth.payload).expect("decode Authenticate")
    }

    pub async fn send_msg<M: Message>(&mut self, kind: MessageType, msg: &M) {
        self.send_frame(Frame::from_message(kind, msg)).await;
    }

    pub async fn send_raw_tunnel(&mut self, payload: Bytes) {
        self.send_frame(Frame {
            kind: MessageType::UdpTunnel as u16,
            payload,
        })
        .await;
    }

    async fn send_frame(&mut self, frame: Frame) {
        let mut out = BytesMut::new();
        frame.encode(&mut out);
        self.writer.write_all(&out).await.expect("write frame");
        self.writer.flush().await.expect("flush frame");
    }

    pub async fn complete_login(
        &mut self,
        server: &MockLiveServer,
        session: u32,
        max_bandwidth: u32,
    ) -> proto::Authenticate {
        let auth = self.read_auth().await;
        self.send_msg(
            MessageType::Version,
            &proto::Version {
                version_v1: Some(MumbleVersion::new(1, 5, 735).to_v1()),
                version_v2: Some(MumbleVersion::new(1, 5, 735).to_v2()),
                release: Some("MockMumble 1.5".to_owned()),
                os: Some("Linux".to_owned()),
                os_version: None,
            },
        )
        .await;
        self.send_msg(
            MessageType::CryptSetup,
            &proto::CryptSetup {
                key: Some(server.ocb_key.to_vec()),
                client_nonce: Some(server.client_nonce.to_vec()),
                server_nonce: Some(server.server_nonce.to_vec()),
            },
        )
        .await;
        self.send_msg(
            MessageType::ChannelState,
            &proto::ChannelState {
                channel_id: Some(0),
                name: Some("Root".to_owned()),
                ..Default::default()
            },
        )
        .await;
        self.send_msg(
            MessageType::UserState,
            &proto::UserState {
                session: Some(session),
                name: auth.username.clone(),
                channel_id: Some(0),
                ..Default::default()
            },
        )
        .await;
        self.send_msg(
            MessageType::ServerConfig,
            &proto::ServerConfig {
                max_bandwidth: Some(max_bandwidth),
                allow_html: Some(true),
                message_length: Some(500),
                ..Default::default()
            },
        )
        .await;
        self.send_msg(
            MessageType::ServerSync,
            &proto::ServerSync {
                session: Some(session),
                max_bandwidth: Some(max_bandwidth),
                welcome_text: Some("<b>Welcome</b>".to_owned()),
                permissions: Some(0xffff),
            },
        )
        .await;
        auth
    }
}
