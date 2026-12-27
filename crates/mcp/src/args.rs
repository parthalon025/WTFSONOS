//! What the tools take. The doc comments are the descriptions assistants read.

use schemars::JsonSchema;
use serde::Deserialize;
use wtfsonos_core::types::{LibraryCategory, PlayMode, RepeatMode};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Target {
    /// A room or group name or id from list_system. Never an address.
    pub target: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Playback {
    /// A room or group name or id from list_system.
    pub target: String,
    pub action: PlaybackAction,
    /// Seconds from the start of the track. Only for "seek".
    pub position: Option<u32>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackAction {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Modes {
    /// A room or group name or id from list_system.
    pub target: String,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub crossfade: Option<bool>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    Off,
    All,
    One,
}

impl From<Repeat> for RepeatMode {
    fn from(repeat: Repeat) -> Self {
        match repeat {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Volume {
    /// A room or group name or id from list_system.
    pub target: String,
    /// "room" (the default) changes one room, "group" every room playing with it in proportion,
    /// "level_group" sets every room of the group to the same level.
    pub scope: Option<Scope>,
    /// 0 to 100. Levels above the user's limit are lowered to it. Not with "delta".
    pub level: Option<u8>,
    /// Louder or quieter by this much. Not with "level".
    pub delta: Option<i8>,
    pub mute: Option<bool>,
    /// True holds the room at "level", or at its volume now, while its group gets louder or quieter.
    /// False lets it go. Only with scope "room".
    pub hold: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Room,
    Group,
    LevelGroup,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Grouping {
    pub action: GroupAction,
    /// "join" and "leave": the rooms that move. "set_members": everyone who plays with the
    /// coordinator.
    pub rooms: Option<Vec<String>>,
    /// The room whose music the others play. For "join", "set_members" and "join_all".
    pub coordinator: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GroupAction {
    Join,
    Leave,
    SetMembers,
    JoinAll,
    UngroupAll,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Move {
    /// Where the music plays now.
    pub from: String,
    /// Where it should play.
    pub to: String,
    /// True keeps "from" playing along. The default moves the music away from it.
    pub keep_source_joined: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Queue {
    /// A room or group name or id from list_system.
    pub target: String,
    /// Tracks to skip. 0 starts at the top.
    pub offset: Option<u32>,
    /// 1 to 200, 50 when left out.
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EditQueue {
    /// A room or group name or id from list_system.
    pub target: String,
    pub action: QueueAction,
    /// Position of the first track, counting from 1. For "remove", "reorder" and "jump_to".
    pub start: Option<u32>,
    /// How many tracks, 1 when left out. For "remove" and "reorder".
    pub count: Option<u32>,
    /// "reorder": the tracks go before this position. One past the last track moves them to the end.
    pub insert_before: Option<u32>,
    /// Name of the new playlist, for "save_as_playlist".
    pub title: Option<String>,
    /// The updateId get_queue gave. With it, a queue that changed since is left alone.
    pub update_id: Option<u32>,
    /// The ids get_queue gave for the tracks meant, in queue order. Each is checked to be still at
    /// its place. "remove", "reorder" and "jump_to" need these or update_id. "clear" empties the
    /// whole queue and takes no tracks.
    pub item_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QueueAction {
    Remove,
    Clear,
    Reorder,
    JumpTo,
    SaveAsPlaylist,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Browse {
    pub source: MusicSource,
    /// Which part of the music library. Searching looks at tracks when left out.
    pub category: Option<Category>,
    /// Words to look for.
    pub query: Option<String>,
    /// The id of a playlist or library folder to open.
    pub container_id: Option<String>,
    /// Entries to skip.
    pub offset: Option<u32>,
    /// 1 to 200, 50 when left out.
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MusicSource {
    Favorites,
    Playlists,
    Library,
    Radio,
    /// What was played recently, newest first. Kept on the user's PC.
    History,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Artists,
    AlbumArtists,
    Albums,
    Genres,
    Composers,
    Tracks,
    Playlists,
}

impl Category {
    /// The library's own id for the whole category.
    pub fn container(self) -> &'static str {
        match self {
            Self::Artists => "A:ARTIST",
            Self::AlbumArtists => "A:ALBUMARTIST",
            Self::Albums => "A:ALBUM",
            Self::Genres => "A:GENRE",
            Self::Composers => "A:COMPOSER",
            Self::Tracks => "A:TRACKS",
            Self::Playlists => "A:PLAYLISTS",
        }
    }
}

impl From<Category> for LibraryCategory {
    fn from(category: Category) -> Self {
        match category {
            Category::Artists => Self::Artists,
            Category::AlbumArtists => Self::AlbumArtists,
            Category::Albums => Self::Albums,
            Category::Genres => Self::Genres,
            Category::Composers => Self::Composers,
            Category::Tracks => Self::Tracks,
            Category::Playlists => Self::Playlists,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayItem {
    /// A room or group name or id from list_system.
    pub target: String,
    /// An id from browse_music or get_queue. Not with "link".
    pub item_id: Option<String>,
    /// A link to a song, album or playlist on Spotify, Apple Music, TIDAL or Deezer. It plays when
    /// the service is added in the user's Sonos app.
    pub link: Option<String>,
    /// "replace" (the default) plays now, and music takes the place of the whole queue. "next" plays
    /// after the current track and "add" at the end, or anywhere in shuffle mode. Both keep the
    /// queue. A station only takes "replace", and the queue stays behind it.
    pub mode: Option<Mode>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Replace,
    Next,
    Add,
}

impl From<Mode> for PlayMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Replace => Self::Replace,
            Mode::Next => Self::Next,
            Mode::Add => Self::Add,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayUrl {
    /// A room or group name or id from list_system.
    pub target: String,
    /// A public http or https stream. Addresses on the local network are refused.
    pub url: String,
    /// What to show as its name.
    pub title: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SwitchSource {
    /// A room or group name or id from list_system.
    pub target: String,
    pub source: Input,
    /// The room whose line-in to play, the target itself when left out.
    pub line_in_room: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    Tv,
    LineIn,
    Queue,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetSound {
    /// A room name or id from list_system.
    pub target: String,
    pub setting: Setting,
    /// bass, treble: -10 to 10. balance: -100 (left) to 100. lip_sync: 0 to 5.
    /// speech_enhancement: 0 (off) to 4. surround and sub levels: -15 to 15. height_level: -10 to
    /// 10. sub_crossover: 0 or 50 to 110. surround_music_mode: "ambient" or "full". The others are
    /// true or false. Not used by "reset".
    pub value: Option<Value>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    Bass,
    Treble,
    Loudness,
    Balance,
    NightSound,
    SpeechEnhancement,
    LipSync,
    SurroundsEnabled,
    SurroundTvLevel,
    SurroundMusicLevel,
    SurroundMusicMode,
    SubEnabled,
    SubLevel,
    SubCrossover,
    HeightLevel,
    Trueplay,
    /// Bass, treble and loudness back to their defaults.
    Reset,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Value {
    Flag(bool),
    Number(i64),
    Word(String),
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SleepTimer {
    /// A room or group name or id from list_system.
    pub target: String,
    /// 0 cancels the timer.
    pub minutes: u32,
}

/// To create an alarm give room, time, recurrence and volume. To change one give alarm_id and
/// what differs. To snooze the alarm sounding now give room and snooze_minutes.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveAlarm {
    /// The alarm to change, from list_alarms. Left out, a new alarm is made.
    pub alarm_id: Option<String>,
    /// A room name or id from list_system.
    pub room: Option<String>,
    /// Local time as "HH:MM".
    pub time: Option<String>,
    pub recurrence: Option<Recurrence>,
    /// The days, when recurrence is "days".
    pub days: Option<Vec<Day>>,
    /// True when left out for a new alarm.
    pub enabled: Option<bool>,
    /// 0 to 100. Levels above the user's limit are lowered to it.
    pub volume: Option<u8>,
    /// An id from browse_music, or "chime" for the Sonos chime, which is also the default.
    pub item_id: Option<String>,
    /// Stop after this many minutes.
    pub duration: Option<u32>,
    /// Also play in the rooms grouped with the room.
    pub include_linked_rooms: Option<bool>,
    /// 1 to 120. Nothing else is changed.
    pub snooze_minutes: Option<u32>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Recurrence {
    Once,
    Daily,
    Weekdays,
    Weekends,
    Days,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Day {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ManagePlaylists {
    pub action: PlaylistAction,
    /// For "add", "reorder" and "rename".
    pub playlist_id: Option<String>,
    /// For "create", "rename" and "add_station".
    pub title: Option<String>,
    /// For "add": an id from browse_music or get_queue. For "add_favorite": the id of a playlist or of an Apple Music song.
    pub item_id: Option<String>,
    /// "reorder": the position to move from, counting from 1.
    pub from: Option<u32>,
    /// "reorder": the position to move to, counting from 1.
    pub to: Option<u32>,
    /// "add_station": the public http or https address of the stream.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistAction {
    Create,
    Add,
    Reorder,
    Rename,
    /// Save a playlist or a song from Apple Music as a favorite.
    AddFavorite,
    /// Save a radio station. Allowed together with play_url.
    AddStation,
    /// Make the speakers read the music library again.
    ReindexLibrary,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteSaved {
    #[serde(rename = "type")]
    pub kind: Saved,
    /// The id from list_alarms, browse_music or presets. For "playlist_track", the playlist's id.
    pub id: String,
    /// "playlist_track": the id browse_music gave for the track, so that no other one is removed.
    pub item_id: Option<String>,
    /// "playlist_track": the position of the track, counting from 1. May be left out.
    pub position: Option<u32>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Saved {
    Alarm,
    Playlist,
    PlaylistTrack,
    Favorite,
    RadioStation,
    /// Also a saved group.
    Preset,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Presets {
    pub action: PresetAction,
    /// For "apply": the id or name of a preset.
    pub preset_id: Option<String>,
    /// For "save": the room whose group is saved as it is now.
    pub target: Option<String>,
    /// For "save": what to call it.
    pub name: Option<String>,
    /// For "save": keep only the rooms and their volumes, without music and sound settings.
    pub only_group: Option<bool>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PresetAction {
    List,
    Apply,
    Save,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Announce {
    /// Room names or ids from list_system.
    pub rooms: Vec<String>,
    /// Up to 500 characters, spoken with a Windows voice. Not with clip_id.
    pub text: Option<String>,
    /// A built-in sound. The chime plays when neither text nor clip_id is given.
    pub clip_id: Option<Clip>,
    /// 0 to 100. Never above the user's limit.
    pub volume: Option<u8>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Clip {
    Chime,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PcAudio {
    pub action: PcAudioAction,
    /// The room to send this PC's sound to, for "start".
    pub target: Option<String>,
    /// For "start". Every room grouped with the target plays it too. True takes the target out of
    /// its group while it plays, so that only that room does.
    pub only_this_room: Option<bool>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PcAudioAction {
    Start,
    Stop,
    Status,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConfigureRoom {
    /// A room name or id from list_system.
    pub room: String,
    /// The new name.
    pub name: Option<String>,
    /// The small light on the speaker.
    pub status_light: Option<bool>,
    /// True locks the buttons on the speaker.
    pub touch_lock: Option<bool>,
    /// What the room's line-in is called.
    pub line_in_name: Option<String>,
    /// How loud the device on the line-in is taken, 0 to 12.
    pub line_in_level: Option<u8>,
    /// What happens when the TV or the line-in of the room starts to play.
    pub autoplay: Option<Autoplay>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Autoplay {
    pub source: AutoplayInput,
    /// The room that starts to play it. Left out, autoplay is off.
    pub room: Option<String>,
    /// The volume to start at. Left out, the volume stays.
    pub volume: Option<u8>,
    /// Also play in the rooms grouped with that room.
    pub include_grouped_rooms: Option<bool>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AutoplayInput {
    Tv,
    LineIn,
}
