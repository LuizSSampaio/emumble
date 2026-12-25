use emumble_core::error::EmumbleError;
use thiserror::Error;

/// Errors produced by the Mumble voice transport, Opus codec, packetizer, or jitter buffer.
#[derive(Debug, Error)]
pub enum VoiceError {
    #[error("invalid voice configuration: {0}")]
    InvalidConfig(String),

    #[error("opus codec error: {0}")]
    Opus(#[from] opus::Error),

    #[error("voice packetizer error: {0}")]
    Packetizer(String),

    #[error("voice transport I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("voice transport closed")]
    Closed,
}

impl From<VoiceError> for EmumbleError {
    fn from(err: VoiceError) -> Self {
        Self::Protocol(err.to_string())
    }
}
