//! Sends Windows sound to a Sonos room, and serves announcement clips.
//!
//! | File | Does |
//! |---|---|
//! | `engine.rs` | Decides when a room plays PC sound, and when it gets its music back |
//! | `devices.rs`, `windows.rs` | Windows outputs: what the engine needs, and how Windows does it |
//! | `speaker.rs` | What the engine asks of a speaker |
//! | `stream/` | Turns what an output plays into a web address for one speaker |
//! | `restore.rs` | Changes to Windows that can be undone |
//! | `clips.rs`, `speech.rs` | Announcements |
//! | `assistants.rs` | PC sound for the MCP server, which is another process |

#[cfg(windows)]
mod assistants;
mod clips;
mod devices;
#[cfg(not(windows))]
mod elsewhere;
mod engine;
#[cfg(feature = "fake")]
mod fake;
mod restore;
mod speaker;
#[cfg(windows)]
mod speech;
mod stream;
#[cfg(test)]
mod testing;
#[cfg(windows)]
mod windows;

use std::{sync::Arc, thread};

use async_trait::async_trait;
use tokio::{
    runtime,
    sync::{mpsc, oneshot, watch},
    task::spawn_blocking,
};
use wtfsonos_core::{
    Controller, Error, Result,
    clips::ClipHost,
    store::Store,
    types::{AudioOutput, PcAudioRoute, PcAudioStatus, RoomId},
};

use crate::{
    assistants::AppPcAudio,
    clips::LocalClips,
    devices::Devices,
    engine::{Command, Engine},
    speaker::{CoreCommands, Speaker},
    stream::LocalStreams,
    windows::WindowsDevices,
};
#[cfg(not(windows))]
use elsewhere::{assistants, speech, windows};
#[cfg(feature = "fake")]
pub use fake::FakePcAudio;

/// PC sound, for the tray app itself or for another process that asks the app.
///
/// Anything this changes in Windows is first written to `store::PcAudioRestore`.
#[async_trait]
pub trait PcAudio: Send + Sync {
    /// Playback outputs that can be picked, active ones first. The first one is the best to give up
    /// for a room, unless it is the default: it is not the default, nothing plays on it, and a
    /// digital or display output comes before speakers and headphones.
    async fn outputs(&self) -> Result<Vec<AudioOutput>>;

    async fn status(&self) -> Result<PcAudioStatus>;

    /// Ties an output to a room, from now on and after a restart. Streaming starts when Windows
    /// uses the output, and the speaker is released 60 seconds after it stops. `None` undoes it.
    ///
    /// If the room is in a group, the whole group plays, unless the route says `only_this_room`. When a person starts something else in the
    /// room, it stays theirs until the output is selected or used anew.
    async fn set_route(&self, route: Option<PcAudioRoute>) -> Result<PcAudioStatus>;

    /// Streams the current default output to a room until `stop`. The PC keeps playing it too. The
    /// room's whole group plays, unless `only_this_room` takes it out of the group meanwhile.
    async fn send_now(&self, room: RoomId, only_this_room: bool) -> Result<PcAudioStatus>;

    /// Stops streaming and puts back what the room was playing. A route stays set, and streams
    /// again when its output is selected or used anew. Call it before the app quits.
    async fn stop(&self) -> Result<PcAudioStatus>;
}

/// PC sound running in this process.
pub trait LocalPcAudio: PcAudio {
    /// Signals every change of the status, for the `pc-audio-changed` event.
    fn changes(&self) -> watch::Receiver<PcAudioStatus>;
}

/// Starts PC sound in the tray app and picks up the saved route.
///
/// It brings its own threads, so it can be called before any async runtime exists. When the last
/// reference is dropped it releases the speaker, if the process lives long enough.
pub fn start(controller: Arc<dyn Controller>, store: Store) -> Result<Arc<dyn LocalPcAudio>> {
    let devices: Arc<dyn Devices> = Arc::new(WindowsDevices);
    let streams = Arc::new(LocalStreams(devices.clone()));
    let engine = Engine::new(speaker_of(controller), devices.clone(), streams, store)?;
    let (pc_audio, commands) = ThisPc::new(&engine, devices);

    let failed = |e: std::io::Error| Error::System(e.to_string());
    let runtime = runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("pc-sound-server")
        .enable_all()
        .build()
        .map_err(failed)?;
    thread::Builder::new()
        .name("pc-sound-control".to_owned())
        .spawn(move || runtime.block_on(engine.run(commands)))
        .map_err(failed)?;
    Ok(Arc::new(pc_audio))
}

