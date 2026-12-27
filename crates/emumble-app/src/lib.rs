//! Application shell library exposing structured logging, the async-to-UI bridge, and UI state.

pub mod bridge;
pub mod logging;
pub mod services;
pub mod state;
pub mod tray;
pub mod updater;

pub use bridge::{
    AppHandleWaker, BridgeConfig, BridgeError, BridgeHandle, LiveBackendHandler, RuneWaker,
    UiBridge,
};
pub use logging::{LogGuard, LoggingStatus, init_logging, try_init};
pub use services::{
    ConfigClientIdentityProvider, ConfigTofuStore, LiveServices, Phase1Services, StartupConfig,
    init_tls_provider, load_startup_config,
};
pub use state::{AppState, MAX_NOTIFICATIONS, PendingTofuChallenge, UiAction};
pub use tray::{TrayController, TrayStatus};

#[cfg(test)]
mod tests {
    use emumble_core::ConnectionPhase;

    use super::AppState;

    #[test]
    fn app_state_defaults_disconnected() {
        let state = AppState::default();
        assert_eq!(state.connection_phase, ConnectionPhase::Disconnected);
        assert!(!state.is_connected());
    }
}
