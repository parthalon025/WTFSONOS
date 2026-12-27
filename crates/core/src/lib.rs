//! Finds and controls Sonos speakers on the local network. See `docs/ARCHITECTURE.md`.

pub mod clips;
pub mod commands;
pub mod controller;
pub mod didl;
pub mod discovery;
mod error;
pub mod events;
pub mod household;
pub mod soap;
pub mod store;
pub mod topology;
pub mod types;

pub use controller::{Art, Controller, ControllerConfig, SonosController};
pub use error::{Error, ErrorKind, ErrorReport, Result};
pub use household::Caller;

pub const APP_ID: &str = "io.github.parthalon025.wtfsonos";

/// Set to "1" by `.cargo/config.toml`, so tests and development builds cannot reach real speakers.
/// Discovery and the SOAP client both obey it. Installed builds never set it.
pub fn loopback_only() -> bool {
    std::env::var("WTFSONOS_LOOPBACK_ONLY").is_ok_and(|v| v == "1")
}
