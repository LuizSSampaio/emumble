use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use emumble_app::services::{PttController, ShortcutHost};
use emumble_audio::{
    AudioCaptureStatus, AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine,
    AudioEngineState, AudioMeterSnapshot, AudioMixerSnapshot, AudioPlatformInfo,
    AudioPlaybackStatus, AudioStreamConfig, current_platform_audio_info,
};
use emumble_core::{PttRegistrationStatusDto, UserKey};
use rune::{Key, KeyEvent, KeyPlatform, Mods, Shortcut, ShortcutError, ShortcutId, ShortcutPhase};

use crate::helpers::{TEST_WAIT_TIMEOUT, wait_until};

type PhaseCallback = Arc<dyn Fn(ShortcutPhase) + Send + Sync>;

struct MockShortcutHost {
    headless: AtomicBool,
    next_id: AtomicU32,
    next_result: Mutex<Result<(), ShortcutError>>,
    callbacks: Mutex<HashMap<ShortcutId, PhaseCallback>>,
    registered_count: AtomicU32,
    unregistered_ids: Mutex<Vec<ShortcutId>>,
}

impl MockShortcutHost {
    fn new(headless: bool, next_result: Result<(), ShortcutError>) -> Self {
        Self {
            headless: AtomicBool::new(headless),
            next_id: AtomicU32::new(1),
            next_result: Mutex::new(next_result),
            callbacks: Mutex::new(HashMap::new()),
            registered_count: AtomicU32::new(0),
            unregistered_ids: Mutex::new(Vec::new()),
        }
    }

    fn set_next_result(&self, res: Result<(), ShortcutError>) {
        *self.next_result.lock().unwrap() = res;
    }

    fn emit_phase(&self, id: ShortcutId, phase: ShortcutPhase) {
        if let Some(cb) = self.callbacks.lock().unwrap().get(&id).cloned() {
            cb(phase);
        }
    }
}

impl ShortcutHost for MockShortcutHost {
    fn is_headless(&self) -> bool {
        self.headless.load(Ordering::Acquire)
    }

    fn register_hold_shortcut_named(
        &self,
        _shortcut: Shortcut,
        _id: &str,
        _description: &str,
        on_phase: Arc<dyn Fn(ShortcutPhase) + Send + Sync>,
    ) -> Result<ShortcutId, ShortcutError> {
        self.registered_count.fetch_add(1, Ordering::Relaxed);
        let res = self.next_result.lock().unwrap().clone();
        res?;
        let id = ShortcutId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.callbacks.lock().unwrap().insert(id, on_phase);
        Ok(id)
    }

    fn unregister_shortcut(&self, id: ShortcutId) -> Result<(), ShortcutError> {
        self.callbacks.lock().unwrap().remove(&id);
        self.unregistered_ids.lock().unwrap().push(id);
        Ok(())
    }
}

struct RecordingPttAudio {
    ptt_active: AtomicBool,
}

impl RecordingPttAudio {
    fn new() -> Self {
        Self {
            ptt_active: AtomicBool::new(false),
        }
    }

    fn is_ptt_active(&self) -> bool {
        self.ptt_active.load(Ordering::Acquire)
    }
}

