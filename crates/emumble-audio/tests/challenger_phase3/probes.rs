use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use emumble_audio::{
    AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine, AudioStreamConfig,
    AudioTransmissionMode, AuxiliaryAudioTrack, CaptureResampler, INTERNAL_FRAME_SAMPLES_MONO,
    LiveAudioEngine, MockAudioHal, PlaybackResampler, PttGate, STEREO_10MS_SAMPLES,
    SpeakerAudioFrame, VoiceCaptureSink, VoiceDspPipeline, VoicePlaybackSource,
};
use emumble_core::ids::UserKey;

const EXTREME_RATES: &[u32] = &[8_000, 22_050, 44_100, 88_200, 96_000, 192_000];
const CHANNEL_COUNTS: &[u16] = &[1, 2, 6, 8];

#[test]
fn probe_extreme_sample_rates_and_channel_counts_resamplers() {
    for &rate in EXTREME_RATES {
        for &channels in CHANNEL_COUNTS {
            let mut cap = CaptureResampler::new(rate, channels).unwrap();
            let mut pb = PlaybackResampler::new(rate, channels).unwrap();
            let frames = (rate as usize) / 10;
            let mut hw_in = Vec::with_capacity(frames * usize::from(channels));
            for f in 0..frames {
                let s = ((f as f32 * 440.0 * std::f32::consts::TAU) / (rate as f32)).sin() * 0.4;
                for c in 0..channels {
                    hw_in.push(if c == 0 { s } else { s * 0.5 });
                }
            }
            let mut emitted = 0usize;
            cap.push_interleaved(&hw_in, |frame| {
                assert_eq!(frame.len(), INTERNAL_FRAME_SAMPLES_MONO);
                assert!(frame.iter().all(|v| v.is_finite()));
                emitted += 1;
            })
            .unwrap();
            assert!(emitted >= 1, "no frames for ({rate}, {channels})");

            let stereo_in = vec![0.25_f32; STEREO_10MS_SAMPLES];
            let mut pb_out = vec![0.0_f32; pb.max_output_samples()];
            for _ in 0..10 {
                let n = pb.process_48khz_stereo(&stereo_in, &mut pb_out).unwrap();
                assert_eq!(n % usize::from(channels), 0);
                assert!(pb_out[..n].iter().all(|v| v.is_finite()));
            }
        }
    }
}

#[test]
fn probe_live_engine_extreme_rates_and_channels_via_mock_hal() {
    struct SineSource;
    impl VoicePlaybackSource for SineSource {
        fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, _now: Instant) {
            out.push(SpeakerAudioFrame {
                user: UserKey::name("extreme-spk").unwrap(),
                session_id: 1,
                pcm_48khz: vec![0.3_f32; INTERNAL_FRAME_SAMPLES_MONO],
                channels: 1,
            });
        }
    }
    struct CountingSink(Arc<Mutex<usize>>);
    impl VoiceCaptureSink for CountingSink {
        fn push_capture_frame(
            &self,
            pcm: &[f32],
            _tx: bool,
        ) -> Result<(), emumble_core::EmumbleError> {
            assert_eq!(pcm.len(), INTERNAL_FRAME_SAMPLES_MONO);
            assert!(pcm.iter().all(|v| v.is_finite()));
            *self.0.lock().unwrap() += 1;
            Ok(())
        }
    }

    for &(rate, ch) in &[(8_000, 1), (22_050, 6), (88_200, 2), (192_000, 8)] {
        let hal = Arc::new(MockAudioHal::empty());
        let dev = |id: String, dir| AudioDeviceInfo {
            id,
            name: "Extreme".to_owned(),
            direction: dir,
            is_default: true,
            sample_rate_hz: rate,
            channels: ch,
        };
        hal.add_device(dev(format!("in-{rate}-{ch}"), AudioDirection::Input));
        hal.add_device(dev(format!("out-{rate}-{ch}"), AudioDirection::Output));
        hal.set_mic_tone(440.0, 0.35);

        let cap_count = Arc::new(Mutex::new(0usize));
        let engine = LiveAudioEngine::with_hal(hal.clone())
            .with_playback_source(Arc::new(SineSource))
            .with_capture_sink(Arc::new(CountingSink(Arc::clone(&cap_count))));
        engine
            .start_playback(AudioStreamConfig::default_playback())
            .unwrap();
        engine
            .start_capture(AudioStreamConfig::default_capture())
            .unwrap();

        let deadline = Instant::now() + Duration::from_millis(800);
        while Instant::now() < deadline {
            if *cap_count.lock().unwrap() >= 3 && hal.speaker_output_len() > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(*cap_count.lock().unwrap() >= 1, "({rate}, {ch}) capture");
        let spk = hal.take_speaker_output();
        assert!(!spk.is_empty() && spk.iter().all(|v| v.is_finite()));
        engine.stop_capture().unwrap();
        engine.stop_playback().unwrap();
    }
}

