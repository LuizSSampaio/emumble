use bytes::Bytes;
use mumble_client_protocol::udp_proto;
use prost::Message;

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
    let msg = udp_proto::Audio {
        header: Some(udp_proto::audio::Header::Context(0)),
        sender_session: session,
        frame_number: seq,
        opus_data: opus.to_vec(),
        is_terminator: is_last,
        ..Default::default()
    };
    msg.encode(&mut out).unwrap();
    out
}

pub fn decode_proto_client_packet(plain: &[u8]) -> Option<Result<udp_proto::Audio, u64>> {
    let (&hdr, body) = plain.split_first()?;
    match hdr {
        0 => udp_proto::Audio::decode(body).ok().map(Ok),
        1 => udp_proto::Ping::decode(body).ok().map(|p| Err(p.timestamp)),
        _ => None,
    }
}

pub fn encode_legacy_ping(ts: u64) -> Vec<u8> {
    let mut out = vec![1u8 << 5];
    put_varint(&mut out, ts);
    out
}

pub fn encode_legacy_server_audio(session: u64, seq: u64, opus: &[u8], is_last: bool) -> Vec<u8> {
    let mut out = vec![4u8 << 5];
    put_varint(&mut out, session);
    put_varint(&mut out, seq);
    let mut size = opus.len() as u64;
    if is_last {
        size |= 0x2000;
    }
    put_varint(&mut out, size);
    out.extend_from_slice(opus);
    out
}

pub fn decode_legacy_client_packet(plain: &[u8]) -> Option<Result<(u8, u64, Bytes, bool), u64>> {
    let (&hdr, mut body) = plain.split_first()?;
    match hdr >> 5 {
        1 => Some(Err(take_varint(&mut body)?)),
        4 => {
            let seq = take_varint(&mut body)?;
            let size = take_varint(&mut body)?;
            let len = (size & 0x1FFF) as usize;
            if body.len() < len {
                return None;
            }
            Some(Ok((
                hdr & 0x1F,
                seq,
                Bytes::copy_from_slice(&body[..len]),
                size & 0x2000 != 0,
            )))
        }
        _ => None,
    }
}

fn put_varint(out: &mut Vec<u8>, v: u64) {
    if v < 0x80 {
        out.push(v as u8);
    } else if v < 0x4000 {
        out.extend_from_slice(&[0x80 | (v >> 8) as u8, v as u8]);
    } else {
        out.push(0xF4);
        out.extend_from_slice(&v.to_be_bytes());
    }
}

fn take_varint(b: &mut &[u8]) -> Option<u64> {
    let first = *b.first()?;
    *b = &b[1..];
    if first & 0x80 == 0 {
        Some(u64::from(first))
    } else if first & 0xC0 == 0x80 {
        let second = *b.first()?;
        *b = &b[1..];
        Some(u64::from(first & 0x3F) << 8 | u64::from(second))
    } else if first == 0xF4 && b.len() >= 8 {
        let val = u64::from_be_bytes(b[..8].try_into().ok()?);
        *b = &b[8..];
        Some(val)
    } else {
        None
    }
}
