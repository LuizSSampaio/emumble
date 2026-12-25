//! Decoupled Phase 1 domain service wiring and non-panicking startup helpers.

use std::fmt;
use std::sync::Arc;

use emumble_audio::{AudioEngine, StubAudioEngine};
use emumble_core::{AppPaths, ConfigStore, EmumbleError, NoopUiWaker, NoticeLevel, UiWaker};
use emumble_media::{MediaPipeline, StubMediaPipeline};
use emumble_mumble::{MumbleClient, StubMumbleClient};
use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};

/// Holds the four decoupled Phase 1 domain service implementations behind trait objects.
///
/// Every Phase 1 service is an honest stub that never fabricates live connections,
/// audio/media capture success, or VDO.ninja streaming state.
#[derive(Clone)]
pub struct Phase1Services {
    pub mumble: Arc<dyn MumbleClient>,
    pub audio: Arc<dyn AudioEngine>,
    pub media: Arc<dyn MediaPipeline>,
    pub vdo: Arc<dyn VdoCoordinator>,
}

impl Phase1Services {
    /// Constructs default Phase 1 stub services with a no-op [`UiWaker`].
    pub fn new() -> Self {
        Self::with_waker(Arc::new(NoopUiWaker))
    }

    /// Constructs Phase 1 stub services wired to the supplied [`UiWaker`].
    pub fn with_waker(waker: Arc<dyn UiWaker>) -> Self {
        Self {
            mumble: Arc::new(StubMumbleClient::with_waker(Arc::clone(&waker))),
            audio: Arc::new(StubAudioEngine::new()),
            media: Arc::new(StubMediaPipeline::new()),
            vdo: Arc::new(StubVdoCoordinator::with_waker(waker)),
        }
    }

    /// Logs a concise, secret-free summary of the initialized Phase 1 service seams.
    pub fn log_summary(&self) {
        let audio_info = self.audio.backend_info();
        let media_info = self.media.platform_info();
        tracing::info!(
            mumble_phase = ?self.mumble.phase(),
            audio_state = ?self.audio.engine_state(),
            audio_backend = ?audio_info.primary_backend,
            media_state = ?self.media.pipeline_state(),
            media_display_server = ?media_info.display_server,
            vdo_signaling_state = ?self.vdo.signaling_state(),
            "initialized Phase 1 domain service stubs"
        );
    }
}

impl Default for Phase1Services {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Phase1Services {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Phase1Services")
            .field("mumble_phase", &self.mumble.phase())
            .field("audio_state", &self.audio.engine_state())
            .field("audio_backend", &self.audio.backend_info().primary_backend)
            .field("media_state", &self.media.pipeline_state())
            .field(
                "media_display_server",
                &self.media.platform_info().display_server,
            )
            .field("vdo_signaling_state", &self.vdo.signaling_state())
            .finish()
    }
}

/// Non-panicking result of resolving [`AppPaths`] and opening [`ConfigStore`] at startup.
#[derive(Debug)]
pub struct StartupConfig {
    pub paths: Option<AppPaths>,
    pub store: Option<ConfigStore>,
    pub notices: Vec<(NoticeLevel, String)>,
}

/// Opens [`ConfigStore`] read-only when `paths_result` succeeded.
///
/// Missing config files yield defaults; path resolution errors or corrupt/unsupported
/// files are recorded as UI notifications and logged without panicking or overwriting
/// existing files on disk.
pub fn load_startup_config(paths_result: Result<AppPaths, EmumbleError>) -> StartupConfig {
    let paths = match paths_result {
        Ok(paths) => paths,
        Err(err) => {
            tracing::warn!(
                error = %err,
                "failed to resolve application directories; using stderr-only logging and default settings"
            );
            return StartupConfig {
                paths: None,
                store: None,
                notices: vec![(
                    NoticeLevel::Warning,
                    format!(
                        "Could not resolve application directories: {err}. Continuing with stderr-only logging and default settings."
                    ),
                )],
            };
        }
    };

    match ConfigStore::open(paths.clone()) {
        Ok(store) => {
            tracing::info!(
                config_dir = %paths.config_dir.display(),
                data_dir = %paths.data_dir.display(),
                bookmarks = store.bookmarks().len(),
                trusted_certs = store.trusted_certs().len(),
                identities = store.identities().len(),
                "configuration store loaded"
            );
            StartupConfig {
                paths: Some(paths),
                store: Some(store),
                notices: Vec::new(),
            }
        }
        Err(err) => {
            tracing::error!(
                error = %err,
                config_dir = %paths.config_dir.display(),
                data_dir = %paths.data_dir.display(),
                "failed to open configuration store; existing files left untouched"
            );
            StartupConfig {
                paths: Some(paths),
                store: None,
                notices: vec![(
                    NoticeLevel::Error,
                    format!(
                        "Failed to load configuration: {err}. Existing files were left untouched; continuing with default settings."
                    ),
                )],
            }
        }
    }
}

/// Installs the workspace-standard `rustls` `aws-lc-rs` crypto provider via `emumble-mumble`.
///
/// Returns an error notice tuple if installation fails instead of panicking.
pub fn init_tls_provider() -> Option<(NoticeLevel, String)> {
    match emumble_mumble::install_crypto_provider() {
        Ok(()) => None,
        Err(err) => {
            tracing::error!(error = %err, "failed to install rustls aws-lc-rs crypto provider");
            Some((
                NoticeLevel::Error,
                format!("TLS crypto provider initialization failed: {err}"),
            ))
        }
    }
}
