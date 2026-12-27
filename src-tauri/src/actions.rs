//! What a hotkey, a media key or the tray menu does. They act on the group in the tray tooltip.

use tauri::{AppHandle, Manager, Runtime, async_runtime};
use wtfsonos_core::{
    Error, Result,
    types::{HotkeyAction, PlaybackState, Settings},
};

use crate::{AppState, playing, window};

/// Does it in the background: keys arrive on threads that must not wait.
pub fn start<R: Runtime>(app: &AppHandle<R>, action: HotkeyAction) {
    let app = app.clone();
    async_runtime::spawn(async move {
        if let Err(error) = act(&app, action).await {
            tracing::warn!("{action:?}: {error}");
        }
    });
}

pub async fn act<R: Runtime>(app: &AppHandle<R>, action: HotkeyAction) -> Result<()> {
    if action == HotkeyAction::OpenFlyout {
        return window::toggle_flyout(app).await;
    }
    let state = app.state::<AppState>();
    let controller = &state.controller;
    let settings = state.store.read::<Settings>()?;
    let system = match state.poller.latest() {
        Some(system) => system,
        None => controller.get_system().await?,
    };
    let group = playing::target(&system, &settings).ok_or(Error::NoSpeakers)?;
    let (room, muted) = (group.coordinator.clone(), group.muted);
    let step = i8::try_from(settings.volume_step.clamp(1, 10)).unwrap_or(1);

    let command = async {
        match action {
            HotkeyAction::PlayPause => {
                // Read now: the last poll can be seconds old, and a toggle must not guess.
                let playback = controller.get_playback(room.clone()).await?;
                match playback.state {
                    PlaybackState::Paused | PlaybackState::Stopped => controller.play(room).await,
                    _ if playback.actions.pause => controller.pause(room).await,
                    _ => controller.stop(room).await,
                }
            }
            HotkeyAction::Next => controller.next_track(room).await,
            HotkeyAction::Previous => controller.previous_track(room).await,
            HotkeyAction::VolumeUp => controller.adjust_group_volume(room, step).await.map(drop),
            HotkeyAction::VolumeDown => controller.adjust_group_volume(room, -step).await.map(drop),
            HotkeyAction::ToggleMute => controller.set_group_mute(room, !muted).await,
            HotkeyAction::OpenFlyout => Ok(()),
        }
    };
    state.poller.during(command).await
}
