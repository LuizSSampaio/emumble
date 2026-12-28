//! First-use setup wizard step and draft state models.

use emumble_core::{AppSettingsSnapshot, AudioDeviceDirectionDto};

/// Ordered pages displayed by the first-use setup wizard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SetupWizardStep {
    #[default]
    Welcome,
    Devices,
    Voice,
    Processing,
    Finish,
}

impl SetupWizardStep {
    pub const ALL: [Self; 5] = [
        Self::Welcome,
        Self::Devices,
        Self::Voice,
        Self::Processing,
        Self::Finish,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Welcome => 0,
            Self::Devices => 1,
            Self::Voice => 2,
            Self::Processing => 3,
            Self::Finish => 4,
        }
    }

    pub const fn number(self) -> usize {
        self.index() + 1
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Welcome => "Welcome",
            Self::Devices => "Devices",
            Self::Voice => "Voice Mode",
            Self::Processing => "Processing",
            Self::Finish => "Finish",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Devices => "devices",
            Self::Voice => "voice",
            Self::Processing => "processing",
            Self::Finish => "finish",
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::Devices),
            Self::Devices => Some(Self::Voice),
            Self::Voice => Some(Self::Processing),
            Self::Processing => Some(Self::Finish),
            Self::Finish => None,
        }
    }

    pub const fn previous(self) -> Option<Self> {
        match self {
            Self::Welcome => None,
            Self::Devices => Some(Self::Welcome),
            Self::Voice => Some(Self::Devices),
            Self::Processing => Some(Self::Voice),
            Self::Finish => Some(Self::Processing),
        }
    }
}

/// Modal state for the first-use setup wizard draft before it is saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupWizardState {
    pub open: bool,
    pub step: SetupWizardStep,
    pub draft: AppSettingsSnapshot,
    pub audio_picker: Option<AudioDeviceDirectionDto>,
    pub ptt_capture_active: bool,
    pub save_error: Option<String>,
}

impl SetupWizardState {
    pub fn opened_from(snapshot: &AppSettingsSnapshot) -> Self {
        Self {
            open: true,
            step: SetupWizardStep::Welcome,
            draft: snapshot.clone(),
            audio_picker: None,
            ptt_capture_active: false,
            save_error: None,
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.step = SetupWizardStep::Welcome;
        self.audio_picker = None;
        self.ptt_capture_active = false;
        self.save_error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_navigate_in_order_and_expose_progress() {
        assert_eq!(SetupWizardStep::ALL.len(), 5);
        assert_eq!(SetupWizardStep::Welcome.number(), 1);
        assert_eq!(SetupWizardStep::Finish.number(), 5);
        assert_eq!(SetupWizardStep::Welcome.previous(), None);
        assert_eq!(SetupWizardStep::Finish.next(), None);
        for step in SetupWizardStep::ALL {
            if let Some(next) = step.next() {
                assert_eq!(next.previous(), Some(step));
                assert_eq!(next.index(), step.index() + 1);
            }
        }
    }

    #[test]
    fn opened_from_clones_snapshot_and_close_clears_transient_state() {
        let snapshot = AppSettingsSnapshot::default();
        let mut state = SetupWizardState::opened_from(&snapshot);
        assert!(state.open);
        assert_eq!(state.draft, snapshot);
        state.audio_picker = Some(AudioDeviceDirectionDto::Input);
        state.ptt_capture_active = true;
        state.save_error = Some("boom".to_owned());
        state.close();
        assert!(!state.open);
        assert_eq!(state.step, SetupWizardStep::Welcome);
        assert!(state.audio_picker.is_none());
        assert!(!state.ptt_capture_active);
        assert!(state.save_error.is_none());
    }
}
