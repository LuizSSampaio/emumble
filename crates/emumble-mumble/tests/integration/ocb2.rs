//! Unified OCB2-AES128 and MumbleUDP protobuf voice/ping framing helpers for `integration`.

use bytes::Bytes;
use mumble_client_protocol::udp_proto;
use prost::Message;

use crate::aes128::{Aes128Test, xor};

pub const BLOCK: usize = 16;
pub const OVERHEAD: usize = 4;

fn s2(block: &[u8; 16]) -> [u8; 16] {
    let v = u128::from_be_bytes(*block);
    ((v << 1) ^ ((v >> 127) * 0x87)).to_be_bytes()
}

fn increment_le(bytes: &mut [u8]) {
    for b in bytes {
        *b = b.wrapping_add(1);
        if *b != 0 {
            break;
        }
    }
}

pub struct ServerOcb2 {
    cipher: Aes128Test,
    pub encrypt_iv: [u8; 16],
    pub decrypt_iv: [u8; 16],
}

impl ServerOcb2 {
    pub fn new(key: [u8; 16], encrypt_iv: [u8; 16], decrypt_iv: [u8; 16]) -> Self {
        Self {
            cipher: Aes128Test::new(key),
            encrypt_iv,
            decrypt_iv,
        }
    }

    pub fn encrypt(&mut self, plain: &[u8]) -> Vec<u8> {
        increment_le(&mut self.encrypt_iv);
        let mut out = vec![0u8; plain.len() + OVERHEAD];
        let tag = ocb_encrypt(&self.cipher, plain, &mut out[OVERHEAD..], &self.encrypt_iv);
        out[0] = self.encrypt_iv[0];
        out[1..OVERHEAD].copy_from_slice(&tag[..3]);
        out
    }

    /// Forges a 1-block XEX* packet matching the next expected server->client nonce.
    pub fn forge_xexstar(&mut self) -> Vec<u8> {
        increment_le(&mut self.encrypt_iv);
        let mut src = [0u8; 2 * BLOCK];
        src[BLOCK - 1] = (BLOCK * 8) as u8;
        src[BLOCK..].fill(42);
        let mut enc = [0u8; 2 * BLOCK];
        let mut delta = self.cipher.encrypt_block(&self.encrypt_iv);
        let block: [u8; BLOCK] = src[..BLOCK].try_into().unwrap();
        delta = s2(&delta);
        let out = xor(&delta, &self.cipher.encrypt_block(&xor(&delta, &block)));
        enc[..BLOCK].copy_from_slice(&out);
        delta = s2(&delta);
        let pad = self
            .cipher
            .encrypt_block(&xor(&((BLOCK as u128 * 8).to_be_bytes()), &delta));
        let mut tmp = pad;
        tmp[..BLOCK].copy_from_slice(&src[BLOCK..]);
        let out = xor(&pad, &tmp);
        enc[BLOCK..].copy_from_slice(&out[..BLOCK]);
        enc[BLOCK - 1] ^= (BLOCK * 8) as u8;
        let mut etag = [0u8; BLOCK];
        for i in 0..BLOCK {
            etag[i] = src[BLOCK + i] ^ enc[BLOCK + i];
        }
        let mut pkt = vec![self.encrypt_iv[0], etag[0], etag[1], etag[2]];
        pkt.extend_from_slice(&enc[..BLOCK]);
        pkt
    }

    pub fn decrypt(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        if packet.len() < OVERHEAD {
            return None;
        }
        let mut save = self.decrypt_iv;
        let iv_byte = packet[0];
        let mut diff = i32::from(iv_byte) - i32::from(save[0]);
        if diff > 128 {
            diff -= 256;
        } else if diff < -128 {
            diff += 256;
        }
        if diff <= 0 {
            return None;
        }
        if iv_byte < save[0] {
            increment_le(&mut save[1..]);
        }
        save[0] = iv_byte;
        let mut plain = vec![0u8; packet.len() - OVERHEAD];
        let (tag, ok) = ocb_decrypt(&self.cipher, &packet[OVERHEAD..], &mut plain, &save);
        if !ok || tag[..3] != packet[1..OVERHEAD] {
            return None;
        }
        self.decrypt_iv = save;
        Some(plain)
    }
}

