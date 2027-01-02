//! Shared mock Mumble TLS/UDP server and connection framing for `integration` tests.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::tls::cert_parse::{ParsedCertDetails, extract_cert_details};
use emumble_mumble::tls::default_crypto_provider;
use mumble_client_protocol::framing::{Frame, MessageType, decode};
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::{
    ConnectConfig, Connection, PacketTap, connect_with_tap, proto, udp_proto,
};
use prost::Message;
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, SanType};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use crate::ocb2::{
    ServerOcb2, decode_proto_client_msg, encode_proto_ping, encode_proto_server_audio,
};

pub fn make_server_cert(
    cn: &str,
    san_dns: &str,
    include_loopback_ip: bool,
    expired: bool,
) -> (
    CertificateDer<'static>,
    PrivateKeyDer<'static>,
    ParsedCertDetails,
) {
    let key = KeyPair::generate().expect("generate key");
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, cn);
    params.distinguished_name = dn;
    let mut sans = vec![SanType::DnsName(san_dns.try_into().unwrap())];
    if include_loopback_ip {
        sans.push(SanType::IpAddress("127.0.0.1".parse::<IpAddr>().unwrap()));
    }
    params.subject_alt_names = sans;
    let now = OffsetDateTime::now_utc();
    if expired {
        params.not_before = now - TimeDuration::days(30);
        params.not_after = now - TimeDuration::days(1);
    } else {
        params.not_before = now - TimeDuration::days(1);
        params.not_after = now + TimeDuration::days(365);
    }
    let cert = params.self_signed(&key).expect("self-signed");
    let der = cert.der().clone();
    let details = extract_cert_details(der.as_ref()).expect("parse cert");
    (
        der,
        PrivateKeyDer::Pkcs8(key.serialize_der().into()),
        details,
    )
}

pub fn build_tls_acceptor(
    cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
    client_roots: Option<RootCertStore>,
) -> TlsAcceptor {
    let provider = Arc::new(default_crypto_provider());
    let builder = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions");
    let cfg = match client_roots {
        Some(roots) => {
            let verifier = WebPkiClientVerifier::builder_with_provider(
                Arc::new(roots),
                Arc::new(default_crypto_provider()),
            )
            .build()
            .expect("client verifier");
            builder.with_client_cert_verifier(verifier)
        }
        None => builder.with_no_client_auth(),
    }
    .with_single_cert(vec![cert], key)
    .expect("server config");
    TlsAcceptor::from(Arc::new(cfg))
}

#[derive(Clone, Copy)]
pub struct MockServerParams {
    pub ocb_key: [u8; 16],
    pub client_nonce: [u8; 16],
    pub server_nonce: [u8; 16],
    pub echo_session: u32,
    pub ping_users: u32,
    pub ping_max_users: u32,
    pub ping_max_bandwidth: u32,
}

impl Default for MockServerParams {
    fn default() -> Self {
        Self {
            ocb_key: [0x5Au8; 16],
            client_nonce: [0x11u8; 16],
            server_nonce: [0x22u8; 16],
            echo_session: 55,
            ping_users: 2,
            ping_max_users: 16,
            ping_max_bandwidth: 72_000,
        }
    }
}

pub struct MockTlsConn {
    reader: ReadHalf<TlsStream<TcpStream>>,
    writer: WriteHalf<TlsStream<TcpStream>>,
    buf: BytesMut,
    pub peer_certs: Vec<Vec<u8>>,
}

