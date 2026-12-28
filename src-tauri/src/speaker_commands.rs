//! One Tauri command for every speaker command, generated from the contract, and what the windows
//! are told afterwards.

use tauri::{
    AppHandle, Manager, Runtime,
    ipc::{Invoke, InvokeBody, Request},
};
use wtfsonos_core::{Result, events, store::Store, types::*, with_speaker_commands};

use crate::{AppState, poller};

macro_rules! define {
    ($($area:ident :: $module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => {
        pub const NAMES: &[&str] = &[$($(stringify!($name),)*)*];

        $($(
            #[tauri::command]
            async fn $name<R: Runtime>(
                app: AppHandle<R>,
                request: Request<'_>,
                $($arg: $ty),*
            ) -> Result<$ret> {
                let room = room_of(&request);
                let controller = app.state::<AppState>().controller.clone();
                run(&app, stringify!($name), room, controller.$name($($arg),*)).await
            }
        )*)*

        pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($($name),*),*]
        }
    };
}
with_speaker_commands!(define);

fn room_of(request: &Request<'_>) -> Option<RoomId> {
    let InvokeBody::Json(arguments) = request.body() else { return None };
    arguments.get("room")?.as_str().map(RoomId::from)
}

async fn run<R: Runtime, T>(
    app: &AppHandle<R>,
    command: &str,
    room: Option<RoomId>,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    let state = app.state::<AppState>();
    if only_reads(command) {
        let result = work.await;
        if result.is_err() && matches!(command, "get_system" | "discover") {
            state.poller.window_saw_a_failure();
        }
        return result;
    }
    let result = state.poller.during(work).await;
    if result.is_ok() {
        for &area in lists_changed_by(command) {
            let room = room.clone().filter(|_| area == ContentArea::Queue);
            poller::content_changed(app, area, room);
        }
        if SAVES_SETTINGS.contains(&command) {
            tell_settings(app, &state.store);
        }
    }
    result
}

/// Sends the settings as they are now to every window.
pub fn tell_settings<R: Runtime>(app: &AppHandle<R>, store: &Store) {
    if let Ok(settings) = store.read::<Settings>() {
        poller::emit(app, events::SETTINGS_CHANGED, settings);
    }
}

fn only_reads(command: &str) -> bool {
    const READS: [&str; 7] =
        ["get_", "list_", "browse_", "search_", "inspect_", "capture_", "check_"];
    // The start of a drag only makes a speaker remember its volumes.
    matches!(command, "discover" | "begin_group_volume")
        || READS.iter().any(|read| command.starts_with(read))
}

/// Speaker commands that also save something in the settings.
const SAVES_SETTINGS: [&str; 4] =
    ["add_speaker", "remove_speaker", "lock_room_volume", "set_favorite_order"];

/// The lists that the windows must load again.
fn lists_changed_by(command: &str) -> &'static [ContentArea] {
    use ContentArea::*;
    match command {
        "play_item" | "play_share_link" | "remove_from_queue" | "move_in_queue" | "clear_queue"
        | "apply_preset" => &[Queue],
        "save_queue_as_playlist"
        | "create_playlist"
        | "add_to_playlist"
        | "remove_from_playlist"
        | "move_in_playlist"
        | "rename_playlist"
        | "delete_playlist" => &[Playlists],
        "add_favorite" | "add_playing_to_favorites" | "remove_favorite" | "set_favorite_order" => {
            &[Favorites]
        }
        "add_radio_station" | "remove_radio_station" => &[Radio],
        "reindex_library" | "remove_library_share" => &[Library],
        "create_alarm" | "update_alarm" | "set_alarm_enabled" | "delete_alarm" => &[Alarms],
        "save_preset" | "delete_preset" => &[Presets],
        "clear_history" => &[History],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command that is renamed in the contract must not silently lose its events.
    #[test]
    fn every_command_named_here_exists_and_changes_something() {
        // The names in `lists_changed_by`, read from this file.
        let source = include_str!("speaker_commands.rs");
        let body = source.split("fn lists_changed_by").nth(1).unwrap();
        let body = body.split("_ => &[]").next().unwrap();
        let named: Vec<&str> = body.split('"').skip(1).step_by(2).collect();
        assert!(named.len() > 20);
        for command in named.into_iter().chain(SAVES_SETTINGS) {
            assert!(NAMES.contains(&command), "{command}");
            assert!(!only_reads(command), "{command}");
        }
    }

    #[test]
    fn reads_and_changes_are_told_apart() {
        let reads: Vec<_> = NAMES.iter().filter(|n| only_reads(n)).collect();
        assert!(reads.contains(&&"get_system") && reads.contains(&&"search_library"));
        for change in ["play", "set_room_volume", "join_room", "add_speaker", "snooze_alarm"] {
            assert!(!only_reads(change), "{change}");
        }
    }
}
