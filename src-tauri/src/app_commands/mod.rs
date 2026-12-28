//! Commands about this PC and this app. Each is a free function in the module the contract lists it
//! under; the Tauri commands that call them are generated here.

mod assistants;
mod pc_audio;
mod settings;
mod system;
mod windows;

use tauri::{AppHandle, Runtime, ipc::Invoke};
use wtfsonos_core::{Result, types::*, with_app_commands};

macro_rules! define {
    ($($module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => {
        $($(
            #[tauri::command]
            async fn $name<R: Runtime>(app: AppHandle<R>, $($arg: $ty),*) -> Result<$ret> {
                $module::$name(&app, $($arg),*).await
            }
        )*)*

        pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($($name),*),*]
        }
    };
}
with_app_commands!(define);

pub use settings::restore_windows_settings;
pub use windows::release_speaker;

/// The tray menu quits the app too.
pub async fn quit<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = windows::quit_app(app).await {
        tracing::warn!("quitting: {error}");
    }
}
