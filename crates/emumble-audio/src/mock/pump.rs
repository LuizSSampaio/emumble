//! Background 10 ms callback pump threads for [`super::MockAudioHal`].

use std::f64::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::MockInner;
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};

const MOCK_QUANTUM: Duration = Duration::from_millis(10);
const MAX_CATCHUP_LAG: Duration = Duration::from_millis(100);

fn advance_tick(next_tick: &mut Instant) {
    let now = Instant::now();
    if *next_tick > now {
        thread::sleep(*next_tick - now);
        *next_tick += MOCK_QUANTUM;
    } else if now.saturating_duration_since(*next_tick) < MAX_CATCHUP_LAG {
        *next_tick += MOCK_QUANTUM;
    } else {
        *next_tick = now + MOCK_QUANTUM;
    }
}

pub(super) fn spawn_input_pump(
    inner: Arc<Mutex<MockInner>>,
    stop: Arc<AtomicBool>,
    rate_hz: u32,
    channels: u16,
    frames_per_tick: usize,
    mut producer: AudioSpscProducer,
) -> JoinHandle<()> {
    let ch = usize::from(channels.max(1));
    let samples_per_tick = frames_per_tick * ch;
    thread::Builder::new()
        .name("mock-audio-in".to_owned())
        .spawn(move || {
            let mut buf = vec![0.0_f32; samples_per_tick];
            let mut next_tick = Instant::now() + MOCK_QUANTUM;
            while !stop.load(Ordering::Acquire) {
                buf.fill(0.0);
                {
                    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                    fill_input_frame(&mut guard, rate_hz, ch, frames_per_tick, &mut buf);
                }
                let _ = producer.push_samples_zero_alloc(&buf);
                advance_tick(&mut next_tick);
            }
        })
        .expect("spawn mock-audio-in")
}

fn fill_input_frame(
    guard: &mut MockInner,
    rate_hz: u32,
    ch: usize,
    frames_per_tick: usize,
    buf: &mut [f32],
) {
    let samples_per_tick = frames_per_tick * ch;
    if !guard.mic_queue.is_empty() {
        for dst in buf.iter_mut().take(samples_per_tick) {
            *dst = guard.mic_queue.pop_front().unwrap_or(0.0);
        }
    } else if let Some(tone) = guard.mic_tone.as_mut() {
        let step = TAU * f64::from(tone.freq_hz) / f64::from(rate_hz);
        for frame in 0..frames_per_tick {
            let val = (tone.phase_rad.sin() as f32) * tone.amplitude;
            tone.phase_rad = (tone.phase_rad + step) % TAU;
            for c in 0..ch {
                buf[frame * ch + c] = val;
            }
        }
    }

    if let Some(echo) = guard.echo.as_mut() {
        for frame in 0..frames_per_tick {
            let echo_sample = echo.mono_delay_line.pop_front().unwrap_or(0.0) * echo.gain;
            for c in 0..ch {
                buf[frame * ch + c] += echo_sample;
            }
        }
    }
}

pub(super) fn spawn_output_pump(
    inner: Arc<Mutex<MockInner>>,
    stop: Arc<AtomicBool>,
    _rate_hz: u32,
    channels: u16,
    frames_per_tick: usize,
    mut consumer: AudioSpscConsumer,
) -> JoinHandle<()> {
    let ch = usize::from(channels.max(1));
    let samples_per_tick = frames_per_tick * ch;
    thread::Builder::new()
        .name("mock-audio-out".to_owned())
        .spawn(move || {
            let mut buf = vec![0.0_f32; samples_per_tick];
            let mut next_tick = Instant::now() + MOCK_QUANTUM;
            while !stop.load(Ordering::Acquire) {
                let popped = consumer.pop_partial(&mut buf);
                if popped < samples_per_tick {
                    buf[popped..].fill(0.0);
                }
                {
                    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                    if popped > 0 {
                        guard.speaker_captured.extend_from_slice(&buf[..popped]);
                    }
                    if let Some(echo) = guard.echo.as_mut() {
                        for frame in 0..frames_per_tick {
                            let mut sum = 0.0_f32;
                            for c in 0..ch {
                                sum += buf[frame * ch + c];
                            }
                            echo.mono_delay_line.push_back(sum / ch as f32);
                        }
                    }
                }
                advance_tick(&mut next_tick);
            }
        })
        .expect("spawn mock-audio-out")
}
