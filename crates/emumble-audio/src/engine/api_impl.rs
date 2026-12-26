//! [`AudioEngine`] trait implementation for [`super::LiveAudioEngine`].

use std::sync::atomic::Ordering;
use std::sync::mpsc;

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;

use super::LiveAudioEngine;
use super::state::WorkerCommand;
use crate::platform::AudioPlatformInfo;
use crate::traits::{
    AudioCaptureStatus, AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine,
    AudioEngineState, AudioError, AudioMeterSnapshot, AudioMixerSnapshot, AudioPlaybackStatus,
    AudioStreamConfig, DEFAULT_GAIN, MixerChannelState, MixerParticipantGain, validate_gain,
};

impl AudioEngine for LiveAudioEngine {
    fn list_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        self.shared.hal.enumerate_devices(direction)
    }

    fn meter_snapshot(&self) -> AudioMeterSnapshot {
        *self.shared.meter_snapshot.lock().expect("meter")
    }

    fn set_self_muted(&self, muted: bool) -> Result<(), EmumbleError> {
        self.shared.self_muted.store(muted, Ordering::Release);
        self.shared.mixer_snapshot.lock().expect("mixer").self_muted = muted;
        self.shared.wake_worker();
        Ok(())
    }

    fn set_self_deafened(&self, deafened: bool) -> Result<(), EmumbleError> {
        self.shared.self_deafened.store(deafened, Ordering::Release);
        self.shared
            .mixer_snapshot
            .lock()
            .expect("mixer")
            .self_deafened = deafened;
        self.shared.wake_worker();
        Ok(())
    }

    fn engine_state(&self) -> AudioEngineState {
        self.shared.engine_state()
    }

    fn capture_status(&self) -> AudioCaptureStatus {
        self.shared.capture_status.lock().expect("cap").clone()
    }

    fn playback_status(&self) -> AudioPlaybackStatus {
        self.shared.playback_status.lock().expect("pb").clone()
    }

    fn mixer_snapshot(&self) -> AudioMixerSnapshot {
        self.shared.mixer_snapshot.lock().expect("mixer").clone()
    }

    fn set_master_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        self.shared
            .master_gain_bits
            .store(gain.to_bits(), Ordering::Release);
        self.shared
            .mixer_snapshot
            .lock()
            .expect("mixer")
            .master_gain = gain;
        self.shared.wake_worker();
        Ok(())
    }

    fn set_participant_gain(&self, user: &UserKey, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        {
            let mut list = self.shared.participant_overrides.lock().expect("overrides");
            if let Some(entry) = list.iter_mut().find(|e| &e.user == user) {
                entry.gain = gain;
            } else {
                list.push(MixerParticipantGain::new(user.clone(), gain, false)?);
            }
        }
        {
            let mut snap = self.shared.mixer_snapshot.lock().expect("mixer");
            if let Some(ch) = snap.channels.iter_mut().find(|c| &c.user == user) {
                ch.gain = gain;
            } else {
                snap.channels.push(MixerChannelState {
                    user: user.clone(),
                    gain,
                    muted: false,
                    speaking: false,
                    rms: 0.0,
                    peak: 0.0,
                });
            }
        }
        self.shared
            .overrides_generation
            .fetch_add(1, Ordering::Release);
        Ok(())
    }

    fn set_participant_muted(&self, user: &UserKey, muted: bool) -> Result<(), EmumbleError> {
        {
            let mut list = self.shared.participant_overrides.lock().expect("overrides");
            if let Some(entry) = list.iter_mut().find(|e| &e.user == user) {
                entry.muted = muted;
            } else {
                list.push(MixerParticipantGain::new(
                    user.clone(),
                    DEFAULT_GAIN,
                    muted,
                )?);
            }
        }
        {
            let mut snap = self.shared.mixer_snapshot.lock().expect("mixer");
            if let Some(ch) = snap.channels.iter_mut().find(|c| &c.user == user) {
                ch.muted = muted;
            } else {
                snap.channels.push(MixerChannelState {
                    user: user.clone(),
                    gain: DEFAULT_GAIN,
                    muted,
                    speaking: false,
                    rms: 0.0,
                    peak: 0.0,
                });
            }
        }
        self.shared
            .overrides_generation
            .fetch_add(1, Ordering::Release);
        Ok(())
    }

    fn set_ptt_active(&self, active: bool) -> Result<(), EmumbleError> {
        self.shared.ptt_held.store(active, Ordering::Release);
        self.shared.wake_worker();
        Ok(())
    }

    fn configure_dsp(&self, params: AudioDspParams) -> Result<(), EmumbleError> {
        params.validate()?;
        *self.shared.dsp_params.lock().expect("dsp params") = params;
        self.shared.dsp_generation.fetch_add(1, Ordering::Release);
        self.shared.wake_worker();
        Ok(())
    }

    fn start_capture(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let tx = self.worker_sender();
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        tx.send(WorkerCommand::StartCapture {
            config,
            reply: reply_tx,
        })
        .map_err(|_| AudioError::InvalidState("audio worker stopped".to_owned()))?;
        self.shared.wake_worker();
        reply_rx
            .recv()
            .map_err(|_| AudioError::InvalidState("audio worker dropped reply".to_owned()))?
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        let Some(tx) = self.existing_worker_sender() else {
            return Ok(());
        };
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if tx
            .send(WorkerCommand::StopCapture { reply: reply_tx })
            .is_err()
        {
            return Ok(());
        }
        self.shared.wake_worker();
        reply_rx.recv().unwrap_or(Ok(()))
    }

    fn start_playback(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let tx = self.worker_sender();
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        tx.send(WorkerCommand::StartPlayback {
            config,
            reply: reply_tx,
        })
        .map_err(|_| AudioError::InvalidState("audio worker stopped".to_owned()))?;
        self.shared.wake_worker();
        reply_rx
            .recv()
            .map_err(|_| AudioError::InvalidState("audio worker dropped reply".to_owned()))?
    }

    fn stop_playback(&self) -> Result<(), EmumbleError> {
        let Some(tx) = self.existing_worker_sender() else {
            return Ok(());
        };
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if tx
            .send(WorkerCommand::StopPlayback { reply: reply_tx })
            .is_err()
        {
            return Ok(());
        }
        self.shared.wake_worker();
        reply_rx.recv().unwrap_or(Ok(()))
    }

    fn backend_info(&self) -> AudioPlatformInfo {
        self.shared.hal.platform_info()
    }
}
