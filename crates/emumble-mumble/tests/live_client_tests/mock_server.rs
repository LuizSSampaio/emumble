//! Mock Mumble TLS + UDP server for `live_client_tests`.

use std::net::IpAddr;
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
use tokio::net::{TcpListener, UdpSocket};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use super::mock_conn::MockLiveConn;
use super::mock_voice::{
    MockOcb2, decode_proto_client_audio_or_ping, encode_proto_ping, encode_proto_server_audio,
};

pub fn make_server_cert(
    cn: &str,
    san_dns: &str,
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
    params.subject_alt_names = vec![
        SanType::DnsName(san_dns.try_into().unwrap()),
        SanType::IpAddress("127.0.0.1".parse::<IpAddr>().unwrap()),
    ];
    let cert = params.self_signed(&key).expect("self-signed");
    let der = cert.der().clone();
    let details = extract_cert_details(der.as_ref()).expect("parse cert details");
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

pub struct MockLiveServer {
    pub listener: TcpListener,
    pub acceptor: Arc<Mutex<TlsAcceptor>>,
    pub port: u16,
    pub cert_details: ParsedCertDetails,
    pub ocb_key: [u8; 16],
    pub client_nonce: [u8; 16],
    pub server_nonce: [u8; 16],
    udp_task: JoinHandle<()>,
}

impl Drop for MockLiveServer {
    fn drop(&mut self) {
        self.udp_task.abort();
    }
}

impl MockLiveServer {
    pub async fn start(client_roots: Option<RootCertStore>) -> Self {
        let (cert, key, cert_details) = make_server_cert("MockMumble", "mock.mumble.local");
        let acceptor = Arc::new(Mutex::new(build_tls_acceptor(cert, key, client_roots)));

        let (listener, udp, port) = bind_matching_tcp_udp().await;
        let ocb_key = [0x42u8; 16];
        let client_nonce = [0x10u8; 16];
        let server_nonce = [0x20u8; 16];
        let ocb = Arc::new(Mutex::new(MockOcb2::new(
            ocb_key,
            server_nonce,
            client_nonce,
        )));

        let udp_task = tokio::spawn(run_udp_loop(udp, ocb));

        Self {
            listener,
            acceptor,
            port,
            cert_details,
            ocb_key,
            client_nonce,
            server_nonce,
            udp_task,
        }
    }

    pub fn endpoint(&self) -> ServerEndpointKey {
        ServerEndpointKey::new("127.0.0.1", self.port).expect("valid endpoint")
    }

    pub fn rotate_cert(&mut self, cn: &str, san_dns: &str) -> ParsedCertDetails {
        let (cert, key, details) = make_server_cert(cn, san_dns);
        *self.acceptor.lock().unwrap() = build_tls_acceptor(cert, key, None);
        self.cert_details = details.clone();
        details
    }

    pub async fn accept_tls(&self) -> Result<MockLiveConn, std::io::Error> {
        let (tcp, _) = self.listener.accept().await?;
        let acceptor = self.acceptor.lock().unwrap().clone();
        let tls = acceptor.accept(tcp).await?;
        Ok(MockLiveConn::new(tls))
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
    panic!("failed to bind matching TCP and UDP port");
}

async fn run_udp_loop(socket: Arc<UdpSocket>, ocb: Arc<Mutex<MockOcb2>>) {
    let mut buf = [0u8; 2048];
    loop {
        let Ok((n, peer)) = socket.recv_from(&mut buf).await else {
            break;
        };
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
                user_count: 3,
                max_user_count: 32,
                max_bandwidth_per_user: 96_000,
            }
            .encode(&mut reply)
            .unwrap();
            let _ = socket.send_to(&reply, peer).await;
            continue;
        }
        let Some(plain) = ocb.lock().unwrap().decrypt(pkt) else {
            continue;
        };
        let reply = match decode_proto_client_audio_or_ping(&plain) {
            Some(Ok(audio)) => Some(encode_proto_server_audio(
                99,
                audio.frame_number,
                &audio.opus_data,
                audio.is_terminator,
            )),
            Some(Err(ts)) => Some(encode_proto_ping(ts)),
            None => None,
        };
        if let Some(plain_reply) = reply {
            let enc = ocb.lock().unwrap().encrypt(&plain_reply);
            let _ = socket.send_to(&enc, peer).await;
        }
    }
}
