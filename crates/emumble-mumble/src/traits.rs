//! Mumble protocol service boundary, DTOs, errors, and non-blocking stub client.

mod session;
mod stub;
#[cfg(test)]
mod tests;
mod types;

pub use session::{
    ClientIdentityProvider, ClientIdentityResolverFn, MumbleSessionControl,
    NoopClientIdentityProvider,
};
pub use stub::StubMumbleClient;
pub use types::{
    BoxFuture, MumbleClient, MumbleClientState, MumbleConnectRequest, MumbleError,
    PendingTofuChallenge, ServerPingInfo, TofuResolution,
};
