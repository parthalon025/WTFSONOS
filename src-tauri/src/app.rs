//! Starts the tray app and connects its parts.

use tauri::{AppHandle, Builder, Context, Manager, RunEvent, Runtime, async_runtime, ipc::Invoke};
use tokio::time::{Duration, sleep};
use wtfsonos_core::{
    Caller, Error, Result, events,
    store::Store,
    types::{AppWindow, Settings},
};
use wtfsonos_mcp::clients::{Clients, UserFolders};

pub use crate::app_commands::restore_windows_settings;
use crate::{
    AppState, MINIMIZED, app_commands, art, desktop::WindowsDesktop, log, poller, speaker_commands,
    state, updates, window,
};

pub fn run(minimized: bool) -> Result<()> {
    let store = Store::new(Store::default_folder()?);
    log::to_file(store.folder());
    let autostart = tauri_plugin_autostart::Builder::new()
        // The installer's template removes the startup entry by this name.
        .app_name("WTFSONOS")
        .arg(MINIMIZED);
    build(tauri::Builder::default())
        // Must stay first: a second start only wakes the first one.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == MINIMIZED) {
                open_flyout(app);
            }
        }))
        .plugin(autostart.build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            // Here and not earlier: a second start ends before this, and must not touch PC sound.
            start(app.handle(), store)?;
            if !minimized {
                open_flyout(app.handle());
            }
            Ok(())
        })
        .build(context())
        .map_err(|e| Error::System(e.to_string()))?
        .run(on_run_event);
    Ok(())
}

/// What the app does when it is told about its own life.
pub fn on_run_event<R: Runtime>(app: &AppHandle<R>, event: RunEvent) {
    match event {
        // Without a code, it is only that no window is left. The app lives in the tray.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        // Every end of the app, also when Windows signs out or shuts down. The process goes as
        // soon as this returns, so it waits.
        RunEvent::Exit => async_runtime::block_on(app_commands::release_speaker(app)),
        _ => {}
    }
}

/// Windows, permissions and content policy, as configured.
pub fn context<R: Runtime>() -> Context<R> {
    tauri::generate_context!()
}

/// Everything the real app and the tests share. The caller adds the [`AppState`].
pub fn build<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(commands())
        .register_asynchronous_uri_scheme_protocol(art::SCHEME, art::respond)
        .on_window_event(window::on_event)
}

/// Starts the work that goes on while no window is open. Returns at once.
pub fn start_background<R: Runtime>(app: &AppHandle<R>) {
    async_runtime::spawn(poller::run(app.clone()));

    let state = app.state::<AppState>();
    let Ok(sound) = state.pc_audio.clone() else { return };
    let mut changes = sound.changes();
    let teller = app.clone();
    async_runtime::spawn(async move {
        while changes.changed().await.is_ok() {
            let status = changes.borrow_and_update().clone();
            poller::emit(&teller, events::PC_AUDIO_CHANGED, status);
            teller.state::<AppState>().poller.wake();
        }
    });
}

fn start<R: Runtime>(app: &AppHandle<R>, store: Store) -> Result<()> {
    let settings = store.read::<Settings>().unwrap_or_default();
    let program = std::env::current_exe().map_err(|e| Error::System(e.to_string()))?;
    let controller = state::controller(Caller::Person, store.clone())?;
    app.manage(AppState::new(
        controller.clone(),
        wtfsonos_pc_audio::start(controller, store.clone()),
        Clients::new(UserFolders::of_this_user()?, program),
        store,
        std::sync::Arc::new(WindowsDesktop::new(app)?),
    ));
    // Made now and kept hidden, so that the first click opens it at once.
    window::create(app, AppWindow::Flyout, None, settings.theme, false)?;

    start_background(app);
    async_runtime::spawn(serve_assistants(app.clone()));
    async_runtime::spawn(updates::start(app.clone()));
    let app = app.clone();
    async_runtime::spawn(async move { restore_windows_settings(&app).await });
    Ok(())
}

/// Lets the MCP server, which is another process, use the PC sound of this one.
async fn serve_assistants<R: Runtime>(app: AppHandle<R>) {
    let Ok(sound) = app.state::<AppState>().pc_audio.clone() else { return };
    loop {
        if let Err(error) = wtfsonos_pc_audio::serve_to_assistants(sound.clone()).await {
            tracing::warn!("assistants cannot reach PC sound: {error}");
        }
        sleep(Duration::from_secs(30)).await;
    }
}

fn open_flyout<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    async_runtime::spawn(async move {
        // A second start can come before this one is ready.
        if app.try_state::<AppState>().is_some()
            && let Err(error) = window::show(&app, AppWindow::Flyout, None).await
        {
            tracing::warn!("the flyout: {error}");
        }
    });
}

fn commands<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    let (speakers, app) = (speaker_commands::handler(), app_commands::handler());
    move |invoke| {
        if let Some(state) = invoke.message.webview_ref().try_state::<AppState>() {
            state.updates.interface_works();
        }
        if speaker_commands::NAMES.contains(&invoke.message.command()) {
            speakers(invoke)
        } else {
            app(invoke)
        }
    }
}
