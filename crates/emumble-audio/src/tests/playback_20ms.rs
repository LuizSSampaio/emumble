use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use emumble_core::ids::UserKey;

use crate::{
    AudioDspParams, AudioEngine, AudioStreamConfig, AudioTransmissionMode, LiveAudioEngine,
    MockAudioHal, SpeakerAudioFrame, VoicePlaybackSource,
};

struct Alternating20msSource {
    emit: AtomicBool,
}

impl Alternating20msSource {
    fn new() -> Self {
        Self {
            emit: AtomicBool::new(true),
        }
    }
}

impl VoicePlaybackSource for Alternating20msSource {
    fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, _now: Instant) {
        if !self.emit.swap(false, Ordering::AcqRel) {
            self.emit.store(true, Ordering::Release);
            return;
        }
        let mut pcm_48khz = Vec::with_capacity(960);
        pcm_48khz.extend(std::iter::repeat_n(0.25_f32, 480));
        pcm_48khz.extend(std::iter::repeat_n(-0.25_f32, 480));
        out.push(SpeakerAudioFrame {
            user: UserKey::name("remote").expect("user"),
            session_id: 42,
            pcm_48khz,
            channels: 1,
        });
    }
}

fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    cond()
}

#[test]
fn engine_plays_both_10ms_halves_of_20ms_speaker_frames() {
    let hal = Arc::new(MockAudioHal::new());
    let engine = LiveAudioEngine::with_hal(hal.clone())
        .with_playback_source(Arc::new(Alternating20msSource::new()));
    engine
        .configure_dsp(AudioDspParams {
            aec_enabled: false,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::Continuous,
            ..Default::default()
        })
        .expect("dsp config");
    engine.set_master_gain(1.0).expect("gain");
    engine
        .start_playback(AudioStreamConfig::default_playback())
        .expect("playback");
    engine
        .start_capture(AudioStreamConfig::default_capture())
        .expect("capture");

    assert!(wait_until(Duration::from_millis(1200), || {
        hal.speaker_output_len() >= 960 * 30
    }));

    engine.stop_capture().expect("stop capture");
    engine.stop_playback().expect("stop playback");
    let output = hal.take_speaker_output();
    let tail_start = output.len().saturating_sub(960 * 20);
    let (mut pos, mut neg, mut zero) = (0usize, 0usize, 0usize);
    for &sample in &output[tail_start..] {
        if sample > 0.01 {
            pos += 1;
        } else if sample < -0.01 {
            neg += 1;
        } else {
            zero += 1;
        }
    }
    assert!(
        pos > 100 && neg > 100,
        "both halves of 20 ms frames must play: pos={pos} neg={neg} zero={zero}"
    );
    let ratio = pos as f32 / neg as f32;
    assert!(
        (0.67..=1.5).contains(&ratio),
        "20 ms frame halves must play at equal rate: pos={pos} neg={neg} zero={zero}"
    );
}
