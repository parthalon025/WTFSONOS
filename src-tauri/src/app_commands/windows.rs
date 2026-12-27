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
    release_speaker(app).await;
    app.exit(0);
    Ok(())
}

/// Gives a room that plays this PC its music back, before the app ends.
pub async fn release_speaker<R: Runtime>(app: &AppHandle<R>) {
    // A second start of the app ends before there is a state.
    let Some(state) = app.try_state::<AppState>() else { return };
    let Ok(sound) = state.pc_audio.clone() else { return };
    match timeout(GIVE_BACK, sound.stop()).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::warn!("PC sound at the end: {error}"),
        Err(_) => tracing::warn!("PC sound did not stop in time"),
    }
}
