//! The MCP server as `tests/server.rs` drives it: the real [`wtfsonos_mcp::serve_stdio`] on the
//! speakers the test names, with PC sound and announcement clips that touch nothing.
//!
//! Arguments: the data folder, then the speakers' addresses.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use async_trait::async_trait;
use wtfsonos_core::{
    Caller, ControllerConfig, Error, Result, SonosController,
    clips::{ClipHost, HostedClip},
    discovery::StaticDiscovery,
    store::Store,
    types::Announcement,
};
use wtfsonos_mcp::Services;
use wtfsonos_pc_audio::FakePcAudio;

struct Clips;

#[async_trait]
impl ClipHost for Clips {
    async fn host(&self, _: &Announcement, _: &[SocketAddr]) -> Result<HostedClip> {
        Ok(HostedClip {
            url: "http://127.0.0.1:9/clip.wav".to_owned(),
            duration: Duration::from_millis(10),
            guard: Box::new(()),
        })
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    assert!(wtfsonos_core::loopback_only(), "only the tests may start this");
    let mut args = std::env::args().skip(1);
    let store = Store::new(args.next().ok_or_else(|| Error::System("no data folder".to_owned()))?);
    let speakers = args.filter_map(|a| a.parse().ok()).collect();
    let controller = SonosController::new(ControllerConfig {
        caller: Caller::Assistant,
        store: store.clone(),
        discovery: Arc::new(StaticDiscovery(speakers)),
        clips: Some(Arc::new(Clips)),
        timeout: Duration::from_secs(2),
    })?;
    wtfsonos_mcp::serve_stdio(Services {
        controller: Arc::new(controller),
        pc_audio: Arc::new(FakePcAudio::default()),
        store,
    })
    .await
}
