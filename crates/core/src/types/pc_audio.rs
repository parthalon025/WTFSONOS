use super::{OutputId, RoomId, contract};

contract! {
    pub struct AudioOutput {
        pub id: OutputId,
        pub name: String,
        pub is_default: bool,
        /// True when it is enabled and connected.
        pub active: bool,
    }

    /// Ties a Windows output to a room: sound sent to `output` plays in `room`.
    #[derive(Eq)]
    pub struct PcAudioRoute {
        pub output: OutputId,
        pub room: RoomId,
        /// Show the output in Windows under the room's name. The old name is kept for restore.
        pub rename_output: bool,
    }

    #[derive(Default)]
    pub struct PcAudioStatus {
        pub route: Option<PcAudioRoute>,
        pub state: PcAudioState,
    }

    #[derive(Eq, Default)]
    #[serde(tag = "kind")]
    pub enum PcAudioState {
        #[default]
        Off,
        /// The route is set and its output is not in use.
        Waiting,
        /// Starting on the speaker.
        Starting { room: RoomId },
        Streaming { room: RoomId },
        /// The output is idle. The speaker is released when this reaches zero.
        Releasing { room: RoomId, seconds: u32 },
        Failed { message: String },
    }
}
