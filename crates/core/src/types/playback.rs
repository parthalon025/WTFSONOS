use super::{ArtId, RoomId, contract};

contract! {
    /// What a group is playing. It is the same for every room in the group.
    #[derive(Default)]
    pub struct Playback {
        pub state: PlaybackState,
        pub source: Source,
        pub track: Option<Track>,
        /// Null when the source has no position, such as radio.
        pub position_seconds: Option<u32>,
        pub duration_seconds: Option<u32>,
        pub actions: PlaybackActions,
        pub shuffle: bool,
        pub repeat: RepeatMode,
        pub crossfade: bool,
        pub sleep_timer_seconds: Option<u32>,
        /// 1-based place in the queue, when the queue is the source.
        pub queue_position: Option<u32>,
    }

    #[derive(Copy, Eq, Default)]
    pub enum PlaybackState {
        Playing,
        Paused,
        #[default]
        Stopped,
        /// Changing track or buffering.
        Transitioning,
    }

    /// Which buttons the current source allows.
    #[derive(Copy, Eq, Default)]
    pub struct PlaybackActions {
        pub play: bool,
        pub pause: bool,
        pub stop: bool,
        pub next: bool,
        pub previous: bool,
        pub seek: bool,
        pub shuffle: bool,
        pub repeat: bool,
        pub crossfade: bool,
    }

    #[derive(Copy, Eq, Default)]
    pub enum RepeatMode {
        #[default]
        Off,
        All,
        One,
    }

    /// Titles come from speakers and services: untrusted text.
    #[derive(Default)]
    pub struct Track {
        pub title: String,
        pub artist: Option<String>,
        pub album: Option<String>,
        pub art: Option<ArtId>,
        /// Station or show name, for radio.
        pub station: Option<String>,
    }

    #[derive(Eq, Default)]
    #[serde(tag = "kind", rename_all_fields = "camelCase")]
    pub enum Source {
        #[default]
        None,
        Queue,
        Radio { name: Option<String> },
        Tv { audio_format: Option<String> },
        LineIn { room: RoomId, name: Option<String> },
        /// Sound sent by this PC.
        PcAudio,
        AirPlay,
        Other { name: Option<String> },
    }

    /// A source to switch to.
    #[derive(Eq)]
    #[serde(tag = "kind", rename_all_fields = "camelCase")]
    pub enum SourceChoice {
        /// The room must have a TV input.
        Tv,
        /// The line-in of `room`, which may be another room.
        LineIn { room: RoomId },
        /// The group's queue, at the track it last played.
        Queue,
    }
}

/// Enough to put a room back as it was after PC sound or an announcement. It is stored on disk but
/// is not part of the interface contract. Its fields belong to `controller/library/snapshot.rs`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSnapshot {
    pub room: RoomId,
    /// The room that led the group. When it is not `room`, restoring means joining it again.
    pub coordinator: RoomId,
    pub state: PlaybackState,
    pub uri: String,
    pub uri_metadata: String,
    /// 1-based queue position, when `uri` is a queue.
    pub track: Option<u32>,
    /// The song there, to find it again when the queue changed. Losing it only loses that, so an
    /// older app may drop it.
    #[serde(default)]
    pub place: Option<QueuePlace>,
    pub position_seconds: Option<u32>,
    pub volume: u8,
    pub muted: bool,
}

/// A place in a queue that others can edit meanwhile: the song there says where it went, and the
/// songs next to it tell copies apart. Only `controller/library/queue.rs` makes and reads it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuePlace {
    /// 1-based, when it was noted.
    pub track: u32,
    pub song: String,
    pub previous: Option<String>,
    pub next: Option<String>,
}
