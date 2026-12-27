mod audio_dto;
mod commands;
mod commands_debug;
#[allow(clippy::module_inception)]
mod events;
mod events_debug;
mod identity_dto;
mod models;
mod mumble_actions;
mod mumble_state;
mod settings_dto;
mod vdo_dto;

#[cfg(test)]
mod tests_audio;
#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_mumble;
#[cfg(test)]
mod tests_vdo;
pub mod update_dto;

pub use audio_dto::{
    AudioDeviceDirectionDto, AudioDeviceDto, AudioEngineHealthDto, AudioMeterDto,
    AudioMixerTelemetryDto, AudioSettingsUpdateDto, PttRegistrationStatusDto, SpeakerLevelDto,
};
pub use commands::BackendCommand;
pub use events::AppEvent;
pub use identity_dto::{ClientCertAlgorithmDto, ClientIdentitySummary, IdentityFormatDto};
pub use models::{ConnectionPhase, NoopUiWaker, NoticeLevel, TrustedServerCertSummary, UiWaker};
pub use mumble_actions::{
    AdminUserAction, ChannelCreateSpec, ChannelEditSpec, ChatTarget, SanitizedTextMessage,
    VoiceTargetChannelSpec,
};
pub use mumble_state::{
    MumbleBanEntry, MumbleChannel, MumblePermissionDenied, MumbleRegisteredUser,
    MumbleServerConfig, MumbleServerSnapshot, MumbleUser, MumbleUserStats, RichTextBlock,
    RichTextBlockKind, RichTextSpan, RichTextStyle, ServerPingSummary, VoiceLinkMetrics,
    VoiceTransportKind,
};
pub use settings_dto::{
    AppSettingsSnapshot, CaptureSourceDto, CaptureSourceKindDto, CaptureThumbnailDto,
};
pub use update_dto::{APP_VERSION, UpdatePhaseDto, UpdateStatusDto};
pub use vdo_dto::{
    VdoChannelStreamDto, VdoChannelSwitchPolicy, VdoMetricsDto, VdoPublishStartDto, VdoRoleDto,
    VdoSignalingStateDto, VdoStreamInfoDto, VdoStreamStateDto, VdoSubscribeArgsDto,
    VdoVideoCodecDto,
};
