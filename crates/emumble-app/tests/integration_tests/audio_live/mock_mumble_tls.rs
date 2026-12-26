use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use emumble_core::{ServerEndpointKey, TrustedServerCertSummary};
use emumble_mumble::{
    ClientKeyAlgorithm, default_crypto_provider, extract_cert_details,
    generate_self_signed_identity,
};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

pub(super) struct MockTlsMumbleServer {
    pub endpoint: ServerEndpointKey,
    pub cert_summary: TrustedServerCertSummary,
    pub connect_count: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl MockTlsMumbleServer {
    pub(super) fn start(remote_user_name: &str, voice_opus: Option<Vec<u8>>) -> Self {
        let ident =
            generate_self_signed_identity("mock.mumble.local", ClientKeyAlgorithm::EcdsaP256, None)
                .expect("generate server cert");
        let (chain, key) = ident.to_tls_parts();
        let details = extract_cert_details(chain[0].as_ref()).expect("extract cert details");
        let cert_summary = details.to_summary();

        let provider = Arc::new(default_crypto_provider());
        let server_cfg = Arc::new(
            ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("tls versions")
                .with_no_client_auth()
                .with_single_cert(chain, key)
                .expect("server tls config"),
        );

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind tcp listener");
        listener.set_nonblocking(true).expect("set nonblocking");
        let port = listener.local_addr().expect("local addr").port();
        let endpoint = ServerEndpointKey::new("127.0.0.1", port).expect("endpoint");

        let stop = Arc::new(AtomicBool::new(false));
        let connect_count = Arc::new(AtomicUsize::new(0));
        let stop_bg = Arc::clone(&stop);
        let count_bg = Arc::clone(&connect_count);
        let remote_name = remote_user_name.to_owned();

        let join = thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        count_bg.fetch_add(1, Ordering::Relaxed);
                        let cfg = Arc::clone(&server_cfg);
                        let stop_conn = Arc::clone(&stop_bg);
                        let name = remote_name.clone();
                        let opus = voice_opus.clone();
                        thread::spawn(move || {
                            let _ = handle_client(stream, cfg, stop_conn, &name, opus.as_deref());
                        });
                    }
                    Err(err) if err.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            endpoint,
            cert_summary,
            connect_count,
            stop,
            join: Some(join),
        }
    }
}

