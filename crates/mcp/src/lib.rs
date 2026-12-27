//! The local MCP server, and connecting AI clients to it.
//!
//! Standard output carries the protocol, so nothing here may print to it.

pub mod clients;

use std::sync::Arc;

use wtfsonos_core::{Controller, Error, Result, store::Store};
use wtfsonos_pc_audio::PcAudio;

/// What the tools work with.
#[derive(Clone)]
pub struct Services {
    /// Must be made with `Caller::Assistant`, which enforces the volume cap.
    pub controller: Arc<dyn Controller>,
    pub pc_audio: Arc<dyn PcAudio>,
    /// Read only: `AssistantSettings` say which tools are allowed.
    pub store: Store,
}

/// Serves MCP over standard input and output until the client disconnects.
pub async fn serve_stdio(_services: Services) -> Result<()> {
    Err(Error::NotImplemented("the MCP server"))
}
