pub mod audio;
pub mod bookmarks;
pub mod color_schemes;
pub mod identity;
pub mod migration;
pub mod overrides;
pub mod sounds;
pub mod tofu;
pub mod ui;
mod validation;
pub mod vdo;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};
use crate::storage::{self, FileSensitivity};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Returns [`EmumbleError::UnsupportedSchemaVersion`] when `version` exceeds the
/// current schema version supported by this build.
pub(crate) fn ensure_supported_schema_version(version: u32) -> Result<()> {
    if version > CURRENT_SCHEMA_VERSION {
        return Err(EmumbleError::UnsupportedSchemaVersion {
            found: version,
            max_supported: CURRENT_SCHEMA_VERSION,
        });
    }
    Ok(())
}

pub use audio::{
    AudioSettings, DEFAULT_MASTER_OUTPUT_GAIN, DEFAULT_OPUS_BITRATE_BPS, DEFAULT_OPUS_FRAME_MS,
    DEFAULT_PTT_RELEASE_DELAY_MS, DEFAULT_VAD_HOLD_MS, DEFAULT_VAD_THRESHOLD_DB,
    MAX_MASTER_OUTPUT_GAIN, MAX_OPUS_BITRATE_BPS, MAX_PTT_RELEASE_DELAY_MS, MAX_VAD_HOLD_MS,
    MAX_VAD_THRESHOLD_DB, MIN_MASTER_OUTPUT_GAIN, MIN_OPUS_BITRATE_BPS, MIN_VAD_THRESHOLD_DB,
    SUPPORTED_OPUS_FRAME_MS, TransmissionMode, clamp_master_output_gain,
};
pub use bookmarks::{
    BookmarksFile, BookmarksStore, DEFAULT_MUMBLE_PORT, ServerBookmark, ServerCredential,
};
pub use color_schemes::{
    ACCENT_COUNT, CURRENT_COLOR_SCHEME_SCHEMA_VERSION, ColorScheme, ColorSchemeLibrary,
    ThemeColors, ThemeVariant, ThemeVariantKind, builtin_color_scheme, builtin_color_schemes,
    color_scheme_file_path, is_builtin_color_scheme, validate_hex_color, validate_theme_id,
};
pub use identity::{
    ClientIdentityMeta, IdentitiesFile, IdentitiesStore, IdentityFormat, IdentityImportRequest,
    IdentityMaterial, compute_fingerprints, managed_relative_path, validate_identity_relative_path,
};
pub use migration::{
    LoadedVersioned, SCHEMA_VERSION_KEY, load_json_versioned, load_toml_versioned,
    noop_json_migration, noop_toml_migration, parse_json_versioned, parse_toml_versioned,
    serialize_toml_pretty,
};
pub use overrides::{
    DEFAULT_USER_VOLUME, MAX_USER_VOLUME, MIN_USER_VOLUME, UserLocalOverride, UserOverridesStore,
    clamp_user_volume, validate_user_volume,
};
pub use sounds::{
    DEFAULT_SOUND_VOLUME_MILLIS, MAX_SOUND_VOLUME_MILLIS, MIN_SOUND_VOLUME_MILLIS,
    SOUND_VOLUME_STEP_MILLIS, SoundEffect, SoundSettings,
};
pub use tofu::{
    TofuCertStore, TofuLookup, TrustedServerCert, normalize_sha1_hex, normalize_sha256_hex,
};
pub use ui::{UiDensity, UiSettings, UiTheme};
pub use vdo::{
    DEFAULT_VDO_SIGNALING_URL, EncoderPreference, MAX_CUSTOM_BITRATE_KBPS, MIN_CUSTOM_BITRATE_KBPS,
    TurnServerConfig, VdoEncoderPreference, VdoPreset, VdoSettings, VideoPreset,
};

/// Unified versioned application configuration stored in `config.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawAppConfig")]
pub struct AppConfig {
    // Declared first so TOML emits `schema_version` before nested tables.
    pub schema_version: u32,
    #[serde(default)]
    pub audio: AudioSettings,
    #[serde(default)]
    pub vdo: VdoSettings,
    #[serde(default)]
    pub ui: UiSettings,
    #[serde(default)]
    pub sounds: SoundSettings,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawAppConfig {
    #[serde(
        default,
        deserialize_with = "migration::deserialize_non_null_schema_version"
    )]
    schema_version: Option<u32>,
    #[serde(default)]
    audio: AudioSettings,
    #[serde(default)]
    vdo: VdoSettings,
    #[serde(default)]
    ui: UiSettings,
    #[serde(default)]
    sounds: SoundSettings,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            audio: AudioSettings::default(),
            vdo: VdoSettings::default(),
            ui: UiSettings::default(),
            sounds: SoundSettings::default(),
        }
    }
}

impl TryFrom<RawAppConfig> for AppConfig {
    type Error = EmumbleError;

