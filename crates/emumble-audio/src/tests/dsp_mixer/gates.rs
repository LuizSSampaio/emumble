use crate::{
    AudioDspParams, AudioTransmissionMode, INTERNAL_FRAME_SAMPLES_MONO, PttGate, TransmissionGate,
    VadGate,
};

#[test]
fn ptt_gate_opens_immediately_holds_exact_release_tail_and_is_idempotent() {
    let mut ptt = PttGate::new(150).expect("valid release delay");
    assert!(!ptt.is_transmitting());

    // Press opens immediately; repeated press is idempotent.
    assert!(ptt.step_10ms(true));
    assert!(ptt.step_10ms(true));
    assert!(ptt.is_key_held());

    // Release holds for exact 15 ticks (150 ms), then closes on tick 16.
    for tick in 0..15 {
        assert!(
            ptt.step_10ms(false),
            "PTT release tail should remain open at tick {tick}"
        );
    }
    assert!(!ptt.step_10ms(false), "PTT should close after 150 ms tail");
    assert!(!ptt.is_transmitting());

    // Repeated release does not re-arm tail.
    assert!(!ptt.step_10ms(false));

    // Zero release delay closes immediately on release tick.
    let mut zero_ptt = PttGate::new(0).unwrap();
    assert!(zero_ptt.step_10ms(true));
    assert!(!zero_ptt.step_10ms(false));
}

#[test]
fn vad_gate_rejects_short_transient_and_holds_tail() {
    let mut vad = VadGate::new(-30.0, 20, 250).expect("valid VAD params");
    let loud = [0.25_f32; INTERNAL_FRAME_SAMPLES_MONO]; // ~ -12 dBFS
    let quiet = [1e-5_f32; INTERNAL_FRAME_SAMPLES_MONO]; // ~ -96 dBFS

    // Single 10 ms transient frame (< 20 ms attack) must NOT open VAD.
    assert!(!vad.process_frame(&loud));
    assert!(vad.attack_progress() > 0.0 && vad.attack_progress() < 1.0);
    assert!(!vad.process_frame(&quiet));
    assert_eq!(vad.attack_progress(), 0.0);

    // Two consecutive loud frames (20 ms) open the gate.
    assert!(!vad.process_frame(&loud));
    assert!(vad.process_frame(&loud));
    assert!(vad.is_open());
    assert!(vad.last_dbfs() > -20.0);

    // Drops below threshold: remains open for exact 25 frames (250 ms), closes on frame 26.
    for tick in 0..25 {
        assert!(
            vad.process_frame(&quiet),
            "VAD hold tail should remain open at tick {tick}"
        );
    }
    assert!(!vad.process_frame(&quiet), "VAD should close after hold");
}

#[test]
fn transmission_gate_respects_continuous_and_self_mute_deafen() {
    let mut gate = TransmissionGate::default();
    let mut params = AudioDspParams {
        transmission_mode: AudioTransmissionMode::Continuous,
        vad_attack_ms: 30,
        ..Default::default()
    };
    gate.apply_params(&params).unwrap();

    let silence = [0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let st = gate.evaluate_10ms(&silence);
    assert!(st.transmitting);

    gate.self_muted = true;
    assert!(!gate.evaluate_10ms(&silence).transmitting);

    gate.self_muted = false;
    gate.self_deafened = true;
    assert!(!gate.evaluate_10ms(&silence).transmitting);

    // Invalid vad_attack_ms rejected.
    params.vad_attack_ms = AudioDspParams::MAX_VAD_ATTACK_MS + 1;
    assert!(gate.apply_params(&params).is_err());
}
