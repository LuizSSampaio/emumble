//! Mock Mumble TLS + UDP server for `acceptance_phase2`.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::tls::cert_parse::{ParsedCertDetails, extract_cert_details};
use emumble_mumble::tls::default_crypto_provider;
use mumble_client_protocol::udp_proto;
use mumble_client_protocol::version::MumbleVersion;
use prost::Message;
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, SanType};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use super::mock_conn::MockTlsConn;
use super::ocb2::{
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
    pub async fn start_with_cert(
        cert: CertificateDer<'static>,
        key: PrivateKeyDer<'static>,
        cert_details: ParsedCertDetails,
        client_roots: Option<RootCertStore>,
    ) -> Self {
        let acceptor = Arc::new(Mutex::new(build_tls_acceptor(cert, key, client_roots)));
        let (listener, udp, port) = bind_matching_tcp_udp().await;
        let ocb_key = [0x5Au8; 16];
        let client_nonce = [0x11u8; 16];
        let server_nonce = [0x22u8; 16];
        let drop_udp = Arc::new(AtomicBool::new(false));
        let (udp_audio_tx, udp_audio_rx) = mpsc::unbounded_channel();
        let ocb = Arc::new(Mutex::new(ServerOcb2::new(
            ocb_key,
            server_nonce,
            client_nonce,
        )));
        let udp_task = tokio::spawn(run_udp_loop(udp, ocb, Arc::clone(&drop_udp), udp_audio_tx));
        Self {
            listener,
            acceptor,
            port,
            cert_details,
            ocb_key,
            client_nonce,
            server_nonce,
            drop_udp,
            udp_audio_rx: tokio::sync::Mutex::new(udp_audio_rx),
            udp_task,
        }
    }

    pub async fn start(client_roots: Option<RootCertStore>) -> Self {
        let (cert, key, details) =
            make_server_cert("AcceptMumble", "accept.mumble.local", true, false);
        Self::start_with_cert(cert, key, details, client_roots).await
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
                user_count: 2,
                max_user_count: 16,
                max_bandwidth_per_user: 72_000,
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
                    55,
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
