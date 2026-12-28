//! Every type that crosses a boundary: core to shell, shell to interface, core to MCP.
//! JSON is camelCase. `ui/src/contract/bindings.ts` is generated from these types.

mod alarm;
mod app;
mod device;
mod id;
mod library;
mod pc_audio;
mod playback;
mod preset;
mod settings;
mod sound;
mod system;

pub use alarm::*;
pub use app::*;
pub use device::*;
pub use id::*;
pub use library::*;
pub use pc_audio::*;
pub use playback::*;
pub use preset::*;
pub use settings::*;
pub use sound::*;
pub use system::*;

/// Derives shared by every contract type.
macro_rules! contract {
    ($($item:item)*) => {
        $(
            #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
            #[serde(rename_all = "camelCase")]
            $item
        )*
    };
}
pub(crate) use contract;