    fn try_from(raw: RawAppConfig) -> Result<Self> {
        let version = raw.schema_version.unwrap_or(0);
        ensure_supported_schema_version(version)?;
        let cfg = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            audio: raw.audio,
            vdo: raw.vdo,
            ui: raw.ui,
            sounds: raw.sounds,
        };
        cfg.validate()?;
        Ok(cfg)
    }
}

impl AppConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates schema version and all nested audio, VDO.ninja, and UI settings.
    pub fn validate(&self) -> Result<()> {
        ensure_supported_schema_version(self.schema_version)?;
        self.audio.validate()?;
        self.vdo.validate()?;
        self.ui.validate()?;
        self.sounds.validate()?;
        Ok(())
    }

    /// Parses and validates a versioned TOML `config.toml` document.
    pub fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        parse_toml_versioned(raw, path, noop_toml_migration)
    }

    /// Loads and validates a versioned TOML `config.toml` file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        load_toml_versioned(path, noop_toml_migration)
    }

    /// Validates and serializes the configuration as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        self.validate()?;
        serialize_toml_pretty(self, path)
    }

    /// Atomically saves `config.toml` with [`FileSensitivity::Secret`] permissions
    /// because `vdo.turn_servers` may contain relay credentials.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_string(path)?;
        storage::write_atomic(path, content.as_bytes(), FileSensitivity::Secret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_config_defaults_roundtrip_migration_and_errors() {
        let mut cfg = AppConfig::new();
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        cfg.audio.transmission_mode = TransmissionMode::Vad;
        cfg.audio.opus_frame_ms = 10;
        cfg.vdo.turn_servers.push(
            TurnServerConfig::new(
                "turns:turn.example.org:5349",
                Some("u".to_owned()),
                Some("secret-turn".to_owned()),
            )
            .expect("turn"),
        );
        cfg.ui.theme = UiTheme::Light;
        cfg.ui.minimize_to_tray_on_close = true;
        cfg.sounds.volume_millis = 900;
        cfg.sounds.mute = false;

        let debug = format!("{cfg:?}");
        assert!(!debug.contains("secret-turn"));
        assert!(debug.contains("[REDACTED]"));

        let toml_text = cfg
            .to_toml_string(Path::new("config.toml"))
            .expect("serialize");
        let ver_idx = toml_text
            .find("schema_version = 1")
            .expect("schema_version");
        let audio_idx = toml_text.find("[audio]").expect("audio section");
        assert!(ver_idx < audio_idx, "toml_text=\n{toml_text}");

        let loaded = AppConfig::from_toml_str(&toml_text, Path::new("config.toml")).expect("load");
        assert!(!loaded.migrated);
        assert_eq!(loaded.value, cfg);
        assert_eq!(loaded.value.sounds.volume_millis, 900);
        assert!(!loaded.value.sounds.mute);

        let json_text = serde_json::to_string(&cfg).expect("json ser");
        let decoded_json: AppConfig = serde_json::from_str(&json_text).expect("json de");
        assert_eq!(decoded_json, cfg);

        // v0 migration + unknown field tolerance.
        let v0 = "[audio]\ntransmission_mode = \"continuous\"\nfuture_opt = 1\n[ui]\ndensity = \"compact\"\n";
        let migrated = AppConfig::from_toml_str(v0, Path::new("config.toml")).expect("v0 migrates");
        assert!(migrated.migrated);
        assert_eq!(migrated.source_version, 0);
        assert_eq!(migrated.value.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(
            migrated.value.audio.transmission_mode,
            TransmissionMode::Continuous
        );
        assert_eq!(migrated.value.ui.density, UiDensity::Compact);
        assert_eq!(migrated.value.vdo.signaling_url, DEFAULT_VDO_SIGNALING_URL);

        // Explicit null schema_version rejected in direct JSON.
        assert!(serde_json::from_str::<AppConfig>(r#"{"schema_version":null}"#).is_err());

        // Future schema version rejected.
        assert!(matches!(
            AppConfig::from_toml_str("schema_version = 2\n", Path::new("config.toml")),
            Err(EmumbleError::UnsupportedSchemaVersion {
                found: 2,
                max_supported: CURRENT_SCHEMA_VERSION
            })
        ));

        // Corrupt TOML rejected without leaking secret lines.
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("config.toml");
        let corrupt = "schema_version = 1\n[vdo]\ncredential = \"LEAK_ME\"\n[[bad\n";
        std::fs::write(&path, corrupt).expect("write corrupt");
        let err = AppConfig::load_from_path(&path).expect_err("corrupt must fail");
        match err {
            EmumbleError::ConfigParse { message, .. } => assert!(!message.contains("LEAK_ME")),
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(std::fs::read_to_string(&path).expect("re-read"), corrupt);

        // Atomic save uses 0o600 on Unix.
        let save_path = tmp.path().join("saved-config.toml");
        cfg.save_to_path(&save_path).expect("save");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&save_path)
                .expect("meta")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}
