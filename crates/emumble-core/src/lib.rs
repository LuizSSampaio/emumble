pub mod config;
pub mod error;
pub mod events;
pub mod ids;
pub mod paths;
pub mod permissions;
pub mod storage;
pub mod store;
pub mod util;

pub use config::{
    AppConfig, CURRENT_SCHEMA_VERSION, ServerBookmark, ServerCredential, SoundEffect, SoundSettings,
};
pub use error::{EmumbleError, Result};
pub use events::{
    APP_VERSION, AdminUserAction, AppEvent, AppSettingsSnapshot, AudioDeviceDirectionDto,
    AudioDeviceDto, AudioEngineHealthDto, AudioMeterDto, AudioMixerTelemetryDto,
    AudioSettingsUpdateDto, BackendCommand, CaptureSourceDto, CaptureSourceKindDto,
    CaptureThumbnailDto, ChannelCreateSpec, ChannelEditSpec, ChatTarget, ClientCertAlgorithmDto,
    ClientIdentitySummary, ConnectionPhase, IdentityFormatDto, MumbleBanEntry, MumbleChannel,
    MumblePermissionDenied, MumbleRegisteredUser, MumbleServerConfig, MumbleServerSnapshot,
    MumbleUser, MumbleUserStats, NoopUiWaker, NoticeLevel, PttRegistrationStatusDto, RichTextBlock,
    RichTextBlockKind, RichTextSpan, RichTextStyle, SanitizedTextMessage, ServerPingSummary,
    SpeakerLevelDto, TrustedServerCertSummary, UiWaker, UpdatePhaseDto, UpdateStatusDto,
    VdoChannelStreamDto, VdoChannelSwitchPolicy, VdoMetricsDto, VdoPublishStartDto, VdoRoleDto,
    VdoSignalingStateDto, VdoStreamInfoDto, VdoStreamStateDto, VdoSubscribeArgsDto,
    VdoVideoCodecDto, VoiceLinkMetrics, VoiceTargetChannelSpec, VoiceTransportKind,
};
pub use ids::{IdentityId, ServerEndpointKey, ServerId, UserKey, UserOverrideKey};
pub use paths::{AppPaths, TargetPlatform};
pub use storage::{FileSensitivity, read_optional_bytes, read_optional_string, write_atomic};
pub use store::ConfigStore;
pub use util::{
    Redacted, current_unix_timestamp, lock_unpoisoned, sanitize_clamped, sanitize_sample,
    validate_gain, validate_non_empty_id,
};
