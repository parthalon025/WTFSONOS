use tauri::{AppHandle, Runtime};
use wtfsonos_core::{
    Error, Result,
    types::{AppInfo, Diagnostics, ExternalPage},
};

pub async fn get_app_info<R: Runtime>(_: &AppHandle<R>) -> Result<AppInfo> {
    Err(Error::NotImplemented("get_app_info"))
}

pub async fn get_diagnostics<R: Runtime>(_: &AppHandle<R>) -> Result<Diagnostics> {
    Err(Error::NotImplemented("get_diagnostics"))
}

pub async fn open_external_page<R: Runtime>(_: &AppHandle<R>, _page: ExternalPage) -> Result<()> {
    Err(Error::NotImplemented("open_external_page"))
}
