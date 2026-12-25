//! Mumble protocol service boundary, DTOs, errors, and non-blocking stub client.

mod stub;
#[cfg(test)]
mod tests;
mod types;

pub use stub::StubMumbleClient;
pub use types::{
    BoxFuture, MumbleClient, MumbleClientState, MumbleConnectRequest, MumbleError,
    PendingTofuChallenge, ServerPingInfo, TofuResolution,
};
