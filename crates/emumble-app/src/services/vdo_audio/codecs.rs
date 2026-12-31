//! Opus stereo loopback encoder and per-stream Opus decoder + PLC ring writer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_audio::{AuxiliaryAudioTrack, LiveAudioEngine};
use emumble_vdo::{LiveVdoCoordinator, VdoInboundAudioPacket};
use opus::{Application, Channels, Decoder, Encoder};
use rtrb::{Producer, RingBuffer};
use tracing::warn;

use super::{VDO_AUX_RING_CAPACITY_SAMPLES, VDO_OPUS_FRAME_STEREO_SAMPLES, VdoAuxAudioTrack};

const MAX_OPUS_DECODE_STEREO_SAMPLES: usize = 5_760 * 2;
const MAX_OPUS_PACKET_BYTES: usize = 4_000;
const DEFAULT_OPUS_PLC_US: u64 = 20_000;
const MAX_PLC_FRAMES_PER_GAP: u64 = 5;

pub(super) struct OutboundLoopbackEncoder {
    encoder: Option<Encoder>,
    accum: Vec<f32>,
    packet_buf: Vec<u8>,
}

impl Default for OutboundLoopbackEncoder {
    fn default() -> Self {
        Self {
            encoder: None,
            accum: Vec::with_capacity(VDO_OPUS_FRAME_STEREO_SAMPLES * 2),
            packet_buf: vec![0u8; MAX_OPUS_PACKET_BYTES],
        }
    }
}

impl OutboundLoopbackEncoder {
    pub(super) fn reset(&mut self) {
        self.accum.clear();
        if let Some(enc) = self.encoder.as_mut() {
            let _ = enc.reset_state();
        }
    }

    pub(super) fn push_pcm(&mut self, samples: &[f32], vdo: &LiveVdoCoordinator) {
        let even_len = samples.len() & !1;
        if even_len == 0 {
            return;
        }
        self.accum.extend_from_slice(&samples[..even_len]);
        while self.accum.len() >= VDO_OPUS_FRAME_STEREO_SAMPLES {
            let encoder = match self.encoder.as_mut() {
                Some(enc) => enc,
                None => match Encoder::new(48_000, Channels::Stereo, Application::Audio) {
                    Ok(enc) => self.encoder.insert(enc),
                    Err(err) => {
                        warn!(error = %err, "failed to create 48 kHz stereo Opus encoder");
                        self.accum.clear();
                        return;
                    }
                },
            };
            self.packet_buf.resize(MAX_OPUS_PACKET_BYTES, 0);
            match encoder.encode_float(
                &self.accum[..VDO_OPUS_FRAME_STEREO_SAMPLES],
                &mut self.packet_buf,
            ) {
                Ok(written) => {
                    let _ = vdo.push_opus_audio(
                        self.packet_buf[..written].to_vec().into(),
                        Duration::from_millis(20),
                    );
                }
                Err(err) => {
                    warn!(error = %err, "desktop audio Opus encode failed");
                }
            }
            self.accum.drain(..VDO_OPUS_FRAME_STEREO_SAMPLES);
        }
    }
}

pub(super) struct InboundStreamAudio {
    pub(super) decoder: Decoder,
    pub(super) producer: Producer<f32>,
    pub(super) track: Arc<VdoAuxAudioTrack>,
    pub(super) pcm_scratch: Vec<f32>,
    pub(super) last_pts_us: Option<u64>,
}

pub(super) fn decode_inbound_audio(
    live_audio: &LiveAudioEngine,
    inbound: &Mutex<HashMap<String, InboundStreamAudio>>,
    controls: &Mutex<HashMap<String, (u16, bool)>>,
    packet: VdoInboundAudioPacket,
) {
    // Lock order: inbound -> controls (never controls -> inbound).
    let mut guard = inbound.lock().unwrap_or_else(|e| e.into_inner());
    let stream = match guard.entry(packet.stream_id.clone()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(vacant) => {
            let (gain_millis, muted) = controls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&packet.stream_id)
                .copied()
                .unwrap_or((1_000, false));
            let decoder = match Decoder::new(48_000, Channels::Stereo) {
                Ok(dec) => dec,
                Err(err) => {
                    warn!(stream_id = %packet.stream_id, error = %err, "failed to create Opus decoder");
                    return;
                }
            };
            let (producer, consumer) = RingBuffer::new(VDO_AUX_RING_CAPACITY_SAMPLES);
            let track = Arc::new(VdoAuxAudioTrack::new(
                aux_track_id(&packet.stream_id),
                consumer,
                gain_millis,
                muted,
            ));
            live_audio.add_auxiliary_track(Arc::clone(&track) as Arc<dyn AuxiliaryAudioTrack>);
            vacant.insert(InboundStreamAudio {
                decoder,
                producer,
                track,
                pcm_scratch: vec![0.0; MAX_OPUS_DECODE_STEREO_SAMPLES],
                last_pts_us: None,
            })
        }
    };

    if let Some(prev_pts) = stream.last_pts_us
        && packet.pts_us > prev_pts + 30_000
    {
        let lost_frames = ((packet.pts_us - prev_pts) / DEFAULT_OPUS_PLC_US)
            .saturating_sub(1)
            .min(MAX_PLC_FRAMES_PER_GAP);
        for _ in 0..lost_frames {
            decode_plc_into_ring(stream);
        }
    }
    stream.last_pts_us = Some(packet.pts_us);

    if packet.opus_packet.is_empty() {
        decode_plc_into_ring(stream);
        return;
    }

    stream
        .pcm_scratch
        .resize(MAX_OPUS_DECODE_STEREO_SAMPLES, 0.0);
    match stream
        .decoder
        .decode_float(&packet.opus_packet, &mut stream.pcm_scratch, false)
    {
        Ok(per_ch) => {
            let total = (per_ch * 2).min(stream.pcm_scratch.len());
            push_even_to_ring(&mut stream.producer, &stream.pcm_scratch[..total]);
        }
        Err(err) => {
            warn!(stream_id = %packet.stream_id, error = %err, "inbound Opus decode failed");
        }
    }
}

fn aux_track_id(stream_id: &str) -> String {
    format!("vdo:{stream_id}")
}

fn decode_plc_into_ring(stream: &mut InboundStreamAudio) {
    stream
        .pcm_scratch
        .resize(VDO_OPUS_FRAME_STEREO_SAMPLES, 0.0);
    if let Ok(per_ch) = stream
        .decoder
        .decode_float(&[], &mut stream.pcm_scratch, false)
    {
        let total = (per_ch * 2).min(stream.pcm_scratch.len());
        push_even_to_ring(&mut stream.producer, &stream.pcm_scratch[..total]);
    }
}

fn push_even_to_ring(producer: &mut Producer<f32>, samples: &[f32]) {
    let avail = producer.slots() & !1;
    let count = (samples.len() & !1).min(avail);
    if count > 0 {
        let _ = producer.push_partial_slice(&samples[..count]);
    }
}
