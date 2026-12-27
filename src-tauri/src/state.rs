use std::sync::Arc;

use tokio::sync::Mutex;
use wtfsonos_core::{
    Caller, Controller, ControllerConfig, Result, SonosController, discovery::NetworkDiscovery,
    soap::SoapClient, store::Store,
};
use wtfsonos_mcp::clients::Clients;
use wtfsonos_pc_audio::LocalPcAudio;

use crate::{desktop::Desktop, poller::Poller, updates::Updates, window::Flyout};

/// Shared by every Tauri command. Tests build it from fakes.
pub struct AppState {
    pub controller: Arc<dyn Controller>,
    /// The reason instead, when PC sound could not start: the rest of the app still works.
    pub pc_audio: Result<Arc<dyn LocalPcAudio>>,
    pub clients: Clients,
    pub store: Store,
    pub desktop: Arc<dyn Desktop>,
    pub(crate) poller: Poller,
    pub(crate) flyout: Flyout,
    pub(crate) updates: Updates,
    /// Held while a setting is applied to Windows and saved, so that two changes cannot mix.
    pub(crate) changing_settings: Mutex<()>,
    /// Held while a window is made, so that two clicks cannot make it twice.
    pub(crate) opening: Mutex<()>,
}

impl AppState {
    pub fn new(
        controller: Arc<dyn Controller>,
        pc_audio: Result<Arc<dyn LocalPcAudio>>,
        clients: Clients,
        store: Store,
        desktop: Arc<dyn Desktop>,
    ) -> Self {
        Self {
            controller,
            pc_audio,
            clients,
            store,
            desktop,
            poller: Poller::default(),
            flyout: Flyout::default(),
            updates: Updates::default(),
            changing_settings: Mutex::default(),
            opening: Mutex::default(),
        }
    }
}

/// The controller this process uses for real speakers.
pub fn controller(caller: Caller, store: Store) -> Result<Arc<dyn Controller>> {
    Ok(Arc::new(SonosController::new(ControllerConfig {
        caller,
        discovery: Arc::new(NetworkDiscovery::new(store.clone())),
        store,
        clips: wtfsonos_pc_audio::clip_host().ok(),
        timeout: SoapClient::DEFAULT_TIMEOUT,
    })?))
}
