use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bytes::{Bytes, BytesMut};
use mumble_client_protocol::framing::{self, Frame, MessageType};
use mumble_client_protocol::proto;
use mumble_client_protocol::version::MumbleVersion;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

use super::mock_server::{ReceivedClientAudio, ServerAction};
use super::packet_codec::{
    decode_legacy_client_packet, encode_legacy_ping, encode_legacy_server_audio,
};
use crate::ocb2::ServerOcb2;
use crate::ocb2::{decode_proto_client_msg, encode_proto_ping, encode_proto_server_audio};

pub async fn run_tcp(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    version: MumbleVersion,
    crypto: ([u8; 16], [u8; 16], [u8; 16]),
    mut out_rx: mpsc::UnboundedReceiver<Frame>,
    audio_tx: mpsc::UnboundedSender<ReceivedClientAudio>,
    is_proto: bool,
) {
    let Ok((tcp, _)) = listener.accept().await else {
        return;
    };
    let Ok(mut stream) = acceptor.accept(tcp).await else {
        return;
    };

    let mut initial = BytesMut::new();
    Frame::from_message(
        MessageType::Version,
        &proto::Version {
            version_v1: Some(version.to_v1()),
            version_v2: Some(version.to_v2()),
            release: Some("mock-mumble".to_owned()),
            ..Default::default()
        },
    )
    .encode(&mut initial);
    Frame::from_message(
        MessageType::CryptSetup,
        &proto::CryptSetup {
            key: Some(crypto.0.to_vec()),
            client_nonce: Some(crypto.1.to_vec()),
            server_nonce: Some(crypto.2.to_vec()),
        },
    )
    .encode(&mut initial);
    Frame::from_message(
        MessageType::ServerSync,
        &proto::ServerSync {
            session: Some(1),
            max_bandwidth: Some(128_000),
            welcome_text: Some("welcome".to_owned()),
            permissions: Some(0xffff),
        },
    )
    .encode(&mut initial);
    if stream.write_all(&initial).await.is_err() {
        return;
    }

    let (mut reader, mut writer) = tokio::io::split(stream);
    let mut buf = BytesMut::with_capacity(8192);
    loop {
        tokio::select! {
            read = reader.read_buf(&mut buf) => {
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        while let Ok(Some(frame)) = framing::decode(&mut buf) {
                            match frame.message_type() {
                                Some(MessageType::Ping) => {
                                    let mut out = BytesMut::new();
                                    frame.encode(&mut out);
                                    if writer.write_all(&out).await.is_err() {
                                        return;
                                    }
                                }
                                Some(MessageType::UdpTunnel) => {
                                    if let Some(pkt) = decode_client_plain(&frame.payload, is_proto, false) {
                                        let _ = audio_tx.send(pkt);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            Some(frame) = out_rx.recv() => {
                let mut out = BytesMut::new();
                frame.encode(&mut out);
                if writer.write_all(&out).await.is_err() {
                    break;
                }
            }
        }
    }
}

pub async fn run_udp(
    socket: Arc<UdpSocket>,
    ocb: Arc<Mutex<ServerOcb2>>,
    drop_udp: Arc<AtomicBool>,
    client_addr: Arc<Mutex<Option<SocketAddr>>>,
    last_pkt: Arc<Mutex<Option<Vec<u8>>>>,
    audio_tx: mpsc::UnboundedSender<ReceivedClientAudio>,
    is_proto: bool,
) {
    let mut buf = [0u8; 2048];
    loop {
        let Ok((n, peer)) = socket.recv_from(&mut buf).await else {
            break;
        };
        *client_addr.lock().unwrap() = Some(peer);
        if drop_udp.load(Ordering::Acquire) {
            continue;
        }
        let Some(plain) = ocb.lock().unwrap().decrypt(&buf[..n]) else {
            continue;
        };
        let reply = if is_proto {
            match decode_proto_client_msg(&plain) {
                Some(Ok(audio)) => {
                    let target = match audio.header {
                        Some(mumble_client_protocol::udp_proto::audio::Header::Target(t)) => {
                            t as u8
                        }
                        _ => 0,
                    };
                    let _ = audio_tx.send(ReceivedClientAudio {
                        via_udp: true,
                        target,
                        seq: audio.frame_number,
                        opus_data: Bytes::from(audio.opus_data),
                        is_last: audio.is_terminator,
                    });
                    None
                }
                Some(Err(ts)) => Some(encode_proto_ping(ts)),
                None => None,
            }
        } else {
            match decode_legacy_client_packet(&plain) {
                Some(Ok((target, seq, opus_data, is_last))) => {
                    let _ = audio_tx.send(ReceivedClientAudio {
                        via_udp: true,
                        target,
                        seq,
                        opus_data,
                        is_last,
                    });
                    None
                }
                Some(Err(ts)) => Some(encode_legacy_ping(ts)),
                None => None,
            }
        };
        if let Some(ping_plain) = reply {
            let encrypted = ocb.lock().unwrap().encrypt(&ping_plain);
            *last_pkt.lock().unwrap() = Some(encrypted.clone());
            let _ = socket.send_to(&encrypted, peer).await;
        }
    }
}

pub async fn run_actions(
    mut rx: mpsc::UnboundedReceiver<ServerAction>,
    socket: Arc<UdpSocket>,
    ocb: Arc<Mutex<ServerOcb2>>,
    client_addr: Arc<Mutex<Option<SocketAddr>>>,
    last_pkt: Arc<Mutex<Option<Vec<u8>>>>,
    tcp_out: mpsc::UnboundedSender<Frame>,
    is_proto: bool,
) {
    while let Some(action) = rx.recv().await {
        match action {
            ServerAction::SendUdpAudio {
                session,
                seq,
                opus,
                is_last,
            } => {
                let plain = encode_server_plain(session, seq, &opus, is_last, is_proto);
                let encrypted = ocb.lock().unwrap().encrypt(&plain);
                *last_pkt.lock().unwrap() = Some(encrypted.clone());
                let peer = *client_addr.lock().unwrap();
                if let Some(peer) = peer {
                    let _ = socket.send_to(&encrypted, peer).await;
                }
            }
            ServerAction::SendTunnelAudio {
                session,
                seq,
                opus,
                is_last,
            } => {
                let plain = encode_server_plain(session, seq, &opus, is_last, is_proto);
                let _ = tcp_out.send(Frame {
                    kind: MessageType::UdpTunnel as u16,
                    payload: Bytes::from(plain),
                });
            }
            ServerAction::SendTamperedAndReplayUdp => {
                let peer = *client_addr.lock().unwrap();
                let last = last_pkt.lock().unwrap().clone();
                if let (Some(peer), Some(last)) = (peer, last) {
                    let _ = socket.send_to(&last, peer).await;
                    let mut tampered = last;
                    if tampered.len() > 4 {
                        tampered[4] ^= 0x55;
                    }
                    let _ = socket.send_to(&tampered, peer).await;
                }
            }
            ServerAction::SendXexStarUdp => {
                let peer = *client_addr.lock().unwrap();
                if let Some(peer) = peer {
                    let forged = ocb.lock().unwrap().forge_xexstar();
                    let _ = socket.send_to(&forged, peer).await;
                }
            }
            ServerAction::DesyncServerEncryptNonce(steps) => {
                let mut guard = ocb.lock().unwrap();
                for _ in 0..steps {
                    let _ = guard.encrypt(b"desync");
                }
            }
            ServerAction::PushCryptSetupServerNonce => {
                let nonce = ocb.lock().unwrap().encrypt_iv.to_vec();
                let _ = tcp_out.send(Frame::from_message(
                    MessageType::CryptSetup,
                    &proto::CryptSetup {
                        server_nonce: Some(nonce),
                        ..Default::default()
                    },
                ));
            }
        }
    }
}

fn encode_server_plain(
    session: u32,
    seq: u64,
    opus: &[u8],
    is_last: bool,
    is_proto: bool,
) -> Vec<u8> {
    if is_proto {
        encode_proto_server_audio(session, seq, opus, is_last)
    } else {
        encode_legacy_server_audio(u64::from(session), seq, opus, is_last)
    }
}

fn decode_client_plain(plain: &[u8], is_proto: bool, via_udp: bool) -> Option<ReceivedClientAudio> {
    if is_proto {
        match decode_proto_client_msg(plain) {
            Some(Ok(audio)) => {
                let target = match audio.header {
                    Some(mumble_client_protocol::udp_proto::audio::Header::Target(t)) => t as u8,
                    _ => 0,
                };
                Some(ReceivedClientAudio {
                    via_udp,
                    target,
                    seq: audio.frame_number,
                    opus_data: Bytes::from(audio.opus_data),
                    is_last: audio.is_terminator,
                })
            }
            _ => None,
        }
    } else {
        match decode_legacy_client_packet(plain) {
            Some(Ok((target, seq, opus_data, is_last))) => Some(ReceivedClientAudio {
                via_udp,
                target,
                seq,
                opus_data,
                is_last,
            }),
            _ => None,
        }
    }
}