pub fn ocb_encrypt(
    cipher: &Aes128Test,
    plain: &[u8],
    encrypted: &mut [u8],
    nonce: &[u8; 16],
) -> [u8; 16] {
    let mut delta = cipher.encrypt_block(nonce);
    let mut checksum = [0u8; BLOCK];
    let mut len = plain.len();
    let mut pos = 0;
    while len > BLOCK {
        let block: [u8; BLOCK] = plain[pos..pos + BLOCK].try_into().unwrap();
        let flip = len - BLOCK <= BLOCK && block[..BLOCK - 1].iter().all(|&b| b == 0);
        delta = s2(&delta);
        let mut tmp = xor(&delta, &block);
        if flip {
            tmp[0] ^= 1;
        }
        let out = xor(&delta, &cipher.encrypt_block(&tmp));
        encrypted[pos..pos + BLOCK].copy_from_slice(&out);
        checksum = xor(&checksum, &block);
        if flip {
            checksum[0] ^= 1;
        }
        len -= BLOCK;
        pos += BLOCK;
    }
    delta = s2(&delta);
    let pad = cipher.encrypt_block(&xor(&((len as u128 * 8).to_be_bytes()), &delta));
    let mut tmp = pad;
    tmp[..len].copy_from_slice(&plain[pos..]);
    checksum = xor(&checksum, &tmp);
    let out = xor(&pad, &tmp);
    encrypted[pos..].copy_from_slice(&out[..len]);
    delta = xor(&delta, &s2(&delta));
    cipher.encrypt_block(&xor(&delta, &checksum))
}

pub fn ocb_decrypt(
    cipher: &Aes128Test,
    encrypted: &[u8],
    plain: &mut [u8],
    nonce: &[u8; 16],
) -> ([u8; 16], bool) {
    let mut ok = true;
    let mut delta = cipher.encrypt_block(nonce);
    let mut checksum = [0u8; BLOCK];
    let mut len = encrypted.len();
    let mut pos = 0;
    while len > BLOCK {
        let block: [u8; BLOCK] = encrypted[pos..pos + BLOCK].try_into().unwrap();
        delta = s2(&delta);
        let out = xor(&delta, &cipher.decrypt_block(&xor(&delta, &block)));
        plain[pos..pos + BLOCK].copy_from_slice(&out);
        checksum = xor(&checksum, &out);
        len -= BLOCK;
        pos += BLOCK;
    }
    delta = s2(&delta);
    let pad = cipher.encrypt_block(&xor(&((len as u128 * 8).to_be_bytes()), &delta));
    let mut tmp = [0u8; BLOCK];
    tmp[..len].copy_from_slice(&encrypted[pos..]);
    tmp = xor(&tmp, &pad);
    checksum = xor(&checksum, &tmp);
    plain[pos..].copy_from_slice(&tmp[..len]);
    if tmp[..BLOCK - 1] == delta[..BLOCK - 1] {
        ok = false;
    }
    delta = xor(&delta, &s2(&delta));
    (cipher.encrypt_block(&xor(&delta, &checksum)), ok)
}

pub fn encode_proto_ping(ts: u64) -> Vec<u8> {
    let mut out = vec![1u8];
    udp_proto::Ping {
        timestamp: ts,
        ..Default::default()
    }
    .encode(&mut out)
    .unwrap();
    out
}

pub fn encode_proto_server_audio(session: u32, seq: u64, opus: &[u8], is_last: bool) -> Vec<u8> {
    let mut out = vec![0u8];
    udp_proto::Audio {
        header: Some(udp_proto::audio::Header::Context(0)),
        sender_session: session,
        frame_number: seq,
        opus_data: opus.to_vec(),
        is_terminator: is_last,
        ..Default::default()
    }
    .encode(&mut out)
    .unwrap();
    out
}

pub fn decode_proto_client_msg(plain: &[u8]) -> Option<Result<udp_proto::Audio, u64>> {
    let (&kind, body) = plain.split_first()?;
    match kind {
        0 => udp_proto::Audio::decode(body).ok().map(Ok),
        1 => udp_proto::Ping::decode(body).ok().map(|p| Err(p.timestamp)),
        _ => None,
    }
}

pub fn echo_tunnel_as_speaker(plain: &[u8], speaker_session: u32) -> Option<Bytes> {
    let Ok(audio) = decode_proto_client_msg(plain)? else {
        return None;
    };
    Some(Bytes::from(encode_proto_server_audio(
        speaker_session,
        audio.frame_number,
        &audio.opus_data,
        audio.is_terminator,
    )))
}
