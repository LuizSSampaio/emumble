//! Synthetic UI sound effects, event cue tracking, and aux-track playback queue.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use emumble_audio::AuxiliaryAudioTrack;
use emumble_core::config::{SoundEffect, SoundSettings};
use emumble_core::{AppEvent, ConnectionPhase};

mod synth;
#[cfg(test)]
mod tests;

/// Stable engine auxiliary-track ID for UI sound effects.
pub(crate) const SOUND_EFFECT_TRACK_ID: &str = "ui-sound-effects";
const MAX_QUEUED_SAMPLES: usize = 48_000 * 2 * 3;

#[derive(Default)]
struct CueState {
    phase: Option<ConnectionPhase>,
    own_session: Option<u32>,
    users: HashMap<u32, u32>,
}

/// Decides which sound cues fire for app events and queues synthesized PCM on an aux track.
pub struct SoundEffects {
    settings: Mutex<SoundSettings>,
    track: Arc<SoundEffectTrack>,
    cues: Mutex<CueState>,
}

impl SoundEffects {
    pub fn new(settings: SoundSettings) -> Self {
        Self {
            settings: Mutex::new(settings),
            track: Arc::new(SoundEffectTrack::default()),
            cues: Mutex::new(CueState {
                phase: Some(ConnectionPhase::Disconnected),
                own_session: None,
                users: HashMap::new(),
            }),
        }
    }

    pub fn settings(&self) -> SoundSettings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_settings(&self, settings: SoundSettings) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = settings;
    }

    pub fn track(&self) -> Arc<dyn AuxiliaryAudioTrack> {
        Arc::clone(&self.track) as Arc<dyn AuxiliaryAudioTrack>
    }

    /// Queues `effect` when enabled by master/per-sound settings and non-zero volume.
    pub fn play(&self, effect: SoundEffect) -> bool {
        let settings = self.settings();
        if !settings.effect_enabled(effect) {
            return false;
        }
        let samples = synth::synthesize(effect, settings.volume_millis);
        if samples.is_empty() {
            return false;
        }
        self.track.enqueue(&samples);
        true
    }

    pub fn is_playing(&self) -> bool {
        self.track.has_pending()
    }

    pub fn clear(&self) {
        self.track.clear();
    }

    /// Updates cue tracking for `event` and returns the sound effect it should trigger.
    pub fn cue_for_event(&self, event: &AppEvent) -> Option<SoundEffect> {
        let mut cues = self.cues.lock().unwrap_or_else(|e| e.into_inner());
        match event {
            AppEvent::ConnectionStateChanged(phase) => {
                let previous = cues.phase.replace(*phase);
                match phase {
                    ConnectionPhase::Connecting
                        if previous != Some(ConnectionPhase::Connecting) =>
                    {
                        Some(SoundEffect::Connect)
                    }
                    ConnectionPhase::Disconnected
                        if previous != Some(ConnectionPhase::Disconnected) =>
                    {
                        cues.users.clear();
                        Some(SoundEffect::Disconnect)
                    }
                    _ => None,
                }
            }
            AppEvent::ServerSynced(snapshot) => {
                cues.own_session = Some(snapshot.own_session);
                cues.users = snapshot
                    .users
                    .iter()
                    .map(|user| (user.session, user.channel_id))
                    .collect();
                None
            }
            AppEvent::UserUpdated(user) => {
                if Some(user.session) == cues.own_session {
                    cues.users.insert(user.session, user.channel_id);
                    return None;
                }
                let previous_channel = cues.users.insert(user.session, user.channel_id);
                match previous_channel {
                    None => Some(SoundEffect::UserJoin),
                    Some(channel) if channel != user.channel_id => Some(SoundEffect::UserJoin),
                    Some(_) => None,
                }
            }
            AppEvent::UserRemoved { session, .. } => {
                let removed = cues.users.remove(session).is_some();
                (removed && Some(*session) != cues.own_session).then_some(SoundEffect::UserLeave)
            }
            _ => None,
        }
    }
}

#[derive(Default)]
struct SoundEffectTrack {
    pending: Mutex<VecDeque<f32>>,
}

impl SoundEffectTrack {
    fn enqueue(&self, samples: &[f32]) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let room = MAX_QUEUED_SAMPLES.saturating_sub(pending.len());
        let take = samples.len().min(room);
        pending.extend(samples[..take].iter().copied());
    }

    fn has_pending(&self) -> bool {
        !self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    fn clear(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

impl AuxiliaryAudioTrack for SoundEffectTrack {
    fn track_id(&self) -> &str {
        SOUND_EFFECT_TRACK_ID
    }

    fn gain(&self) -> f32 {
        1.0
    }

    fn is_muted(&self) -> bool {
        false
    }

    fn audible_when_deafened(&self) -> bool {
        true
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let len = out_interleaved.len();
        let available = pending.len().min(len);
        for slot in &mut out_interleaved[..available] {
            *slot = pending.pop_front().unwrap_or(0.0);
        }
        out_interleaved[available..].fill(0.0);
        available
    }
}
