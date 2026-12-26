//! Live media pipeline coordinator combining screen capture, loopback, and encoding.

mod live;
mod state;
mod traits_impl;

pub use live::LiveMediaPipeline;