#[test]
fn probe_dsp_toggle_flapping_and_concurrency_hotplug_races() {
    struct DummyAux(String);
    impl AuxiliaryAudioTrack for DummyAux {
        fn track_id(&self) -> &str {
            &self.0
        }
        fn gain(&self) -> f32 {
            0.5
        }
        fn is_muted(&self) -> bool {
            false
        }
        fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize {
            out.fill(0.05);
            out.len()
        }
    }

    let mut dsp = VoiceDspPipeline::new(true, true, true);
    let render = vec![0.2_f32; STEREO_10MS_SAMPLES];
    let capture = vec![0.15_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let mut out = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    for i in 0..100 {
        dsp.set_toggles((i % 2) == 0, (i % 3) == 0, (i % 5) == 0);
        dsp.process_render_10ms(&render).unwrap();
        dsp.process_capture_10ms(&capture, (i * 7) % 500, &mut out)
            .unwrap();
        assert!(
            out.iter()
                .all(|v| v.is_finite() && (-1.0..=1.0).contains(v))
        );
    }

    let mut ptt = PttGate::new(5_000).unwrap();
    assert!(ptt.step_10ms(true));
    for _ in 0..500 {
        assert!(ptt.step_10ms(false));
    }
    assert!(!ptt.step_10ms(false));
    ptt.set_release_delay_ms(0).unwrap();
    assert!(ptt.step_10ms(true) && !ptt.step_10ms(false));

    let hal = Arc::new(MockAudioHal::new());
    hal.set_mic_tone(440.0, 0.25);
    let engine = Arc::new(LiveAudioEngine::with_hal(hal.clone()));
    engine
        .start_capture(AudioStreamConfig::default_capture())
        .unwrap();
    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let (e_m, h_m, s_m) = (Arc::clone(&engine), Arc::clone(&hal), Arc::clone(&stop));
    let mutator = thread::spawn(move || {
        let user = UserKey::name("race-user").unwrap();
        for i in 0..150_u32 {
            if s_m.load(Ordering::Acquire) {
                break;
            }
            let _ = e_m.set_master_gain(((i % 20) as f32) * 0.1);
            let _ = e_m.set_participant_gain(&user, ((i % 20) as f32) * 0.1);
            let _ = e_m.set_participant_muted(&user, i % 2 == 0);
            let _ = e_m.set_self_muted(i % 3 == 0);
            let _ = e_m.set_self_deafened(i % 5 == 0);
            let _ = e_m.set_ptt_active(i % 2 == 1);
            let _ = e_m.configure_dsp(AudioDspParams {
                aec_enabled: i % 2 == 0,
                noise_suppression_enabled: i % 3 == 0,
                agc_enabled: i % 4 == 0,
                transmission_mode: AudioTransmissionMode::PushToTalk,
                ..Default::default()
            });
            let aux_id = format!("aux-{}", i % 4);
            e_m.add_auxiliary_track(Arc::new(DummyAux(aux_id.clone())));
            if i % 3 == 0 {
                e_m.remove_auxiliary_track(&aux_id);
            }
            if i % 20 == 10 {
                let _ = h_m.trigger_stream_error(AudioDirection::Input, "DeviceChanged");
                let _ = h_m.trigger_stream_error(AudioDirection::Output, "DeviceChanged");
            }
            thread::sleep(Duration::from_millis(2));
        }
    });

    for _ in 0..40 {
        let _ = (
            engine.meter_snapshot(),
            engine.mixer_snapshot(),
            engine.health_snapshot(),
        );
        thread::sleep(Duration::from_millis(5));
    }
    stop.store(true, Ordering::Release);
    mutator.join().unwrap();
    engine.stop_capture().unwrap();
    engine.stop_playback().unwrap();
}
