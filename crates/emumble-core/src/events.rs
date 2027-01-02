mod app_event;
mod audio_dto;
mod commands;
mod identity_dto;
mod models;
mod mumble;
mod settings_dto;
mod update_dto;
mod vdo_dto;

#[cfg(test)]
mod tests_audio;
#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_mumble;
#[cfg(test)]
mod tests_vdo;

pub use app_event::AppEvent;
pub use audio_dto::{
    AudioDeviceDirectionDto, AudioDeviceDto, AudioEngineHealthDto, AudioMeterDto,
    AudioMixerTelemetryDto, AudioSettingsUpdateDto, PttRegistrationStatusDto, SpeakerLevelDto,
};
pub use commands::BackendCommand;
pub use identity_dto::{ClientCertAlgorithmDto, ClientIdentitySummary, IdentityFormatDto};
pub use models::{ConnectionPhase, NoopUiWaker, NoticeLevel, TrustedServerCertSummary, UiWaker};
pub use mumble::{
    AdminUserAction, ChannelCreateSpec, ChannelEditSpec, ChatTarget, MumbleBanEntry, MumbleChannel,
    MumblePermissionDenied, MumbleRegisteredUser, MumbleServerConfig, MumbleServerSnapshot,
    MumbleUser, MumbleUserStats, RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle,
    SanitizedTextMessage, ServerPingSummary, VoiceLinkMetrics, VoiceTargetChannelSpec,
    VoiceTransportKind,
};
pub use settings_dto::AppSettingsSnapshot;
pub use update_dto::{APP_VERSION, UpdatePhaseDto, UpdateStatusDto};
pub use vdo_dto::{
    CaptureSourceDto, CaptureSourceKindDto, CaptureThumbnailDto, VdoChannelStreamDto,
    VdoChannelSwitchPolicy, VdoMetricsDto, VdoPublishStartDto, VdoRoleDto, VdoSignalingStateDto,
    VdoStreamInfoDto, VdoStreamStateDto, VdoSubscribeArgsDto, VdoVideoCodecDto,
};
