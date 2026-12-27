use std::sync::Arc;

use wtfsonos_core::{
    Caller, Controller, ControllerConfig, Result, SonosController, discovery::StaticDiscovery,
    soap::SoapClient, store::Store,
};
use wtfsonos_mcp::clients::Clients;
use wtfsonos_pc_audio::LocalPcAudio;

/// Shared by every Tauri command. Tests build it from fakes.
pub struct AppState {
    pub controller: Arc<dyn Controller>,
    /// The reason instead, when PC sound could not start: the rest of the app still works.
    pub pc_audio: Result<Arc<dyn LocalPcAudio>>,
    pub clients: Clients,
    pub store: Store,
}

/// The controller this process uses for real speakers.
pub fn controller(caller: Caller, store: Store) -> Result<Arc<dyn Controller>> {
    Ok(Arc::new(SonosController::new(ControllerConfig {
        caller,
        store,
        // Becomes network discovery when lane core-control adds it to `wtfsonos_core::discovery`.
        discovery: Arc::new(StaticDiscovery::default()),
        clips: wtfsonos_pc_audio::clip_host().ok(),
        timeout: SoapClient::DEFAULT_TIMEOUT,
    })?))
}
