use super::{PlayerId, PlayerRole, RoomId, contract};

contract! {
    #[derive(Copy, Eq)]
    pub struct Battery {
        pub percent: u8,
        pub charging: bool,
    }

    /// System details of one speaker. Shown on this PC only, never logged or sent.
    pub struct DeviceDetails {
        pub id: PlayerId,
        pub role: PlayerRole,
        pub model: String,
        pub model_number: Option<String>,
        pub serial_number: Option<String>,
        pub software_version: Option<String>,
        pub hardware_version: Option<String>,
        pub address: String,
        pub mac_address: Option<String>,
        pub connection: ConnectionKind,
        pub microphone: MicrophoneState,
        pub battery: Option<Battery>,
    }

    #[derive(Copy, Eq)]
    pub enum ConnectionKind {
        Wired,
        Wireless,
        Unknown,
    }

    #[derive(Copy, Eq)]
    pub enum MicrophoneState {
        None,
        On,
        Off,
    }

    /// Lights, buttons and infrared. A null value means the room does not support it.
    #[derive(Copy, Eq, Default)]
    pub struct DeviceControls {
        pub status_light: Option<bool>,
        pub touch_lock: Option<bool>,
        pub ir_repeater: Option<bool>,
        pub ir_feedback_light: Option<bool>,
    }

    #[derive(Copy, Eq)]
    #[serde(tag = "setting", content = "value")]
    pub enum DeviceControlChange {
        StatusLight(bool),
        TouchLock(bool),
        IrRepeater(bool),
        IrFeedbackLight(bool),
    }

    #[derive(Copy, Eq)]
    pub enum AutoplaySource {
        Tv,
        LineIn,
    }

    /// What happens when the TV or line-in starts to play.
    #[derive(Eq)]
    pub struct Autoplay {
        /// The room that plays it. Null turns autoplay off.
        pub room: Option<RoomId>,
        /// The volume to start at. Null keeps the current volume.
        pub volume: Option<u8>,
        /// True also plays in the rooms grouped with `room`.
        pub include_grouped_rooms: bool,
    }

    #[derive(Eq)]
    pub struct LineIn {
        pub name: String,
        /// 0 to 12.
        pub level: u8,
        pub connected: Option<bool>,
    }

    #[derive(Eq)]
    pub struct SpeakerUpdate {
        pub available: bool,
        pub version: Option<String>,
    }
}
