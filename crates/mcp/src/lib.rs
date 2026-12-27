//! The local MCP server, and connecting AI clients to it.
//!
//! Standard output carries the protocol, so nothing here may print to it. Logs go to standard
//! error.

mod args;
pub mod clients;
mod links;
mod tools;
mod views;

use std::{io::Write, sync::Arc};

use rmcp::{ServiceExt, service::ServerInitializeError, transport::stdio};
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

struct Server {
    services: Services,
}

/// Serves MCP over standard input and output until the client disconnects.
pub async fn serve_stdio(services: Services) -> Result<()> {
    let failed = |e: &dyn std::fmt::Display| Error::System(e.to_string());
    log("serving on standard input and output");
    let running = match (Server { services }).serve(stdio()).await {
        Ok(running) => running,
        // The client left before it asked for anything.
        Err(ServerInitializeError::ConnectionClosed(_)) => return Ok(()),
        Err(error) => return Err(failed(&error)),
    };
    running.waiting().await.map_err(|e| failed(&e))?;
    Ok(())
}

/// One line on standard error. A client that no longer reads it must not stop the server.
fn log(message: &str) {
    let _ = writeln!(std::io::stderr(), "wtfsonos mcp: {message}");
}
