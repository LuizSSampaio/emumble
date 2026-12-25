use std::sync::Arc;
use std::time::Duration;

use bytes::BytesMut;
use mumble_client_protocol::framing::{Frame, MessageType, decode};
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::{ConnectConfig, Connection, PacketTap, connect_with_tap, proto};
use rcgen::generate_simple_self_signed;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

pub struct MockServer {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    pub port: u16,
}

pub struct MockConn {
    reader: ReadHalf<TlsStream<TcpStream>>,
    writer: WriteHalf<TlsStream<TcpStream>>,
    buf: BytesMut,
}

impl MockServer {
    pub async fn start() -> Self {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let certified = generate_simple_self_signed(vec!["localhost".to_owned()])
            .expect("generate self-signed server cert");
        let cert_der = CertificateDer::from(certified.cert.der().to_vec());
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            certified.signing_key.serialize_der(),
        ));

        let server_cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert_der], key_der)
            .expect("build rustls server config");

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let port = listener.local_addr().expect("local addr").port();
        Self {
            listener,
            acceptor: TlsAcceptor::from(Arc::new(server_cfg)),
            port,
        }
    }

    pub async fn accept(&self) -> MockConn {
        let (tcp, _) = self.listener.accept().await.expect("accept tcp");
        let tls = self.acceptor.accept(tcp).await.expect("accept tls");
        let (reader, writer) = tokio::io::split(tls);
        MockConn {
            reader,
            writer,
            buf: BytesMut::with_capacity(4096),
        }
    }
}

impl MockConn {
    pub async fn recv_frame(&mut self) -> Option<Frame> {
        loop {
            if let Some(frame) = decode(&mut self.buf).expect("valid frame") {
                return Some(frame);
            }
            if self.reader.read_buf(&mut self.buf).await.expect("read") == 0 {
                return None;
            }
        }
    }

    pub async fn recv_non_ping(&mut self) -> Frame {
        loop {
            let frame = self.recv_frame().await.expect("expected control frame");
            if frame.kind != MessageType::Ping as u16 {
                return frame;
            }
        }
    }

    pub async fn send_msg<M: prost::Message>(&mut self, kind: MessageType, msg: &M) {
        let frame = Frame::from_message(kind, msg);
        let mut out = BytesMut::new();
        frame.encode(&mut out);
        self.writer.write_all(&out).await.expect("write frame");
        self.writer.flush().await.expect("flush frame");
    }

    pub async fn complete_login(
        &mut self,
        channels: Vec<proto::ChannelState>,
        users: Vec<proto::UserState>,
        sync: proto::ServerSync,
        server_config: Option<proto::ServerConfig>,
    ) {
        let ver = self.recv_frame().await.expect("Version");
        assert_eq!(ver.kind, MessageType::Version as u16);
        let auth = self.recv_frame().await.expect("Authenticate");
        assert_eq!(auth.kind, MessageType::Authenticate as u16);

        self.send_msg(
            MessageType::Version,
            &proto::Version {
                version_v1: Some(MumbleVersion::new(1, 5, 634).to_v1()),
                version_v2: Some(MumbleVersion::new(1, 5, 634).to_v2()),
                release: Some("MockMumble 1.5".to_owned()),
                os: Some("Linux".to_owned()),
                os_version: None,
            },
        )
        .await;

        for ch in channels {
            self.send_msg(MessageType::ChannelState, &ch).await;
        }
        for u in users {
            self.send_msg(MessageType::UserState, &u).await;
        }
        if let Some(cfg) = server_config {
            self.send_msg(MessageType::ServerConfig, &cfg).await;
        }
        self.send_msg(MessageType::ServerSync, &sync).await;
    }
}

pub async fn connect_client(
    port: u16,
    username: &str,
    tap: Option<Arc<dyn PacketTap>>,
) -> Connection {
    connect_with_tap(
        ConnectConfig {
            host: "127.0.0.1".to_owned(),
            port,
            username: username.to_owned(),
            password: None,
            tokens: Vec::new(),
            identity: None,
            verify_cert: Arc::new(|_| true),
            login_timeout: Duration::from_secs(5),
        },
        None,
        tap,
    )
    .await
    .expect("connect to mock server")
}

pub fn decode_msg<M: prost::Message + Default>(frame: &Frame) -> M {
    M::decode(frame.payload.clone()).expect("decode protobuf frame")
}
