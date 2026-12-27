//! Editable Rune text buffers paired with plain form strings and ports.

use std::fmt;

use emumble_core::config::DEFAULT_MUMBLE_PORT;
use rune::TextEdit;

#[derive(Clone, Default)]
pub(crate) struct FieldBuffer {
    pub(crate) edit: TextEdit,
    synced: String,
    secure: bool,
}

impl FieldBuffer {
    pub(crate) fn new(value: impl Into<String>) -> Self {
        Self::build(value.into(), false)
    }

    pub(crate) fn secure(value: impl Into<String>) -> Self {
        Self::build(value.into(), true)
    }

    fn build(value: String, secure: bool) -> Self {
        let mut edit = TextEdit::new(value.clone());
        if secure {
            edit.set_secure(true);
        }
        Self {
            edit,
            synced: value,
            secure,
        }
    }

    pub(crate) fn sync_from(&mut self, value: &str) {
        if self.synced != value {
            *self = if self.secure {
                Self::secure(value)
            } else {
                Self::new(value)
            };
        }
    }

    pub(crate) fn sync_to(&mut self, value: &mut String) {
        if self.edit.text != self.synced {
            self.synced = self.edit.text.clone();
            *value = self.synced.clone();
        }
    }

    pub(crate) fn reconcile(&mut self, value: &mut String) {
        if self.edit.text != self.synced {
            self.synced = self.edit.text.clone();
            *value = self.synced.clone();
        } else if self.synced != *value {
            *self = if self.secure {
                Self::secure(value.clone())
            } else {
                Self::new(value.clone())
            };
        }
    }
}

impl fmt::Debug for FieldBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.secure {
            f.debug_struct("FieldBuffer")
                .field("secure", &true)
                .finish_non_exhaustive()
        } else {
            f.debug_struct("FieldBuffer")
                .field("text", &self.edit.text)
                .finish_non_exhaustive()
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PortBuffer {
    pub(crate) edit: TextEdit,
    synced_text: String,
    synced_port: u16,
}

impl Default for PortBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_MUMBLE_PORT)
    }
}

impl PortBuffer {
    pub(crate) fn new(port: u16) -> Self {
        let text = port.to_string();
        Self {
            edit: TextEdit::new(text.clone()),
            synced_text: text,
            synced_port: port,
        }
    }

    pub(crate) fn sync_from_port(&mut self, port: u16) {
        if self.synced_port != port {
            *self = Self::new(port);
        }
    }

    pub(crate) fn sync_to_port(&mut self, port: &mut u16) {
        if self.edit.text != self.synced_text {
            self.synced_text = self.edit.text.clone();
            if let Ok(parsed) = self.synced_text.trim().parse::<u16>()
                && parsed > 0
            {
                *port = parsed;
                self.synced_port = parsed;
            }
        }
    }

    pub(crate) fn parse_port(&mut self, current_port: u16) -> Result<u16, String> {
        self.sync_from_port(current_port);
        self.edit
            .text
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .ok_or_else(|| "port must be an integer between 1 and 65535".to_owned())
    }
}
