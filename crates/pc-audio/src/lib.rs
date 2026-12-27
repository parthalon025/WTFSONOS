//! Sends Windows sound to a Sonos room, and serves announcement clips.
//!
//! The Windows parts belong to lane pc-audio: see `docs/ARCHITECTURE.md` for the file plan.

#[cfg(feature = "fake")]
mod fake;

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::watch;
use wtfsonos_core::{
    Controller, Error, Result,
    clips::ClipHost,
    store::Store,
    types::{AudioOutput, PcAudioRoute, PcAudioStatus, RoomId},
};

#[cfg(feature = "fake")]
pub use fake::FakePcAudio;

/// PC sound, for the tray app itself or for another process that asks the app.
///
/// Anything this changes in Windows is first written to `store::PcAudioRestore`.
#[async_trait]
pub trait PcAudio: Send + Sync {
    /// Playback outputs that can be picked, active ones first.
    async fn outputs(&self) -> Result<Vec<AudioOutput>>;

    async fn status(&self) -> Result<PcAudioStatus>;

    /// Ties an output to a room, from now on and after a restart. Streaming starts when Windows
    /// uses the output, and the speaker is released 60 seconds after it stops. `None` undoes it.
    async fn set_route(&self, route: Option<PcAudioRoute>) -> Result<PcAudioStatus>;

    /// Streams the current default output to a room until `stop`. The PC keeps playing it too.
    async fn send_now(&self, room: RoomId) -> Result<PcAudioStatus>;

    /// Stops streaming and puts back what the room was playing. A route stays set.
    async fn stop(&self) -> Result<PcAudioStatus>;
}

/// PC sound running in this process.
pub trait LocalPcAudio: PcAudio {
    /// Signals every change of the status, for the `pc-audio-changed` event.
    fn changes(&self) -> watch::Receiver<PcAudioStatus>;
}

/// Starts PC sound in the tray app and picks up the saved route.
pub fn start(_controller: Arc<dyn Controller>, _store: Store) -> Result<Arc<dyn LocalPcAudio>> {
    Err(Error::NotImplemented("PC sound"))
}

/// Restores every output name and default output that was changed, and what the speaker was
/// playing. For uninstall: it starts nothing, and does nothing when nothing was changed.
pub async fn restore_everything(_controller: Arc<dyn Controller>, _store: Store) -> Result<()> {
    Err(Error::NotImplemented("restoring Windows sound"))
}

/// Serves announcement clips to speakers.
pub fn clip_host() -> Result<Arc<dyn ClipHost>> {
    Err(Error::NotImplemented("announcements"))
}

/// Lets [`connect_to_app`] in other processes of this user reach `pc_audio`. Runs until dropped.
pub async fn serve_to_assistants(_pc_audio: Arc<dyn PcAudio>) -> Result<()> {
    Err(Error::NotImplemented("PC sound for assistants"))
}

/// PC sound of the running tray app, for the MCP server, which is another process. It connects on
/// each call, so the app may start later. While it is not running, calls fail and say so.
pub fn connect_to_app() -> Arc<dyn PcAudio> {
    Arc::new(AppPcAudio)
}

struct AppPcAudio;

const FOR_ASSISTANTS: Error = Error::NotImplemented("PC sound for assistants");

#[async_trait]
impl PcAudio for AppPcAudio {
    async fn outputs(&self) -> Result<Vec<AudioOutput>> {
        Err(FOR_ASSISTANTS)
    }
    async fn status(&self) -> Result<PcAudioStatus> {
        Err(FOR_ASSISTANTS)
    }
    async fn set_route(&self, _route: Option<PcAudioRoute>) -> Result<PcAudioStatus> {
        Err(FOR_ASSISTANTS)
    }
    async fn send_now(&self, _room: RoomId) -> Result<PcAudioStatus> {
        Err(FOR_ASSISTANTS)
    }
    async fn stop(&self) -> Result<PcAudioStatus> {
        Err(FOR_ASSISTANTS)
    }
}
