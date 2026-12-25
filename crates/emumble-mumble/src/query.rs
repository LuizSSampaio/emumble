//! UDP Mumble server ping query codec and multi-family probe client.

mod codec;
#[cfg(test)]
mod tests;
mod udp;

use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::ids::ServerEndpointKey;
use thiserror::Error;

use crate::traits::MumbleError;

pub use codec::{
    LEGACY_PING_QUERY_LEN, LEGACY_PING_RESPONSE_LEN, PROTO_PING_HEADER, decode_ping_response,
    encode_legacy_ping, encode_proto_ping,
};
pub use udp::ping_server_udp;

/// Errors raised during Mumble UDP server ping queries.
#[derive(Debug, Error)]
pub enum QueryError {
    #[error("UDP ping timeout must be greater than zero")]
    InvalidTimeout,

    #[error("failed to resolve UDP endpoint {host}:{port}: {source}")]
    Resolve {
        host: String,
        port: u16,
        #[source]
        source: std::io::Error,
    },

    #[error("DNS lookup returned no socket addresses for {0}")]
    NoAddresses(ServerEndpointKey),

    #[error("UDP ping socket I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("UDP ping to {endpoint} timed out after {timeout:?}")]
    Timeout {
        endpoint: ServerEndpointKey,
        timeout: Duration,
    },
}

impl From<QueryError> for EmumbleError {
    fn from(err: QueryError) -> Self {
        Self::Protocol(err.to_string())
    }
}

impl From<QueryError> for MumbleError {
    fn from(err: QueryError) -> Self {
        Self::InvalidRequest(err.to_string())
    }
}
