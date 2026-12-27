use super::{Battery, GroupId, Playback, PlayerId, RoomId, contract};

contract! {
    /// Everything the interface shows at a glance.
    #[derive(Default)]
    pub struct System {
        pub rooms: Vec<Room>,
        pub groups: Vec<Group>,
        /// True when this is the last known state and no speaker has answered yet.
        pub stale: bool,
    }

    /// One room. Stereo pairs, surrounds and subs appear only as `players` of their room.
    pub struct Room {
        pub id: RoomId,
        pub name: String,
        /// The primary player's model, for example "Sonos One".
        pub model: String,
        pub players: Vec<Player>,
        pub capabilities: Capabilities,
        /// 0 to 100.
        pub volume: u8,
        pub muted: bool,
        /// Set when the output level is fixed and `volume` cannot change.
        pub fixed_volume: bool,
        /// The level WTFSONOS holds this room at inside a group, if locked.
        pub locked_volume: Option<u8>,
        pub battery: Option<Battery>,
        /// False when the speaker is known but did not answer.
        pub reachable: bool,
    }

    pub struct Player {
        pub id: PlayerId,
        pub model: String,
        pub role: PlayerRole,
    }

    #[derive(Copy, Eq)]
    pub enum PlayerRole {
        Primary,
        /// The other half of a stereo pair.
        PairRight,
        SurroundLeft,
        SurroundRight,
        Sub,
        /// Bonded in a way WTFSONOS does not manage.
        Other,
    }

    /// What a room can do, confirmed by its description and a successful read.
    /// The interface shows a control only when its flag is true.
    #[derive(Copy, Eq, Default)]
    #[serde(default)]
    pub struct Capabilities {
        pub tv: bool,
        pub line_in: bool,
        pub battery: bool,
        pub balance: bool,
        pub night_sound: bool,
        /// Highest Speech Enhancement level: 0 means unsupported, 1 is on/off, 4 is an Ultra bar.
        pub speech_enhancement_levels: u8,
        pub lip_sync: bool,
        pub surrounds: bool,
        pub sub: bool,
        pub height: bool,
        pub trueplay: bool,
        pub volume_limit: bool,
        pub fixed_output: bool,
        pub ir_repeater: bool,
        pub ir_feedback_light: bool,
        pub status_light: bool,
        pub touch_lock: bool,
    }

    /// Rooms playing together. A room on its own is a group of one.
    pub struct Group {
        pub id: GroupId,
        pub coordinator: RoomId,
        /// Includes the coordinator, first.
        pub members: Vec<RoomId>,
        pub volume: u8,
        pub muted: bool,
        pub playback: Playback,
    }

    /// Speakers that can be bonded to a room now, matched by model.
    #[derive(Default)]
    pub struct BondingOptions {
        pub pair_with: Vec<RoomId>,
        pub surrounds: Vec<RoomId>,
        pub subs: Vec<Player>,
        pub can_separate_pair: bool,
        pub can_remove_surrounds: bool,
        pub removable_subs: Vec<Player>,
    }
}
