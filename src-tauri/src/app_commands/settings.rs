use tauri::{AppHandle, Manager, Runtime};
use wtfsonos_core::{
    Result, events,
    types::{SettingChange, Settings},
};

use crate::{AppState, desktop::Desktop, poller, window};

pub async fn get_settings<R: Runtime>(app: &AppHandle<R>) -> Result<Settings> {
    app.state::<AppState>().store.read()
}

/// Changes Windows first, then saves and tells every window. A hotkey that Windows refuses is
/// therefore not saved, and a setting that cannot be saved is undone in Windows.
pub async fn change_setting<R: Runtime>(
    app: &AppHandle<R>,
    change: SettingChange,
) -> Result<Settings> {
    let state = app.state::<AppState>();
    let _one_at_a_time = state.changing_settings.lock().await;
    let before = state.store.read::<Settings>()?;
    let mut after = before.clone();
    after.apply(change.clone());
    apply_to_windows(&*state.desktop, &before, &after)?;

    let saved = state.store.update::<Settings>(|settings| {
        settings.apply(change);
        Ok(())
    });
    let settings = match saved {
        Ok(settings) => settings,
        Err(error) => {
            if let Err(undo) = apply_to_windows(&*state.desktop, &after, &before) {
                tracing::warn!("a setting that was not saved is still in Windows: {undo}");
            }
            return Err(error);
        }
    };
    if settings.theme != before.theme {
        window::set_theme(app, settings.theme);
    }
    poller::emit(app, events::SETTINGS_CHANGED, &settings);
    // The tray may be about another room now.
    state.poller.wake();
    state.updates.wake();
    Ok(settings)
}

fn apply_to_windows(desktop: &dyn Desktop, before: &Settings, after: &Settings) -> Result<()> {
    if after.start_at_sign_in != before.start_at_sign_in {
        desktop.set_start_at_sign_in(after.start_at_sign_in)?;
    }
    if after.media_keys != before.media_keys {
        desktop.set_media_keys(after.media_keys)?;
    }
    if after.hotkeys != before.hotkeys {
        desktop.set_hotkeys(&after.hotkeys)?;
    }
    Ok(())
}

/// Makes Windows match the saved settings when the app starts.
pub async fn restore_windows_settings<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let _one_at_a_time = state.changing_settings.lock().await;
    let Ok(settings) = state.store.read::<Settings>() else { return };
    let desktop = &*state.desktop;

    if desktop.set_hotkeys(&settings.hotkeys).is_err() {
        // One that another program took meanwhile must not stop the others. It stays saved, and
        // the diagnostics page names it.
        let mut working = Vec::new();
        for hotkey in settings.hotkeys {
            working.push(hotkey);
            if desktop.set_hotkeys(&working).is_err() {
                working.pop();
            }
        }
    }
    if settings.media_keys
        && let Err(error) = desktop.set_media_keys(true)
    {
        tracing::warn!("the media keys: {error}");
    }
    // The uninstall removed the startup entry, so a person who comes back gets it again.
    if settings.came_back
        && settings.start_at_sign_in
        && let Err(error) = desktop.set_start_at_sign_in(true)
    {
        tracing::warn!("start at sign-in: {error}");
    }
    // Otherwise Windows is right about this one: the person may have changed it in Task Manager.
    if !settings.came_back
        && let Ok(starts) = desktop.starts_at_sign_in()
        && starts != settings.start_at_sign_in
    {
        let saved = state.store.update::<Settings>(|settings| {
            settings.start_at_sign_in = starts;
            Ok(())
        });
        match saved {
            Ok(settings) => poller::emit(app, events::SETTINGS_CHANGED, &settings),
            Err(error) => tracing::warn!("start at sign-in: {error}"),
        }
    }
}
