//! One Tauri command for every speaker command, generated from the contract.

use tauri::{Runtime, State, ipc::Invoke};
use wtfsonos_core::{Result, types::*, with_speaker_commands};

use crate::AppState;

macro_rules! define {
    ($($area:ident :: $module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => {
        pub const NAMES: &[&str] = &[$($(stringify!($name),)*)*];

        $($(
            #[tauri::command]
            async fn $name(state: State<'_, AppState>, $($arg: $ty),*) -> Result<$ret> {
                state.controller.$name($($arg),*).await
            }
        )*)*

        pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($($name),*),*]
        }
    };
}
with_speaker_commands!(define);
