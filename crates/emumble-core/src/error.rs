use std::path::PathBuf;

/// Unified error type shared across all `emumble` workspace crates.
#[derive(Debug, thiserror::Error)]
pub enum EmumbleError {
    #[error("failed to resolve application directory: {0}")]
    PathResolution(String),

    #[error("storage I/O error at {}: {source}", .path.display())]
    StorageIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse configuration at {}: {message}", .path.display())]
    ConfigParse { path: PathBuf, message: String },

    #[error("unsupported schema version {found} (max supported {max_supported})")]
    UnsupportedSchemaVersion { found: u32, max_supported: u32 },

    #[error("validation failed: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("audio error: {0}")]
    Audio(String),

    #[error("media error: {0}")]
    Media(String),

    #[error("vdo.ninja error: {0}")]
    Vdo(String),
}

impl EmumbleError {
    pub fn storage_io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::StorageIo {
            path: path.into(),
            source,
        }
    }

    pub fn config_parse(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::ConfigParse {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }
}

/// Convenience result alias using [`EmumbleError`].
pub type Result<T> = std::result::Result<T, EmumbleError>;

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io::{self, ErrorKind};

    use super::*;

    fn assert_error_bounds<T: std::error::Error + Send + Sync + 'static>() {}

    #[test]
    fn error_implements_send_sync_error() {
        assert_error_bounds::<EmumbleError>();
    }

    #[test]
    fn storage_io_preserves_source_and_path() {
        let io_err = io::Error::new(ErrorKind::PermissionDenied, "denied");
        let err = EmumbleError::storage_io("/tmp/test.toml", io_err);

        let source = err
            .source()
            .expect("StorageIo must expose source io::Error");
        assert!(source.to_string().contains("denied"));

        let display = err.to_string();
        assert!(display.contains("/tmp/test.toml"), "display={display}");
        assert!(display.contains("denied"), "display={display}");

        let debug = format!("{err:?}");
        assert!(debug.contains("StorageIo"), "debug={debug}");
    }

    #[test]
    fn display_formatting_for_all_variants() {
        let cases = [
            (
                EmumbleError::PathResolution("missing HOME".to_owned()),
                "missing HOME",
                "PathResolution",
            ),
            (
                EmumbleError::config_parse("/etc/emumble/config.toml", "unexpected token"),
                "/etc/emumble/config.toml",
                "ConfigParse",
            ),
            (
                EmumbleError::UnsupportedSchemaVersion {
                    found: 99,
                    max_supported: 1,
                },
                "unsupported schema version 99 (max supported 1)",
                "UnsupportedSchemaVersion",
            ),
            (
                EmumbleError::validation("port must be non-zero"),
                "port must be non-zero",
                "Validation",
            ),
            (
                EmumbleError::not_found("bookmark missing"),
                "bookmark missing",
                "NotFound",
            ),
            (
                EmumbleError::Protocol("handshake failed".to_owned()),
                "handshake failed",
                "Protocol",
            ),
            (
                EmumbleError::Audio("device unavailable".to_owned()),
                "device unavailable",
                "Audio",
            ),
            (
                EmumbleError::Media("encoder init failed".to_owned()),
                "encoder init failed",
                "Media",
            ),
            (
                EmumbleError::Vdo("signaling closed".to_owned()),
                "signaling closed",
                "Vdo",
            ),
        ];

        for (err, expected_substr, expected_variant) in cases {
            let display = err.to_string();
            let debug = format!("{err:?}");
            assert!(
                display.contains(expected_substr),
                "display '{display}' did not contain '{expected_substr}'"
            );
            assert!(
                debug.contains(expected_variant),
                "debug '{debug}' did not contain '{expected_variant}'"
            );
        }

        let parse_err = EmumbleError::config_parse("/tmp/bad.toml", "bad syntax");
        assert!(parse_err.to_string().contains("bad syntax"));
        assert!(parse_err.source().is_none());
    }
}
