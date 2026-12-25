use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use mumble_client_protocol::framing::Frame;
use mumble_client_protocol::version::MumbleVersion;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use super::aes_ocb2::ServerOcb2;
use super::mock_server_loops::{run_actions, run_tcp, run_udp};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedClientAudio {
    pub via_udp: bool,
    pub target: u8,
    pub seq: u64,
    pub opus_data: Bytes,
    pub is_last: bool,
}

pub enum ServerAction {
    SendUdpAudio {
        session: u32,
        seq: u64,
        opus: Vec<u8>,
        is_last: bool,
    },
    SendTunnelAudio {
        session: u32,
        seq: u64,
        opus: Vec<u8>,
        is_last: bool,
    },
    SendTamperedAndReplayUdp,
    SendXexStarUdp,
    DesyncServerEncryptNonce(usize),
    PushCryptSetupServerNonce,
}

pub struct MockVoiceServer {
    pub tcp_port: u16,
    pub udp_addr: SocketAddr,
    pub drop_udp: Arc<AtomicBool>,
    pub actions_tx: mpsc::UnboundedSender<ServerAction>,
    pub audio_rx: mpsc::UnboundedReceiver<ReceivedClientAudio>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for MockVoiceServer {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl MockVoiceServer {
    pub async fn start(version: MumbleVersion) -> Self {
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).expect("cert");
        let tls_cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::clone(cert.cert.der())],
            PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into()),
        )
        .expect("server tls");
        let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));

        let tcp_listener = TcpListener::bind("127.0.0.1:0").await.expect("tcp bind");
        let tcp_port = tcp_listener.local_addr().unwrap().port();
        let udp_socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("udp bind"));
        let udp_addr = udp_socket.local_addr().unwrap();

        let key = [0x11u8; 16];
        let client_nonce = [0x22u8; 16];
        let server_nonce = [0x33u8; 16];
        let ocb = Arc::new(Mutex::new(ServerOcb2::new(key, server_nonce, client_nonce)));
        let drop_udp = Arc::new(AtomicBool::new(false));
        let client_udp_addr: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
        let last_udp_pkt: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));

        let (actions_tx, actions_rx) = mpsc::unbounded_channel();
        let (tcp_out_tx, tcp_out_rx) = mpsc::unbounded_channel::<Frame>();
        let (audio_tx, audio_rx) = mpsc::unbounded_channel();

        let is_proto = version >= MumbleVersion::new(1, 5, 0);
        let tcp_task = tokio::spawn(run_tcp(
            tcp_listener,
            acceptor,
            version,
            (key, client_nonce, server_nonce),
            tcp_out_rx,
            audio_tx.clone(),
            is_proto,
        ));
        let udp_task = tokio::spawn(run_udp(
            Arc::clone(&udp_socket),
            Arc::clone(&ocb),
            Arc::clone(&drop_udp),
            Arc::clone(&client_udp_addr),
            Arc::clone(&last_udp_pkt),
            audio_tx,
            is_proto,
        ));
        let action_task = tokio::spawn(run_actions(
            actions_rx,
            udp_socket,
            ocb,
            client_udp_addr,
            last_udp_pkt,
            tcp_out_tx,
            is_proto,
        ));

        Self {
            tcp_port,
            udp_addr,
            drop_udp,
            actions_tx,
            audio_rx,
            tasks: vec![tcp_task, udp_task, action_task],
        }
    }
}
