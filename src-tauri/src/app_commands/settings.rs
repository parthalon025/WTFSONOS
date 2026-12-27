use tauri::{AppHandle, Emitter, Manager, Runtime};
use wtfsonos_core::{
    Error, Result, events,
    types::{SettingChange, Settings},
};

use crate::AppState;

pub async fn get_settings<R: Runtime>(app: &AppHandle<R>) -> Result<Settings> {
    app.state::<AppState>().store.read()
}

/// Saves the change and tells every window. Lane shell also applies `StartAtSignIn`, `MediaKeys` and
/// `Hotkeys` to Windows, before saving, so a refused hotkey is not saved.
pub async fn change_setting<R: Runtime>(
    app: &AppHandle<R>,
    change: SettingChange,
) -> Result<Settings> {
    let settings = app.state::<AppState>().store.update::<Settings>(|settings| {
        settings.apply(change);
        Ok(())
    })?;
    app.emit(events::SETTINGS_CHANGED, &settings).map_err(|e| Error::System(e.to_string()))?;
    Ok(settings)
}
