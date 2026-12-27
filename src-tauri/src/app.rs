//! The tray app. Lane shell adds the tray, windows, poller, hotkeys and art proxy.

use tauri::{Builder, Runtime, ipc::Invoke};
use wtfsonos_core::{Caller, Error, Result, store::Store};
use wtfsonos_mcp::clients::{Clients, UserFolders};

use crate::{AppState, app_commands, speaker_commands, state};

pub fn run() -> Result<()> {
    let store = Store::new(Store::default_folder()?);
    let controller = state::controller(Caller::Person, store.clone())?;
    let program = std::env::current_exe().map_err(|e| Error::System(e.to_string()))?;
    let state = AppState {
        pc_audio: wtfsonos_pc_audio::start(controller.clone(), store.clone()),
        clients: Clients::new(UserFolders::of_this_user()?, program),
        controller,
        store,
    };
    build(tauri::Builder::default(), state)
        // Must stay first: a second start only wakes the first one.
        .plugin(tauri_plugin_single_instance::init(|_, _, _| {}))
        .run(tauri::generate_context!())
        .map_err(|e| Error::System(e.to_string()))
}

/// Everything the real app and the tests share.
pub fn build<R: Runtime>(builder: Builder<R>, state: AppState) -> Builder<R> {
    builder.manage(state).invoke_handler(commands())
}

fn commands<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    let (speakers, app) = (speaker_commands::handler(), app_commands::handler());
    move |invoke| {
        if speaker_commands::NAMES.contains(&invoke.message.command()) {
            speakers(invoke)
        } else {
            app(invoke)
        }
    }
}
