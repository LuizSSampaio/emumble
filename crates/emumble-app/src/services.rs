//! Decoupled Phase 1 stub services and live Mumble + Audio + Media + VDO services.

pub mod audio_bridge;
pub mod audio_init;
mod audio_preview;
mod live;
mod passphrase_cache;
mod phase1;
pub mod ptt;
pub mod sound_effects;
pub mod vdo_audio;
pub mod vdo_lifecycle;
pub mod vdo_media_bridge;

pub use audio_bridge::MumbleAudioBridge;
pub use live::{ConfigClientIdentityProvider, ConfigTofuStore, LiveServices};
pub use passphrase_cache::IdentityPassphraseCache;
pub use phase1::{Phase1Services, StartupConfig, init_tls_provider, load_startup_config};
pub use ptt::{NoopShortcutHost, PttController, RuneShortcutHost, ShortcutHost};
pub use sound_effects::SoundEffects;
pub use vdo_audio::{VdoAudioBridge, VdoAuxAudioTrack};
pub use vdo_lifecycle::{VdoChannelLifecycle, VdoChannelLifecycleArgs};
pub use vdo_media_bridge::{VdoDecodedFrameStore, VdoMediaBridge};
