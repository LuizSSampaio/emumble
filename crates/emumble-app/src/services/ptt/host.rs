//! Abstract [`ShortcutHost`] seam and `rune` / headless implementations.

use std::sync::{Arc, OnceLock};

use rune::{AppHandle, Shortcut, ShortcutError, ShortcutId, ShortcutPhase};

/// Abstract shortcut registration host enabling headless unit tests without a GUI window.
pub trait ShortcutHost: Send + Sync {
    /// Returns `true` when running in a headless CLI mode (`--tree`/`--snap`/`--settle`/`--script`).
    fn is_headless(&self) -> bool;

    /// Registers a hold-to-talk shortcut with stable portal ID and description.
    fn register_hold_shortcut_named(
        &self,
        shortcut: Shortcut,
        id: &str,
        description: &str,
        on_phase: Arc<dyn Fn(ShortcutPhase) + Send + Sync>,
    ) -> Result<ShortcutId, ShortcutError>;

    /// Unregisters a previously registered shortcut ID.
    fn unregister_shortcut(&self, id: ShortcutId) -> Result<(), ShortcutError>;
}

/// No-op [`ShortcutHost`] used when no live `rune` application handle is attached.
#[derive(Debug, Default)]
pub struct NoopShortcutHost;

impl ShortcutHost for NoopShortcutHost {
    fn is_headless(&self) -> bool {
        true
    }

    fn register_hold_shortcut_named(
        &self,
        _shortcut: Shortcut,
        _id: &str,
        _description: &str,
        _on_phase: Arc<dyn Fn(ShortcutPhase) + Send + Sync>,
    ) -> Result<ShortcutId, ShortcutError> {
        Err(ShortcutError::NotRunning)
    }

    fn unregister_shortcut(&self, _id: ShortcutId) -> Result<(), ShortcutError> {
        Ok(())
    }
}

/// [`ShortcutHost`] backed by [`rune::AppHandle`].
pub struct RuneShortcutHost<S: 'static> {
    handle_slot: Arc<OnceLock<AppHandle<S>>>,
}

impl<S: 'static> RuneShortcutHost<S> {
    /// Creates a host reading the lazily populated `AppHandle` slot.
    pub fn new(handle_slot: Arc<OnceLock<AppHandle<S>>>) -> Self {
        Self { handle_slot }
    }
}

impl<S: 'static> ShortcutHost for RuneShortcutHost<S> {
    fn is_headless(&self) -> bool {
        rune::is_headless()
    }

    fn register_hold_shortcut_named(
        &self,
        shortcut: Shortcut,
        id: &str,
        description: &str,
        on_phase: Arc<dyn Fn(ShortcutPhase) + Send + Sync>,
    ) -> Result<ShortcutId, ShortcutError> {
        let Some(handle) = self.handle_slot.get() else {
            return Err(ShortcutError::NotRunning);
        };
        handle.register_hold_shortcut_named(shortcut, id, description, move |_shell, ev, tx| {
            tx.live_only();
            on_phase(ev.phase);
        })
    }

    fn unregister_shortcut(&self, id: ShortcutId) -> Result<(), ShortcutError> {
        let Some(handle) = self.handle_slot.get() else {
            return Err(ShortcutError::NotRunning);
        };
        handle.unregister_shortcut(id)
    }
}
