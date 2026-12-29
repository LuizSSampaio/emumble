//! Bit-exact synthetic 48 kHz stereo earcons for UI sound effects.

use emumble_audio::INTERNAL_SAMPLE_RATE_HZ;
use emumble_core::config::SoundEffect;

const PEAK_AMPLITUDE: f32 = 0.32;
const ATTACK_MS: f32 = 6.0;
const RELEASE_MS: f32 = 14.0;

struct Segment {
    start_hz: f32,
    end_hz: f32,
    duration_ms: u32,
    gap_ms: u32,
    harmonic_gain: f32,
}

const fn seg(start_hz: f32, end_hz: f32, duration_ms: u32) -> Segment {
    Segment {
        start_hz,
        end_hz,
        duration_ms,
        gap_ms: 12,
        harmonic_gain: 0.22,
    }
}

const CONNECT: [Segment; 2] = [seg(523.25, 523.25, 85), seg(783.99, 783.99, 170)];
const DISCONNECT: [Segment; 2] = [seg(659.25, 659.25, 85), seg(392.0, 392.0, 170)];
const MUTE: [Segment; 1] = [seg(440.0, 330.0, 120)];
const DEAFEN: [Segment; 2] = [seg(330.0, 330.0, 85), seg(247.0, 247.0, 150)];
const USER_JOIN: [Segment; 1] = [seg(880.0, 1046.5, 130)];
const USER_LEAVE: [Segment; 1] = [seg(523.25, 392.0, 130)];

fn segments(effect: SoundEffect) -> &'static [Segment] {
    use SoundEffect::*;
    match effect {
        Connect => &CONNECT,
        Disconnect => &DISCONNECT,
        Mute => &MUTE,
        Deafen => &DEAFEN,
        UserJoin => &USER_JOIN,
        UserLeave => &USER_LEAVE,
    }
}

/// Synthesizes an interleaved stereo PCM buffer scaled by `volume_millis` (1000 = 100%).
pub(crate) fn synthesize(effect: SoundEffect, volume_millis: u16) -> Vec<f32> {
    let volume = f32::from(volume_millis) / 1_000.0;
    if volume <= 0.0 {
        return Vec::new();
    }
    let volume = volume.clamp(0.0, 2.0);
    let rate = INTERNAL_SAMPLE_RATE_HZ as f32;
    let mut out = Vec::new();
    for segment in segments(effect) {
        let total_frames = (segment.duration_ms as f32 * rate / 1_000.0)
            .round()
            .max(1.0) as usize;
        let attack_frames = (ATTACK_MS * rate / 1_000.0).max(1.0);
        let release_frames = (RELEASE_MS * rate / 1_000.0).max(1.0);
        let mut phase = 0.0_f64;
        for frame in 0..total_frames {
            let t = frame as f32 / (total_frames.max(2) - 1) as f32;
            let freq = segment.start_hz + (segment.end_hz - segment.start_hz) * t;
            phase = (phase + std::f64::consts::TAU * f64::from(freq) / f64::from(rate))
                % std::f64::consts::TAU;
            let index = frame as f32;
            let attack = (index / attack_frames).min(1.0);
            let release = ((total_frames.saturating_sub(frame) as f32) / release_frames).min(1.0);
            let envelope = attack * release;
            let raw = (phase.sin() as f32) + segment.harmonic_gain * ((2.0 * phase).sin() as f32);
            let sample = raw * PEAK_AMPLITUDE * envelope * volume;
            out.push(sample);
            out.push(sample);
        }
        let gap_frames = (segment.gap_ms as f32 * rate / 1_000.0).round() as usize;
        out.extend(std::iter::repeat_n(0.0, gap_frames * 2));
    }
    out
}
