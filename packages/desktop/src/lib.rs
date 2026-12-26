//! Client for the Pi Code server: wire types, the live-state reducer, the transport, the transcript's turns,
//! the session's tree and the lists of conversations.

pub mod api;
pub mod client;
pub mod format;
mod json;
pub mod live;
pub mod log;
pub mod overview;
pub mod patch;
pub mod paths;
pub mod protocol;
pub mod refs;
pub mod session;
pub mod subagents;
pub mod tool_result;
pub mod tree;
pub mod turns;
pub mod user_message;
