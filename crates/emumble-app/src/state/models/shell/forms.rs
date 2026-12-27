//! Quick Connect, bookmark editor, and saved username form models with Rune text buffers.

use std::fmt;

use emumble_core::config::DEFAULT_MUMBLE_PORT;
use emumble_core::{IdentityId, ServerId};

use super::super::shell_fields::{FieldBuffer, PortBuffer};

/// Inline or modal form for ad-hoc server connections.
#[derive(Clone)]
pub struct QuickConnectForm {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub identity_id: Option<IdentityId>,
    pub error: Option<String>,
    pub(crate) host_buf: FieldBuffer,
    pub(crate) port_buf: PortBuffer,
    pub(crate) username_buf: FieldBuffer,
    pub(crate) password_buf: FieldBuffer,
}

impl Default for QuickConnectForm {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_MUMBLE_PORT,
            username: String::new(),
            password: String::new(),
            identity_id: None,
            error: None,
            host_buf: FieldBuffer::new(String::new()),
            port_buf: PortBuffer::default(),
            username_buf: FieldBuffer::new(String::new()),
            password_buf: FieldBuffer::secure(String::new()),
        }
    }
}

impl PartialEq for QuickConnectForm {
    fn eq(&self, other: &Self) -> bool {
        self.host == other.host
            && self.port == other.port
            && self.username == other.username
            && self.password == other.password
            && self.identity_id == other.identity_id
            && self.error == other.error
    }
}

impl Eq for QuickConnectForm {}

impl fmt::Debug for QuickConnectForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickConnectForm")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field(
                "password",
                &(!self.password.is_empty()).then_some("[REDACTED]"),
            )
            .field("identity_id", &self.identity_id)
            .field("error", &self.error)
            .finish()
    }
}

impl QuickConnectForm {
    pub(crate) fn sync_from_fields(&mut self) {
        self.host_buf.sync_from(&self.host);
        self.port_buf.sync_from_port(self.port);
        self.username_buf.sync_from(&self.username);
        self.password_buf.sync_from(&self.password);
    }

    pub(crate) fn sync_host(&mut self) {
        self.host_buf.sync_to(&mut self.host);
    }

    pub(crate) fn sync_port(&mut self) {
        self.port_buf.sync_to_port(&mut self.port);
    }

    pub(crate) fn sync_username(&mut self) {
        self.username_buf.sync_to(&mut self.username);
    }

    pub(crate) fn sync_password(&mut self) {
        self.password_buf.sync_to(&mut self.password);
    }

    pub(crate) fn collect_fields(&mut self) {
        self.host_buf.reconcile(&mut self.host);
        self.port_buf.sync_from_port(self.port);
        self.port_buf.sync_to_port(&mut self.port);
        self.username_buf.reconcile(&mut self.username);
        self.password_buf.reconcile(&mut self.password);
    }
}

/// Editable saved username/password pair for the bookmark editor.
#[derive(Clone)]
pub struct BookmarkCredentialDraft {
    pub username: String,
    pub password: String,
    pub(crate) username_buf: FieldBuffer,
    pub(crate) password_buf: FieldBuffer,
}

impl Default for BookmarkCredentialDraft {
    fn default() -> Self {
        Self::new(String::new(), String::new())
    }
}

impl BookmarkCredentialDraft {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        let username = username.into();
        let password = password.into();
        Self {
            username_buf: FieldBuffer::new(username.clone()),
            password_buf: FieldBuffer::secure(password.clone()),
            username,
            password,
        }
    }

    pub(crate) fn sync_from_fields(&mut self) {
        self.username_buf.sync_from(&self.username);
        self.password_buf.sync_from(&self.password);
    }

    pub(crate) fn sync_username(&mut self) {
        self.username_buf.sync_to(&mut self.username);
    }

    pub(crate) fn sync_password(&mut self) {
        self.password_buf.sync_to(&mut self.password);
    }

    pub(crate) fn collect_fields(&mut self) {
        self.username_buf.reconcile(&mut self.username);
        self.password_buf.reconcile(&mut self.password);
    }
}

