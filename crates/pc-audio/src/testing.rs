//! Stand-ins for Windows and for a speaker.

use std::{
    f32::consts::TAU,
    net::{IpAddr, Ipv4Addr},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_trait::async_trait;
use wtfsonos_core::{
    Error, Result,
    store::{Store, TakenRoom},
    types::{AudioOutput, OutputId, PlaybackSnapshot, PlaybackState, RoomId},
};

use crate::{
    devices::{BYTES_PER_FRAME, Capture, Devices, Usage},
    speaker::RoomCommands,
};

pub const SPEAKERS: &str = "speakers";
pub const SPARE: &str = "spare";
pub const MUSIC: &str = "x-rincon-mp3radio://radio.example.com/live";
pub const OUR_OLD_STREAM: &str = "http://127.0.0.1:9/wtfsonos/pc-sound/0.wav";
pub const CLIP: &str = "http://127.0.0.1:9/wtfsonos/clip/0.wav";

/// A room that only its own speaker heard.
pub fn taken(before: PlaybackSnapshot) -> TakenRoom {
    TakenRoom { heard_in: vec![before.room.clone()], before, quietly: false }
}

pub fn store() -> (tempfile::TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path().join("data"));
    (folder, store)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Two outputs. `SPEAKERS` is the default.
#[derive(Clone, Default)]
pub struct FakeDevices(Arc<Mutex<DeviceState>>);

pub struct DeviceState {
    pub outputs: Vec<AudioOutput>,
    pub default: Option<OutputId>,
    /// The output a program plays a tone on.
    pub playing: Option<OutputId>,
    pub refuse_changes: bool,
}

impl Default for DeviceState {
    fn default() -> Self {
        let output = |id: &str, name: &str| AudioOutput {
            id: id.into(),
            name: name.to_owned(),
            is_default: false,
            active: true,
        };
        Self {
            outputs: vec![output(SPARE, "Digital Output"), output(SPEAKERS, "Speakers")],
            default: Some(SPEAKERS.into()),
            playing: None,
            refuse_changes: false,
        }
    }
}

impl DeviceState {
    fn find(&self, output: &OutputId) -> Result<&AudioOutput> {
        self.outputs.iter().find(|o| o.id == *output).ok_or(Error::ItemNotFound)
    }
}

impl FakeDevices {
    pub fn change(&self, change: impl FnOnce(&mut DeviceState)) {
        change(&mut lock(&self.0));
    }
    pub fn select(&self, output: &str) {
        self.change(|d| d.default = Some(output.into()));
    }
    pub fn play_on(&self, output: Option<&str>) {
        self.change(|d| d.playing = output.map(OutputId::from));
    }
    pub fn name_of(&self, output: &str) -> String {
        self.name(&output.into()).unwrap()
    }
}

impl Devices for FakeDevices {
    fn outputs(&self) -> Result<Vec<AudioOutput>> {
        Ok(lock(&self.0).outputs.clone())
    }
    fn default_output(&self) -> Result<Option<OutputId>> {
        Ok(lock(&self.0).default.clone())
    }
    fn usage(&self, output: &OutputId) -> Result<Usage> {
        let state = lock(&self.0);
        if !state.find(output)?.active {
            return Err(Error::PcAudio("it is unplugged".to_owned()));
        }
        let peak = if state.playing.as_ref() == Some(output) { 0.3 } else { 1e-9 };
        Ok(Usage { selected: state.default.as_ref() == Some(output), peak })
    }
    fn name(&self, output: &OutputId) -> Result<String> {
        lock(&self.0).find(output).map(|o| o.name.clone())
    }
    fn set_name(&self, output: &OutputId, name: &str) -> Result<()> {
        let mut state = lock(&self.0);
        state.find(output)?;
        if state.refuse_changes {
            return Err(Error::PcAudio("no".to_owned()));
        }
        for found in state.outputs.iter_mut().filter(|o| o.id == *output) {
            name.clone_into(&mut found.name);
        }
        Ok(())
    }
    fn set_default_output(&self, output: &OutputId) -> Result<()> {
        let mut state = lock(&self.0);
        state.find(output)?;
        state.default = Some(output.clone());
        Ok(())
    }
    fn capture(&self, output: &OutputId) -> Result<Box<dyn Capture>> {
        self.usage(output)?;
        Ok(Box::new(Tone { devices: self.clone(), output: output.clone(), frame: 0 }))
    }
}

/// A tone while a program plays, and nothing at all otherwise, as Windows does it.
struct Tone {
    devices: FakeDevices,
    output: OutputId,
    frame: u32,
}

impl Capture for Tone {
    fn read(&mut self, sound: &mut Vec<u8>) -> Result<()> {
        if self.devices.usage(&self.output)?.audible() {
            for _ in 0..480 {
                self.frame += 1;
                let level = (self.frame as f32 * 440.0 / 48_000.0 * TAU).sin() * 9_000.0 + 10_000.0;
                sound.extend([(level as i16).to_le_bytes(); 2].concat());
            }
            debug_assert_eq!(sound.len() % BYTES_PER_FRAME, 0);
        }
        Ok(())
    }
}

/// A speaker with one room, `Boathouse`.
#[derive(Clone)]
pub struct FakeRoom(Arc<Mutex<RoomState>>);

pub struct RoomState {
    pub uri: String,
    pub state: PlaybackState,
    pub volume: u8,
    /// Another room that leads the group. It plays and takes the same as this one.
    pub leader: Option<RoomId>,
    pub offline: bool,
    /// The room is no longer in the household.
    pub gone: bool,
    /// What `play_url` fails with.
    pub play_error: Option<Error>,
    /// A source the speaker refuses to go back to.
    pub refused_source: Option<&'static str>,
    /// Every change, in order.
    pub log: Vec<String>,
    /// Rooms that were told to play.
    pub played_in: Vec<RoomId>,
}

impl FakeRoom {
    pub fn playing(uri: &str) -> Self {
        Self(Arc::new(Mutex::new(RoomState {
            uri: uri.to_owned(),
            state: PlaybackState::Playing,
            volume: 20,
            leader: None,
            offline: false,
            gone: false,
            play_error: None,
            refused_source: None,
            log: Vec::new(),
            played_in: Vec::new(),
        })))
    }
    pub fn id(&self) -> RoomId {
        "boathouse".into()
    }
    pub fn commands(&self) -> Arc<dyn RoomCommands> {
        Arc::new(self.clone())
    }
    pub fn change(&self, change: impl FnOnce(&mut RoomState)) {
        change(&mut lock(&self.0));
    }
    pub fn uri(&self) -> String {
        lock(&self.0).uri.clone()
    }
    pub fn state(&self) -> PlaybackState {
        lock(&self.0).state
    }
    pub fn volume(&self) -> u8 {
        lock(&self.0).volume
    }
    pub fn log(&self) -> Vec<String> {
        lock(&self.0).log.clone()
    }
    pub fn played_in(&self) -> Vec<RoomId> {
        lock(&self.0).played_in.clone()
    }

    fn online(&self) -> Result<MutexGuard<'_, RoomState>> {
        let state = lock(&self.0);
        if state.gone {
            Err(Error::RoomNotFound)
        } else if state.offline {
            Err(Error::Unreachable)
        } else {
            Ok(state)
        }
    }
}

