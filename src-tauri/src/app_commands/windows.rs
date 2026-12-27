use tauri::{AppHandle, Runtime};
use wtfsonos_core::{Error, Result, types::AppWindow};

pub async fn show_window<R: Runtime>(_: &AppHandle<R>, _window: AppWindow) -> Result<()> {
    Err(Error::NotImplemented("show_window"))
}

pub async fn hide_window<R: Runtime>(_: &AppHandle<R>, _window: AppWindow) -> Result<()> {
    Err(Error::NotImplemented("hide_window"))
}

pub async fn quit_app<R: Runtime>(_: &AppHandle<R>) -> Result<()> {
    Err(Error::NotImplemented("quit_app"))
}
