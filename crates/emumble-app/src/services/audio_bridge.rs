//! Cross-domain bridge connecting `LiveAudioEngine` to `LiveMumbleClient` and `ConfigStore`.

mod capture;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;

use emumble_audio::{
    AudioEngine, LiveAudioEngine, SpeakerAudioFrame, VoiceCaptureSink, VoicePlaybackSource,
};
use emumble_core::{
    AppEvent, ConfigStore, ConnectionPhase, EmumbleError, MumbleServerSnapshot, MumbleUser,
    ServerId, UserKey, UserOverrideKey,
};
use emumble_mumble::{LiveMumbleClient, SpeakerPcmFrame};

use self::capture::CaptureAccumulator;

fn user_key_for_user(user: &MumbleUser) -> UserKey {
    if let Some(hash) = user.cert_hash.as_deref()
        && let Ok(key) = UserKey::cert_hash(hash)
    {
        return key;
    }
    if let Ok(key) = UserKey::name(&user.name) {
        return key;
    }
    transient_session_key(user.session)
}

fn transient_session_key(session_id: u32) -> UserKey {
    UserKey::name(format!("session-{session_id}")).expect("valid transient session key")
}

/// Bridges decoded speaker playback and 48 kHz mono capture between `LiveAudioEngine` and
/// `LiveMumbleClient`, resolving per-user overrides from `ConfigStore` for bookmarked servers.
pub struct MumbleAudioBridge {
    mumble: Arc<LiveMumbleClient>,
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    engine_slot: OnceLock<Arc<LiveAudioEngine>>,
    has_bookmark: AtomicBool,
    active_bookmark_id: Mutex<Option<ServerId>>,
    session_users: RwLock<HashMap<u32, UserKey>>,
    applied_overrides: Mutex<HashMap<UserKey, (f32, bool)>>,
    playback_scratch: Mutex<Vec<SpeakerPcmFrame>>,
    capture: Mutex<CaptureAccumulator>,
}

impl MumbleAudioBridge {
    /// Creates a new bridge wired to `mumble` and optional persistent `config_store`.
    pub fn new(
        mumble: Arc<LiveMumbleClient>,
        config_store: Option<Arc<Mutex<ConfigStore>>>,
        opus_frame_ms: u16,
    ) -> Self {
        Self {
            mumble,
            config_store,
            engine_slot: OnceLock::new(),
            has_bookmark: AtomicBool::new(false),
            active_bookmark_id: Mutex::new(None),
            session_users: RwLock::new(HashMap::new()),
            applied_overrides: Mutex::new(HashMap::new()),
            playback_scratch: Mutex::new(Vec::with_capacity(16)),
            capture: Mutex::new(CaptureAccumulator::new(opus_frame_ms)),
        }
    }

    /// Binds the [`LiveAudioEngine`] so playback pulls can synchronize persisted user overrides.
    pub fn attach_engine(&self, engine: Arc<LiveAudioEngine>) {
        let _ = self.engine_slot.set(engine);
    }

    /// Sets or clears the currently active bookmark ID for per-user override persistence.
    pub fn set_active_bookmark_id(&self, bookmark_id: Option<ServerId>) {
        let mut guard = self
            .active_bookmark_id
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let changed = *guard != bookmark_id;
        let clearing = bookmark_id.is_none();
        self.has_bookmark.store(!clearing, Ordering::Release);
        *guard = bookmark_id;
        drop(guard);

        if changed || clearing {
            self.applied_overrides
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            if let Some(engine) = self.engine_slot.get() {
                engine.clear_participant_overrides();
            }
        }
    }