#[async_trait]
impl RoomCommands for FakeRoom {
    async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot> {
        let state = self.online()?;
        Ok(PlaybackSnapshot {
            coordinator: state.leader.clone().unwrap_or_else(|| room.clone()),
            room,
            state: state.state,
            uri: state.uri.clone(),
            uri_metadata: String::new(),
            track: None,
            track_uri: None,
            position_seconds: None,
            volume: state.volume,
            muted: false,
        })
    }
    async fn restore_playback(&self, playback: PlaybackSnapshot) -> Result<()> {
        let mut state = self.online()?;
        if playback.coordinator != playback.room {
            state.log.push("join".to_owned());
            state.leader = Some(playback.coordinator);
            return Ok(());
        }
        if state.refused_source.is_some_and(|source| source == playback.uri) {
            // As the core does it.
            (state.uri, state.state) = (String::new(), PlaybackState::Stopped);
            return Err(Error::CannotGoBack);
        }
        state.log.push("restore".to_owned());
        (state.uri, state.state) = (playback.uri, playback.state);
        state.volume = playback.volume;
        Ok(())
    }
    async fn play_url(&self, room: RoomId, url: String) -> Result<()> {
        let mut state = self.online()?;
        if let Some(error) = &state.play_error {
            return Err(error.clone());
        }
        state.log.push("play".to_owned());
        state.played_in.push(room);
        (state.uri, state.state) = (url, PlaybackState::Playing);
        Ok(())
    }
    async fn group(&self, room: &RoomId) -> Result<Vec<RoomId>> {
        let state = self.online()?;
        let leader = state.leader.iter().filter(|leader| *leader != room);
        Ok(leader.chain([room]).cloned().collect())
    }
    async fn leave_group(&self, _: RoomId) -> Result<()> {
        let mut state = self.online()?;
        state.log.push("leave".to_owned());
        state.leader = None;
        Ok(())
    }
    async fn address(&self, _: &RoomId) -> Result<IpAddr> {
        self.online().map(|_| Ipv4Addr::LOCALHOST.into())
    }
    async fn name(&self, room: &RoomId) -> Result<String> {
        drop(self.online()?);
        if *room == self.id() { Ok("Boathouse".to_owned()) } else { Err(Error::RoomNotFound) }
    }
}