impl MockTlsConn {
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
        server: &MockMumbleServer,
        session: u32,
        max_bandwidth: u32,
        welcome_text: &str,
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
                welcome_text: Some(welcome_text.to_owned()),
                permissions: Some(0xffff),
            },
        )
        .await;
        auth
    }

    pub async fn complete_login_custom(
        &mut self,
        channels: Vec<proto::ChannelState>,
        users: Vec<proto::UserState>,
        sync: proto::ServerSync,
        server_config: Option<proto::ServerConfig>,
    ) {
        let _ = self.read_auth().await;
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

pub struct MockMumbleServer {
    pub listener: TcpListener,
    pub acceptor: Arc<Mutex<TlsAcceptor>>,
    pub port: u16,
    pub cert_details: ParsedCertDetails,
    pub ocb_key: [u8; 16],
    pub client_nonce: [u8; 16],
    pub server_nonce: [u8; 16],
    pub drop_udp: Arc<AtomicBool>,
    pub udp_audio_rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<udp_proto::Audio>>,
    udp_task: JoinHandle<()>,
}

impl Drop for MockMumbleServer {
    fn drop(&mut self) {
        self.udp_task.abort();
    }
}

impl MockMumbleServer {
    pub async fn start_with_cert_and_params(
        cert: CertificateDer<'static>,
        key: PrivateKeyDer<'static>,
        cert_details: ParsedCertDetails,
        client_roots: Option<RootCertStore>,
        params: MockServerParams,
    ) -> Self {
        let acceptor = Arc::new(Mutex::new(build_tls_acceptor(cert, key, client_roots)));
        let (listener, udp, port) = bind_matching_tcp_udp().await;
        let drop_udp = Arc::new(AtomicBool::new(false));
        let (udp_audio_tx, udp_audio_rx) = mpsc::unbounded_channel();
        let ocb = Arc::new(Mutex::new(ServerOcb2::new(
            params.ocb_key,
            params.server_nonce,
            params.client_nonce,
        )));
        let udp_task = tokio::spawn(run_udp_loop(
            udp,
            ocb,
            Arc::clone(&drop_udp),
            udp_audio_tx,
            params,
        ));
        Self {
            listener,
            acceptor,
            port,
            cert_details,
            ocb_key: params.ocb_key,
            client_nonce: params.client_nonce,
            server_nonce: params.server_nonce,
            drop_udp,
            udp_audio_rx: tokio::sync::Mutex::new(udp_audio_rx),
            udp_task,
        }
    }

    pub async fn start_with_cert(
        cert: CertificateDer<'static>,
        key: PrivateKeyDer<'static>,
        cert_details: ParsedCertDetails,
        client_roots: Option<RootCertStore>,
    ) -> Self {
        Self::start_with_cert_and_params(
            cert,
            key,
            cert_details,
            client_roots,
            MockServerParams::default(),
        )
        .await
    }

    pub async fn start(client_roots: Option<RootCertStore>) -> Self {
        let (cert, key, details) =
            make_server_cert("AcceptMumble", "accept.mumble.local", true, false);
        Self::start_with_cert(cert, key, details, client_roots).await
    }

    pub async fn start_live(client_roots: Option<RootCertStore>) -> Self {
        let (cert, key, details) = make_server_cert("MockMumble", "mock.mumble.local", true, false);
        Self::start_with_cert_and_params(
            cert,
            key,
            details,
            client_roots,
            MockServerParams {
                ocb_key: [0x42u8; 16],
                client_nonce: [0x10u8; 16],
                server_nonce: [0x20u8; 16],
                echo_session: 99,
                ping_users: 3,
                ping_max_users: 32,
                ping_max_bandwidth: 96_000,
            },
        )
        .await
    }

    pub fn endpoint(&self) -> ServerEndpointKey {
        ServerEndpointKey::new("127.0.0.1", self.port).expect("endpoint")
    }

    pub fn rotate_cert(&mut self, cn: &str, san: &str) -> ParsedCertDetails {
        let (cert, key, details) = make_server_cert(cn, san, true, false);
        *self.acceptor.lock().unwrap() = build_tls_acceptor(cert, key, None);
        self.cert_details = details.clone();
        details
    }

    pub async fn accept_tls(&self) -> Result<MockTlsConn, std::io::Error> {
        let (tcp, _) = self.listener.accept().await?;
        let acceptor = self.acceptor.lock().unwrap().clone();
        let tls = acceptor.accept(tcp).await?;
        Ok(MockTlsConn::new(tls))
    }
}

async fn bind_matching_tcp_udp() -> (TcpListener, Arc<UdpSocket>, u16) {
    for _ in 0..16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind tcp");
        let port = listener.local_addr().unwrap().port();
        if let Ok(udp) = UdpSocket::bind(("127.0.0.1", port)).await {
            return (listener, Arc::new(udp), port);
        }
    }
    panic!("failed to bind matching TCP/UDP port");
}

async fn run_udp_loop(
    socket: Arc<UdpSocket>,
    ocb: Arc<Mutex<ServerOcb2>>,
    drop_udp: Arc<AtomicBool>,
    audio_tx: mpsc::UnboundedSender<udp_proto::Audio>,
    params: MockServerParams,
) {
    let mut buf = [0u8; 2048];
    loop {
        let Ok((n, peer)) = socket.recv_from(&mut buf).await else {
            break;
        };
        if drop_udp.load(Ordering::Acquire) {
            continue;
        }
        let pkt = &buf[..n];
        if pkt.len() >= 2
            && pkt[0] == 0x01
            && let Ok(ping) = udp_proto::Ping::decode(&pkt[1..])
        {
            let mut reply = vec![0x01u8];
            udp_proto::Ping {
                timestamp: ping.timestamp,
                request_extended_information: false,
                server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
                user_count: params.ping_users,
                max_user_count: params.ping_max_users,
                max_bandwidth_per_user: params.ping_max_bandwidth,
            }
            .encode(&mut reply)
            .unwrap();
            let _ = socket.send_to(&reply, peer).await;
            continue;
        }
        let Some(plain) = ocb.lock().unwrap().decrypt(pkt) else {
            continue;
        };
        let reply = match decode_proto_client_msg(&plain) {
            Some(Ok(audio)) => {
                let _ = audio_tx.send(audio.clone());
                Some(encode_proto_server_audio(
                    params.echo_session,
                    audio.frame_number,
                    &audio.opus_data,
                    audio.is_terminator,
                ))
            }
            Some(Err(ts)) => Some(encode_proto_ping(ts)),
            None => None,
        };
        if let Some(plain_reply) = reply {
            let enc = ocb.lock().unwrap().encrypt(&plain_reply);
            let _ = socket.send_to(&enc, peer).await;
        }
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