/// Restores every output name and default output that was changed, and what the speaker was
/// playing, without starting music. For uninstall, after the app has ended: it starts nothing, and
/// does nothing when nothing was changed. One failure does not stop the rest.
pub async fn restore_everything(controller: Arc<dyn Controller>, store: Store) -> Result<()> {
    restore::everything(&WindowsDevices, &speaker_of(controller), &store).await
}

/// Serves announcement clips to speakers.
pub fn clip_host() -> Result<Arc<dyn ClipHost>> {
    Ok(Arc::new(LocalClips(speech::speak)))
}

/// Lets [`connect_to_app`] in other processes of this user reach `pc_audio`. Runs until dropped.
pub async fn serve_to_assistants(pc_audio: Arc<dyn PcAudio>) -> Result<()> {
    assistants::serve(pc_audio, &assistants::pipe_name()).await
}

/// PC sound of the running tray app, for the MCP server, which is another process. It connects on
/// each call, so the app may start later. While it is not running, calls fail and say so.
pub fn connect_to_app() -> Arc<dyn PcAudio> {
    Arc::new(AppPcAudio(assistants::pipe_name()))
}

fn speaker_of(controller: Arc<dyn Controller>) -> Speaker {
    Speaker(Arc::new(CoreCommands(controller)))
}

/// Passes commands to the engine, which runs elsewhere.
struct ThisPc {
    devices: Arc<dyn Devices>,
    commands: mpsc::Sender<Command>,
    status: watch::Receiver<PcAudioStatus>,
}

impl ThisPc {
    /// Also returns the commands, for [`Engine::run`].
    fn new(engine: &Engine, devices: Arc<dyn Devices>) -> (Self, mpsc::Receiver<Command>) {
        let (commands, receiver) = mpsc::channel(8);
        (Self { devices, commands, status: engine.status() }, receiver)
    }

    async fn ask(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<PcAudioStatus>>) -> Command,
    ) -> Result<PcAudioStatus> {
        let stopped = || Error::System("PC sound has stopped".to_owned());
        let (reply, answer) = oneshot::channel();
        self.commands.send(command(reply)).await.map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }
}

#[async_trait]
impl PcAudio for ThisPc {
    async fn outputs(&self) -> Result<Vec<AudioOutput>> {
        let devices = self.devices.clone();
        let outputs = spawn_blocking(move || devices.outputs()).await;
        outputs.map_err(|e| Error::System(e.to_string()))?
    }
    async fn status(&self) -> Result<PcAudioStatus> {
        Ok(self.status.borrow().clone())
    }
    async fn set_route(&self, route: Option<PcAudioRoute>) -> Result<PcAudioStatus> {
        self.ask(|reply| Command::SetRoute(route, reply)).await
    }
    async fn send_now(&self, room: RoomId, only_this_room: bool) -> Result<PcAudioStatus> {
        self.ask(|reply| Command::SendNow(room, only_this_room, reply)).await
    }
    async fn stop(&self) -> Result<PcAudioStatus> {
        self.ask(Command::Stop).await
    }
}

impl LocalPcAudio for ThisPc {
    fn changes(&self) -> watch::Receiver<PcAudioStatus> {
        self.status.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wtfsonos_core::{
        Caller, ControllerConfig, SonosController, discovery::StaticDiscovery, types::PcAudioState,
    };

    use super::*;

    /// Not an async test: the app starts PC sound before it has a runtime. Without a route no
    /// output is read, and there is no speaker to talk to.
    #[test]
    fn it_starts_outside_an_async_runtime_and_answers_from_any() {
        let (_folder, store) = testing::store();
        let controller = SonosController::new(ControllerConfig {
            caller: Caller::Person,
            store: store.clone(),
            discovery: Arc::new(StaticDiscovery::default()),
            clips: None,
            timeout: Duration::from_secs(1),
        });
        let sound = start(Arc::new(controller.unwrap()), store).unwrap();
        let runtime = runtime::Builder::new_current_thread().build().unwrap();
        let status = runtime.block_on(async { sound.stop().await.unwrap() });
        assert_eq!(status.state, PcAudioState::Off);
    }
}
