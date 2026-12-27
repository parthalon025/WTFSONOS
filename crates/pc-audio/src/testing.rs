//! Stand-ins for Windows and for a speaker.

use std::{
    f32::consts::TAU,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_trait::async_trait;
use wtfsonos_core::{
    Art, Controller, Error, Result, store::Store, types::*, with_speaker_commands,
};

use crate::devices::{BYTES_PER_FRAME, Capture, Devices, Usage};

pub const SPEAKERS: &str = "speakers";
pub const SPARE: &str = "spare";
pub const MUSIC: &str = "x-rincon-mp3radio://radio.example.com/live";
pub const OUR_OLD_STREAM: &str = "http://127.0.0.1:9/wtfsonos/pc-sound/0.wav";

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

/// A speaker behind the `Controller` interface. The commands PC sound uses work; the others fail.
#[derive(Clone)]
pub struct FakeRoom(Arc<Mutex<RoomState>>);

pub struct RoomState {
    pub uri: String,
    pub state: PlaybackState,
    pub volume: u8,
    /// Another room that leads the group. It plays and takes the same as this one.
    pub leader: Option<RoomId>,
    pub offline: bool,
    /// What `play_url` fails with.
    pub play_error: Option<Error>,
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
            play_error: None,
            log: Vec::new(),
            played_in: Vec::new(),
        })))
    }
    pub fn id(&self) -> RoomId {
        "boathouse".into()
    }
    pub fn controller(&self) -> Arc<dyn Controller> {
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
        if state.offline { Err(Error::Unreachable) } else { Ok(state) }
    }

    fn system(&self) -> Result<System> {
        drop(self.online()?);
        let room = Room {
            id: self.id(),
            name: "Boathouse".to_owned(),
            model: String::new(),
            players: Vec::new(),
            capabilities: Capabilities::default(),
            volume: 20,
            muted: false,
            fixed_volume: false,
            locked_volume: None,
            battery: None,
            reachable: true,
        };
        Ok(System { rooms: vec![room], ..System::default() })
    }

    fn details(&self, room: &RoomId) -> Result<Vec<DeviceDetails>> {
        drop(self.online()?);
        Ok(vec![DeviceDetails {
            id: PlayerId::from(room),
            role: PlayerRole::Primary,
            model: String::new(),
            model_number: None,
            serial_number: None,
            software_version: None,
            hardware_version: None,
            address: "127.0.0.1".to_owned(),
            mac_address: None,
            connection: ConnectionKind::Unknown,
            microphone: MicrophoneState::None,
            battery: None,
        }])
    }

    fn take_url(&self, room: RoomId, url: String) -> Result<()> {
        let mut state = self.online()?;
        if let Some(error) = &state.play_error {
            return Err(error.clone());
        }
        state.log.push("play".to_owned());
        state.played_in.push(room);
        (state.uri, state.state) = (url, PlaybackState::Playing);
        Ok(())
    }
}

macro_rules! command {
    (get_cached_system, $room:ident) => {{
        let _ = $room;
        Ok(None)
    }};
    (get_system, $room:ident) => { $room.system() };
    (get_device_details, $room:ident, $id:ident) => { $room.details(&$id) };
    (play_url, $room:ident, $id:ident, $url:ident, $title:ident) => {{
        assert!($title.is_some());
        $room.take_url($id, $url)
    }};
    ($name:ident, $room:ident $(, $arg:ident)*) => {{
        let _ = $room;
        $(let _ = $arg;)*
        Err(Error::NotSupported(stringify!($name).to_owned()))
    }};
}

macro_rules! define_fake_controller {
    ($($area:ident :: $module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => {
        #[async_trait]
        impl Controller for FakeRoom {
            $($(async fn $name(&self, $($arg: $ty),*) -> Result<$ret> {
                let fake = self;
                command!($name, fake $(, $arg)*)
            })*)*

            async fn maintain(&self, _: &System) -> Result<()> {
                Ok(())
            }
            async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot> {
                let state = self.online()?;
                Ok(PlaybackSnapshot {
                    coordinator: state.leader.clone().unwrap_or_else(|| room.clone()),
                    room,
                    state: state.state,
                    uri: state.uri.clone(),
                    uri_metadata: String::new(),
                    track: None,
                    position_seconds: None,
                    volume: state.volume,
                    muted: false,
                })
            }
            async fn restore_playback(&self, snapshot: PlaybackSnapshot) -> Result<()> {
                let mut state = self.online()?;
                state.log.push("restore".to_owned());
                (state.uri, state.state) = (snapshot.uri, snapshot.state);
                state.volume = snapshot.volume;
                Ok(())
            }
            async fn load_art(&self, _: ArtId) -> Result<Art> {
                Err(Error::ItemNotFound)
            }
        }
    };
}
with_speaker_commands!(define_fake_controller);