impl Drop for MockTlsMumbleServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn handle_client(
    stream: std::net::TcpStream,
    cfg: Arc<ServerConfig>,
    stop: Arc<AtomicBool>,
    remote_name: &str,
    voice_opus: Option<&[u8]>,
) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(20)))?;
    let conn = ServerConnection::new(cfg).map_err(std::io::Error::other)?;
    let mut tls = StreamOwned::new(conn, stream);

    // Wait for initial Version + Authenticate frames.
    read_one_frame_with_retry(&mut tls, &stop)?;
    read_one_frame_with_retry(&mut tls, &stop)?;

    // Version (0), CryptSetup (15), ChannelState (7), UserState self (9), UserState remote (9), ServerSync (5).
    write_frame(&mut tls, 0, &[])?;
    write_frame(&mut tls, 15, &crypt_setup_bytes())?;
    write_frame(&mut tls, 7, &channel_state_root())?;
    write_frame(&mut tls, 9, &user_state_bytes(1, "tester", None))?;
    write_frame(
        &mut tls,
        9,
        &user_state_bytes(42, remote_name, Some("deadbeef")),
    )?;
    write_frame(&mut tls, 5, &[0x08, 0x01])?;

    if let Some(opus) = voice_opus {
        let tunnel = legacy_opus_tunnel_packet(42, 0, opus);
        write_frame(&mut tls, 1, &tunnel)?;
    }
    tls.flush()?;

    while !stop.load(Ordering::Acquire) {
        match read_frame_header_and_body(&mut tls, &stop) {
            Ok(Some((msg_type, body))) => {
                // Echo Ping (3) so mumble-client-protocol's disconnect flush finishes immediately.
                if msg_type == 3 {
                    let _ = write_frame(&mut tls, 3, &body);
                    let _ = tls.flush();
                }
            }
            Ok(None) => break,
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    Ok(())
}

fn read_frame_header_and_body<S: Read>(
    stream: &mut S,
    stop: &AtomicBool,
) -> std::io::Result<Option<(u16, Vec<u8>)>> {
    let mut hdr = [0u8; 6];
    let mut filled = 0;
    while filled < 6 {
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        match stream.read(&mut hdr[filled..]) {
            Ok(0) => return Ok(None),
            Ok(n) => filled += n,
            Err(err)
                if (err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut)
                    && filled == 0 =>
            {
                return Err(err);
            }
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut => {}
            Err(err) => return Err(err),
        }
    }
    let msg_type = u16::from_be_bytes([hdr[0], hdr[1]]);
    let len = u32::from_be_bytes([hdr[2], hdr[3], hdr[4], hdr[5]]) as usize;
    let mut body = vec![0u8; len];
    let mut body_pos = 0;
    while body_pos < len {
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        match stream.read(&mut body[body_pos..]) {
            Ok(0) => return Ok(None),
            Ok(n) => body_pos += n,
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut => {}
            Err(err) => return Err(err),
        }
    }
    Ok(Some((msg_type, body)))
}

fn read_one_frame_with_retry<S: Read>(stream: &mut S, stop: &AtomicBool) -> std::io::Result<()> {
    let mut hdr = [0u8; 6];
    let mut filled = 0;
    while filled < 6 {
        if stop.load(Ordering::Acquire) {
            return Err(std::io::Error::other("stopped"));
        }
        match stream.read(&mut hdr[filled..]) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => filled += n,
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut => {}
            Err(err) => return Err(err),
        }
    }
    let len = u32::from_be_bytes([hdr[2], hdr[3], hdr[4], hdr[5]]) as usize;
    let mut body = vec![0u8; len];
    let mut body_pos = 0;
    while body_pos < len {
        if stop.load(Ordering::Acquire) {
            return Err(std::io::Error::other("stopped"));
        }
        match stream.read(&mut body[body_pos..]) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => body_pos += n,
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut => {}
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

fn write_frame<S: Write>(stream: &mut S, msg_type: u16, payload: &[u8]) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(6 + payload.len());
    buf.extend_from_slice(&msg_type.to_be_bytes());
    buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    buf.extend_from_slice(payload);
    stream.write_all(&buf)
}

fn crypt_setup_bytes() -> Vec<u8> {
    let mut out = Vec::with_capacity(54);
    for (tag, byte) in [(0x0a, 0x42), (0x12, 0x10), (0x1a, 0x20)] {
        out.push(tag);
        out.push(16);
        out.extend_from_slice(&[byte; 16]);
    }
    out
}

fn channel_state_root() -> Vec<u8> {
    let mut out = vec![0x08, 0x00, 0x1a, 4];
    out.extend_from_slice(b"Root");
    out
}

fn user_state_bytes(session: u8, name: &str, cert_hash: Option<&str>) -> Vec<u8> {
    let mut out = vec![0x08, session, 0x1a, name.len() as u8];
    out.extend_from_slice(name.as_bytes());
    if let Some(hash) = cert_hash {
        out.push(0x7a); // field 15 (`hash`) wire type 2
        out.push(hash.len() as u8);
        out.extend_from_slice(hash.as_bytes());
    }
    out
}

fn legacy_opus_tunnel_packet(session: u8, seq: u8, opus: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + opus.len());
    out.push(0x80); // legacy type=4 (Opus), target=0
    out.push(session);
    out.push(seq);
    push_mumble_varint(&mut out, opus.len() as u64);
    out.extend_from_slice(opus);
    out
}

fn push_mumble_varint(out: &mut Vec<u8>, v: u64) {
    if v < 0x80 {
        out.push(v as u8);
    } else if v < 0x4000 {
        out.push(0x80 | ((v >> 8) as u8));
        out.push((v & 0xff) as u8);
    } else {
        panic!("test opus len too large");
    }
}