    /// Returns the active bookmark ID if the session was started from a saved server bookmark.
    pub fn active_bookmark_id(&self) -> Option<ServerId> {
        self.active_bookmark_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Updates the configured Opus frame duration (`10` or `20` ms), clearing partial buffers.
    pub fn set_opus_frame_ms(&self, frame_ms: u16) {
        self.capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_frame_ms(frame_ms);
    }

    /// Records a user override applied by a UI command so `pull_frames` does not re-apply it.
    pub fn record_applied_override(&self, user: &UserKey, gain: f32, muted: bool) {
        self.applied_overrides
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(user.clone(), (gain, muted));
    }

    /// Replaces the session-to-user map from an authoritative [`MumbleServerSnapshot`].
    pub fn sync_from_snapshot(&self, snapshot: &MumbleServerSnapshot) {
        let keys: Vec<UserKey> = {
            let mut map = self
                .session_users
                .write()
                .unwrap_or_else(|e| e.into_inner());
            map.clear();
            snapshot
                .users
                .iter()
                .map(|user| {
                    let key = user_key_for_user(user);
                    map.insert(user.session, key.clone());
                    key
                })
                .collect()
        };
        for key in &keys {
            self.sync_bookmark_override_if_needed(key);
        }
    }

    /// Updates tracked session user keys in response to live Mumble [`AppEvent`]s.
    pub fn on_app_event(&self, event: &AppEvent) {
        match event {
            AppEvent::ServerSynced(snapshot) => self.sync_from_snapshot(snapshot),
            AppEvent::UserUpdated(user) => {
                let key = user_key_for_user(user);
                {
                    let mut map = self
                        .session_users
                        .write()
                        .unwrap_or_else(|e| e.into_inner());
                    map.insert(user.session, key.clone());
                }
                self.sync_bookmark_override_if_needed(&key);
            }
            AppEvent::UserRemoved { session, .. } => {
                self.session_users
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(session);
            }
            AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected) => {
                self.session_users
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
                self.applied_overrides
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
                if let Some(engine) = self.engine_slot.get() {
                    engine.clear_participant_overrides();
                }
                self.capture
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .reset();
            }
            _ => {}
        }
    }

    fn resolve_user_key(&self, session_id: u32) -> UserKey {
        if let Some(key) = self
            .session_users
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&session_id)
            .cloned()
        {
            return key;
        }
        if let Some(snapshot) = self.mumble.server_snapshot() {
            self.sync_from_snapshot(&snapshot);
            if let Some(key) = self
                .session_users
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(&session_id)
                .cloned()
            {
                return key;
            }
        }
        transient_session_key(session_id)
    }

    fn sync_bookmark_override_if_needed(&self, user: &UserKey) {
        if !self.has_bookmark.load(Ordering::Acquire) {
            return;
        }
        {
            let applied = self
                .applied_overrides
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if applied.contains_key(user) {
                return;
            }
        }
        let Some(engine) = self.engine_slot.get() else {
            return;
        };
        let Some(store) = self.config_store.as_ref() else {
            return;
        };
        let Some(server_id) = self.active_bookmark_id() else {
            return;
        };
        let (gain, muted) = {
            let guard = store.lock().unwrap_or_else(|e| e.into_inner());
            guard.effective_user_override(&UserOverrideKey::new(server_id, user.clone()))
        };
        let _ = engine.set_participant_gain(user, gain);
        let _ = engine.set_participant_muted(user, muted);
        self.applied_overrides
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(user.clone(), (gain, muted));
    }
}

impl VoicePlaybackSource for MumbleAudioBridge {
    fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, now: Instant) {
        let mut scratch = self
            .playback_scratch
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        scratch.clear();
        let _ = self.mumble.pull_playback_pcm(&mut scratch, now);
        if scratch.is_empty() {
            return;
        }

        for frame in scratch.iter_mut() {
            let user = self.resolve_user_key(frame.session_id);
            self.sync_bookmark_override_if_needed(&user);
            out.push(SpeakerAudioFrame {
                user,
                session_id: frame.session_id,
                pcm_48khz: std::mem::take(&mut frame.pcm),
                channels: u16::try_from(frame.channels).unwrap_or(1),
            });
        }
    }
}

impl VoiceCaptureSink for MumbleAudioBridge {
    fn push_capture_frame(
        &self,
        pcm_48khz_mono: &[f32],
        transmitting: bool,
    ) -> Result<(), EmumbleError> {
        self.capture.lock().unwrap_or_else(|e| e.into_inner()).push(
            &self.mumble,
            pcm_48khz_mono,
            transmitting,
        )
    }
}
