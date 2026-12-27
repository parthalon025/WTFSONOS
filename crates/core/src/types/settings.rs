use std::collections::BTreeMap;

use super::{ItemId, PcAudioRoute, RoomId, contract};

contract! {
    /// Everything the user chose. Anything that touches Windows is off until chosen.
    #[serde(default)]
    pub struct Settings {
        pub theme: Theme,
        pub default_room: Option<RoomId>,
        /// Rooms in the user's order. Rooms not listed follow by name.
        pub room_order: Vec<RoomId>,
        pub pinned_rooms: Vec<RoomId>,
        pub hidden_rooms: Vec<RoomId>,
        /// Speakers added by address, as "host" or "host:port".
        pub manual_speakers: Vec<String>,
        pub favorite_order: Vec<ItemId>,
        /// How far one key press or wheel step moves the volume, 1 to 10.
        pub volume_step: u8,
        pub volume_locks: BTreeMap<RoomId, u8>,
        pub start_at_sign_in: bool,
        pub media_keys: bool,
        pub hotkeys: Vec<Hotkey>,
        pub pc_audio_route: Option<PcAudioRoute>,
        pub assistant: AssistantSettings,
        /// The three steps of the first start were finished or skipped.
        pub welcomed: bool,
        /// Look for new versions and install them. Off means no update traffic at all.
        pub automatic_updates: bool,
        /// The app was uninstalled with its settings kept, and is here again. The uninstall sets
        /// it; the "Back together" screen clears it.
        pub came_back: bool,
    }

    #[derive(Copy, Eq, Default)]
    pub enum Theme {
        #[default]
        System,
        Light,
        Dark,
    }

    #[derive(Eq)]
    pub struct Hotkey {
        pub action: HotkeyAction,
        /// Tauri accelerator syntax, for example "Ctrl+Alt+Space".
        pub keys: String,
    }

    #[derive(Copy, Eq)]
    pub enum HotkeyAction {
        PlayPause,
        Next,
        Previous,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        OpenFlyout,
    }

    /// Limits on AI assistants. Only the interface can change them.
    #[derive(Copy, Eq)]
    #[serde(default)]
    pub struct AssistantSettings {
        /// The loudest level an assistant can set, 0 to 100.
        pub volume_cap: u8,
        pub allow_play_url: bool,
        pub allow_room_setup: bool,
    }

    /// One setting to change.
    #[serde(tag = "setting", content = "value")]
    pub enum SettingChange {
        Theme(Theme),
        DefaultRoom(Option<RoomId>),
        RoomOrder(Vec<RoomId>),
        PinnedRooms(Vec<RoomId>),
        HiddenRooms(Vec<RoomId>),
        VolumeStep(u8),
        StartAtSignIn(bool),
        MediaKeys(bool),
        Hotkeys(Vec<Hotkey>),
        Assistant(AssistantSettings),
        Welcomed(bool),
        AutomaticUpdates(bool),
        CameBack(bool),
    }
}

impl Default for AssistantSettings {
    fn default() -> Self {
        Self { volume_cap: 60, allow_play_url: false, allow_room_setup: false }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            default_room: None,
            room_order: Vec::new(),
            pinned_rooms: Vec::new(),
            hidden_rooms: Vec::new(),
            manual_speakers: Vec::new(),
            favorite_order: Vec::new(),
            volume_step: 2,
            volume_locks: BTreeMap::new(),
            start_at_sign_in: false,
            media_keys: false,
            hotkeys: Vec::new(),
            pc_audio_route: None,
            assistant: AssistantSettings::default(),
            welcomed: false,
            automatic_updates: true,
            came_back: false,
        }
    }
}

impl Settings {
    /// Applies a change, keeping every value in range.
    pub fn apply(&mut self, change: SettingChange) {
        match change {
            SettingChange::Theme(v) => self.theme = v,
            SettingChange::DefaultRoom(v) => self.default_room = v,
            SettingChange::RoomOrder(v) => self.room_order = v,
            SettingChange::PinnedRooms(v) => self.pinned_rooms = v,
            SettingChange::HiddenRooms(v) => self.hidden_rooms = v,
            SettingChange::VolumeStep(v) => self.volume_step = v.clamp(1, 10),
            SettingChange::StartAtSignIn(v) => self.start_at_sign_in = v,
            SettingChange::MediaKeys(v) => self.media_keys = v,
            SettingChange::Hotkeys(v) => self.hotkeys = v,
            SettingChange::Welcomed(v) => self.welcomed = v,
            SettingChange::AutomaticUpdates(v) => self.automatic_updates = v,
            SettingChange::CameBack(v) => self.came_back = v,
            SettingChange::Assistant(v) => {
                self.assistant = AssistantSettings { volume_cap: v.volume_cap.min(100), ..v };
            }
        }
    }
}
