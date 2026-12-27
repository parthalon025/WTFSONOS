use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};
use tokio::time::timeout;
use wtfsonos_core::{Result, types::AppWindow};

use crate::{AppState, window};

/// A speaker that does not answer must not keep the app from ending.
const GIVE_BACK: Duration = Duration::from_secs(5);

pub async fn show_window<R: Runtime>(app: &AppHandle<R>, window: AppWindow) -> Result<()> {
    window::show(app, window, None).await
}

pub async fn hide_window<R: Runtime>(app: &AppHandle<R>, window: AppWindow) -> Result<()> {
    window::hide(app, window)
}

pub async fn quit_app<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let sound = app.state::<AppState>().pc_audio.clone();
    if let Ok(sound) = sound {
        // The room gets its music back.
        match timeout(GIVE_BACK, sound.stop()).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => tracing::warn!("PC sound at the end: {error}"),
            Err(_) => tracing::warn!("PC sound did not stop in time"),
        }
    }
    app.exit(0);
    Ok(())
}