impl AudioEngine for RecordingPttAudio {
    fn list_devices(
        &self,
        _direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, emumble_core::EmumbleError> {
        Ok(Vec::new())
    }
    fn meter_snapshot(&self) -> AudioMeterSnapshot {
        AudioMeterSnapshot::default()
    }
    fn set_self_muted(&self, _muted: bool) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn set_self_deafened(&self, _deafened: bool) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn engine_state(&self) -> AudioEngineState {
        AudioEngineState::Stopped
    }
    fn capture_status(&self) -> AudioCaptureStatus {
        AudioCaptureStatus::default()
    }
    fn playback_status(&self) -> AudioPlaybackStatus {
        AudioPlaybackStatus::default()
    }
    fn mixer_snapshot(&self) -> AudioMixerSnapshot {
        AudioMixerSnapshot::default()
    }
    fn set_master_gain(&self, _gain: f32) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn set_participant_gain(
        &self,
        _user: &UserKey,
        _gain: f32,
    ) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn set_participant_muted(
        &self,
        _user: &UserKey,
        _muted: bool,
    ) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn set_ptt_active(&self, active: bool) -> Result<(), emumble_core::EmumbleError> {
        self.ptt_active.store(active, Ordering::Release);
        Ok(())
    }
    fn configure_dsp(&self, _params: AudioDspParams) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn start_capture(&self, _config: AudioStreamConfig) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn stop_capture(&self) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn start_playback(&self, _config: AudioStreamConfig) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn stop_playback(&self) -> Result<(), emumble_core::EmumbleError> {
        Ok(())
    }
    fn backend_info(&self) -> AudioPlatformInfo {
        current_platform_audio_info()
    }
}

#[test]
fn ptt_controller_portal_fallback_headless_and_unregister() {
    let recorder = Arc::new(RecordingPttAudio::new());
    let audio: Arc<dyn AudioEngine> = recorder.clone();
    let statuses = Arc::new(Mutex::new(Vec::<PttRegistrationStatusDto>::new()));
    let push_status = {
        let s = Arc::clone(&statuses);
        Arc::new(move |st: PttRegistrationStatusDto| s.lock().unwrap().push(st))
    };

    // Headless skips portal registration cleanly.
    let headless_host = Arc::new(MockShortcutHost::new(true, Ok(())));
    let headless_ptt = PttController::new(
        headless_host.clone(),
        Arc::clone(&audio),
        push_status.clone(),
    );
    headless_ptt.set_shortcut(Some("space".to_owned()));
    assert_eq!(headless_ptt.status(), PttRegistrationStatusDto::Unbound);
    assert_eq!(headless_host.registered_count.load(Ordering::Relaxed), 0);

    // Unsupported portal enables in-window key capture + focus loss release fallback.
    let host = Arc::new(MockShortcutHost::new(
        false,
        Err(ShortcutError::Unsupported),
    ));
    let ptt = PttController::new(host.clone(), Arc::clone(&audio), push_status);
    ptt.set_shortcut(Some("ctrl+space".to_owned()));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        matches!(
            ptt.status(),
            PttRegistrationStatusDto::PortalUnsupported { .. }
        )
    }));
    assert!(ptt.is_fallback_active());

    let space_ctrl = KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods: Mods {
            ctrl: true,
            cmd: !cfg!(target_os = "macos"),
            ..Mods::NONE
        },
    };
    assert!(ptt.handle_key_event_down(&space_ctrl, None, None, None, KeyPlatform::Linux, false));
    assert!(recorder.is_ptt_active());
    assert!(ptt.handle_focus_change(false));
    assert!(!recorder.is_ptt_active());

    // Key down -> modifier release drops held fallback PTT cleanly.
    assert!(ptt.handle_key_event_down(&space_ctrl, None, None, None, KeyPlatform::Linux, false));
    assert!(recorder.is_ptt_active());
    assert!(ptt.handle_modifiers(Mods::NONE));
    assert!(!recorder.is_ptt_active());

    // PermissionDenied maps to PortalDenied.
    host.set_next_result(Err(ShortcutError::PermissionDenied));
    ptt.set_shortcut(Some("f13".to_owned()));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        matches!(ptt.status(), PttRegistrationStatusDto::PortalDenied { .. })
    }));

    // Successful global registration tracks phases and unregisters on change/shutdown.
    host.set_next_result(Ok(()));
    ptt.set_shortcut(Some("f14".to_owned()));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        matches!(
            ptt.status(),
            PttRegistrationStatusDto::Active { global: true, .. }
        )
    }));
    assert!(!ptt.is_fallback_active());
    host.emit_phase(ShortcutId(1), ShortcutPhase::Pressed);
    assert!(recorder.is_ptt_active());
    host.emit_phase(ShortcutId(1), ShortcutPhase::Released);
    assert!(!recorder.is_ptt_active());

    ptt.shutdown();
    assert_eq!(
        host.unregistered_ids.lock().unwrap().as_slice(),
        &[ShortcutId(1)]
    );
    assert!(!recorder.is_ptt_active());
}