impl PartialEq for BookmarkCredentialDraft {
    fn eq(&self, other: &Self) -> bool {
        self.username == other.username && self.password == other.password
    }
}

impl Eq for BookmarkCredentialDraft {}

impl fmt::Debug for BookmarkCredentialDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BookmarkCredentialDraft")
            .field("username", &self.username)
            .field(
                "password",
                &(!self.password.is_empty()).then_some("[REDACTED]"),
            )
            .finish()
    }
}

/// Form state for adding or editing a saved server bookmark.
#[derive(Clone)]
pub struct BookmarkEditor {
    pub editing: Option<ServerId>,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub saved_credentials: Vec<BookmarkCredentialDraft>,
    pub identity_id: Option<IdentityId>,
    pub auto_connect: bool,
    pub error: Option<String>,
    pub(crate) label_buf: FieldBuffer,
    pub(crate) host_buf: FieldBuffer,
    pub(crate) port_buf: PortBuffer,
    pub(crate) username_buf: FieldBuffer,
    pub(crate) password_buf: FieldBuffer,
}

impl Default for BookmarkEditor {
    fn default() -> Self {
        Self {
            editing: None,
            label: String::new(),
            host: String::new(),
            port: DEFAULT_MUMBLE_PORT,
            username: String::new(),
            password: String::new(),
            saved_credentials: Vec::new(),
            identity_id: None,
            auto_connect: false,
            error: None,
            label_buf: FieldBuffer::new(String::new()),
            host_buf: FieldBuffer::new(String::new()),
            port_buf: PortBuffer::default(),
            username_buf: FieldBuffer::new(String::new()),
            password_buf: FieldBuffer::secure(String::new()),
        }
    }
}

impl PartialEq for BookmarkEditor {
    fn eq(&self, other: &Self) -> bool {
        self.editing == other.editing
            && self.label == other.label
            && self.host == other.host
            && self.port == other.port
            && self.username == other.username
            && self.password == other.password
            && self.saved_credentials == other.saved_credentials
            && self.identity_id == other.identity_id
            && self.auto_connect == other.auto_connect
            && self.error == other.error
    }
}

impl Eq for BookmarkEditor {}

impl fmt::Debug for BookmarkEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BookmarkEditor")
            .field("editing", &self.editing)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field(
                "password",
                &(!self.password.is_empty()).then_some("[REDACTED]"),
            )
            .field("saved_credentials", &self.saved_credentials)
            .field("identity_id", &self.identity_id)
            .field("auto_connect", &self.auto_connect)
            .field("error", &self.error)
            .finish()
    }
}

impl BookmarkEditor {
    pub(crate) fn sync_from_fields(&mut self) {
        self.label_buf.sync_from(&self.label);
        self.host_buf.sync_from(&self.host);
        self.port_buf.sync_from_port(self.port);
        self.username_buf.sync_from(&self.username);
        self.password_buf.sync_from(&self.password);
        for credential in &mut self.saved_credentials {
            credential.sync_from_fields();
        }
    }

    pub(crate) fn sync_label(&mut self) {
        self.label_buf.sync_to(&mut self.label);
    }

    pub(crate) fn sync_host(&mut self) {
        self.host_buf.sync_to(&mut self.host);
    }

    pub(crate) fn sync_port(&mut self) {
        self.port_buf.sync_to_port(&mut self.port);
    }

    pub(crate) fn sync_username(&mut self) {
        self.username_buf.sync_to(&mut self.username);
    }

    pub(crate) fn sync_password(&mut self) {
        self.password_buf.sync_to(&mut self.password);
    }

    pub(crate) fn collect_fields(&mut self) {
        self.label_buf.reconcile(&mut self.label);
        self.host_buf.reconcile(&mut self.host);
        self.port_buf.sync_from_port(self.port);
        self.port_buf.sync_to_port(&mut self.port);
        self.username_buf.reconcile(&mut self.username);
        self.password_buf.reconcile(&mut self.password);
        for credential in &mut self.saved_credentials {
            credential.collect_fields();
        }
    }
}
