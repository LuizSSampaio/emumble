//! Cross-domain desktop loopback Opus encoding and per-stream auxiliary playback bridge.

mod codecs;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use emumble_audio::{AuxiliaryAudioTrack, LiveAudioEngine};
use emumble_core::EmumbleError;
use emumble_media::{
    LiveMediaPipeline, LoopbackCaptureProvider, LoopbackPcmSink, SystemAudioCapture,
};
use emumble_vdo::{LiveVdoCoordinator, VdoInboundAudioPacket, VdoInboundAudioSink};
use rtrb::Consumer;

use self::codecs::{InboundStreamAudio, OutboundLoopbackEncoder, decode_inbound_audio};

/// 48 kHz stereo 20 ms frame = 960 * 2 interleaved samples.
pub const VDO_OPUS_FRAME_STEREO_SAMPLES: usize = 960 * 2;
/// ~200 ms bounded stereo ring buffer capacity at 48 kHz (9600 * 2 = 19,200 samples).
pub const VDO_AUX_RING_CAPACITY_SAMPLES: usize = 19_200;

/// Lock-free auxiliary 48 kHz stereo audio track for a single subscribed VDO.ninja stream.
pub struct VdoAuxAudioTrack {
    track_id: String,
    gain_bits: AtomicU32,
    muted: AtomicBool,
    consumer: Mutex<Consumer<f32>>,
}

impl VdoAuxAudioTrack {
    fn new(track_id: String, consumer: Consumer<f32>, gain_millis: u16, muted: bool) -> Self {
        let gain = (f32::from(gain_millis) / 1_000.0).clamp(0.0, 2.0);
        Self {
            track_id,
            gain_bits: AtomicU32::new(gain.to_bits()),
            muted: AtomicBool::new(muted),
            consumer: Mutex::new(consumer),
        }
    }

    /// Updates linear gain (`0.0..=2.0`) atomically from `gain_millis`.
    pub fn set_gain_millis(&self, gain_millis: u16) {
        let gain = (f32::from(gain_millis) / 1_000.0).clamp(0.0, 2.0);
        self.gain_bits.store(gain.to_bits(), Ordering::Release);
    }

    /// Updates mute state atomically.
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Release);
    }
}

impl AuxiliaryAudioTrack for VdoAuxAudioTrack {
    fn track_id(&self) -> &str {
        &self.track_id
    }

    fn gain(&self) -> f32 {
        f32::from_bits(self.gain_bits.load(Ordering::Acquire))
    }

    fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Acquire)
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        let max_even = out_interleaved.len() & !1;
        if max_even == 0 {
            return 0;
        }
        let Ok(mut consumer) = self.consumer.try_lock() else {
            return 0;
        };
        let avail_even = (consumer.slots().min(max_even)) & !1;
        if avail_even == 0 {
            return 0;
        }
        let (popped, _) = consumer.pop_partial_slice(&mut out_interleaved[..avail_even]);
        popped.len()
    }
}

/// Bridges desktop loopback audio out to WebRTC and per-stream Opus audio into [`LiveAudioEngine`].
pub struct VdoAudioBridge {
    live_audio: Arc<LiveAudioEngine>,
    live_vdo: Arc<LiveVdoCoordinator>,
    outbound: Mutex<OutboundLoopbackEncoder>,
    inbound: Mutex<HashMap<String, InboundStreamAudio>>,
    controls: Mutex<HashMap<String, (u16, bool)>>,
}

impl VdoAudioBridge {
    pub fn new(live_audio: Arc<LiveAudioEngine>, live_vdo: Arc<LiveVdoCoordinator>) -> Self {
        Self {
            live_audio,
            live_vdo,
            outbound: Mutex::new(OutboundLoopbackEncoder::default()),
            inbound: Mutex::new(HashMap::new()),
            controls: Mutex::new(HashMap::new()),
        }
    }

    /// Attaches the loopback PCM sink and starts desktop audio loopback capture.
    pub fn start_outbound(
        self: &Arc<Self>,
        live_media: &LiveMediaPipeline,
    ) -> Result<(), EmumbleError> {
        self.outbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset();
        live_media.set_muted(false);
        let _ = live_media.set_gain(1.0);
        live_media.set_pcm_sink(Some(Arc::clone(self) as Arc<dyn LoopbackPcmSink>));
        if let Err(err) = live_media.start_loopback(None) {
            live_media.set_pcm_sink(None);
            return Err(err);
        }
        Ok(())
    }

    /// Stops desktop audio loopback capture and clears the PCM sink.
    pub fn stop_outbound(&self, live_media: &LiveMediaPipeline) {
        live_media.set_pcm_sink(None);
        let _ = live_media.stop_loopback();
        self.outbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset();
    }

    /// Updates gain (`0..=2000` milligain) for `stream_id`, updating active track atomics immediately.
    pub fn set_stream_gain_millis(&self, stream_id: &str, gain_millis: u16) {
        {
            let mut controls = self.controls.lock().unwrap_or_else(|e| e.into_inner());
            let entry = controls
                .entry(stream_id.to_owned())
                .or_insert((1_000, false));
            entry.0 = gain_millis;
        }
        if let Some(stream) = self
            .inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(stream_id)
        {
            stream.track.set_gain_millis(gain_millis);
        }
    }

    /// Updates mute state for `stream_id`, updating active track atomics immediately.
    pub fn set_stream_muted(&self, stream_id: &str, muted: bool) {
        {
            let mut controls = self.controls.lock().unwrap_or_else(|e| e.into_inner());
            let entry = controls
                .entry(stream_id.to_owned())
                .or_insert((1_000, false));
            entry.1 = muted;
        }
        if let Some(stream) = self
            .inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(stream_id)
        {
            stream.track.set_muted(muted);
        }
    }

    /// Returns the registered [`VdoAuxAudioTrack`] handle for `stream_id`, if active.
    pub fn aux_track(&self, stream_id: &str) -> Option<Arc<VdoAuxAudioTrack>> {
        self.inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(stream_id)
            .map(|s| Arc::clone(&s.track))
    }

    /// Removes the auxiliary track and decoder state for `stream_id`.
    pub fn remove_stream(&self, stream_id: &str) {
        let removed = self
            .inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(stream_id);
        self.controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(stream_id);
        if let Some(stream) = removed {
            self.live_audio
                .remove_auxiliary_track(stream.track.track_id());
        }
    }

    /// Removes all active VDO auxiliary tracks and decoder states.
    pub fn clear_all_streams(&self) {
        let drained: Vec<InboundStreamAudio> = self
            .inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, v)| v)
            .collect();
        self.controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        for stream in drained {
            self.live_audio
                .remove_auxiliary_track(stream.track.track_id());
        }
    }
}

impl LoopbackPcmSink for VdoAudioBridge {
    fn on_loopback_pcm(&self, interleaved_48khz_stereo: &[f32], _pts_us: u64, _is_silence: bool) {
        self.outbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_pcm(interleaved_48khz_stereo, &self.live_vdo);
    }
}

impl VdoInboundAudioSink for VdoAudioBridge {
    fn on_audio_packet(&self, packet: VdoInboundAudioPacket) {
        decode_inbound_audio(&self.live_audio, &self.inbound, &self.controls, packet);
    }
}
