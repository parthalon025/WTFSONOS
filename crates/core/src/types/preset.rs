use super::{ItemId, PresetId, RoomId, SoundChange, contract};

contract! {
    /// A saved group, with optional volumes, content and sound settings.
    pub struct Preset {
        pub id: PresetId,
        #[serde(flatten)]
        pub contents: PresetContents,
    }

    pub struct PresetContents {
        pub name: String,
        /// The first room leads the group.
        pub rooms: Vec<PresetRoom>,
        /// What to play. Null only groups the rooms and sets their levels.
        pub item: Option<PresetItem>,
    }

    pub struct PresetRoom {
        pub room: RoomId,
        /// Null keeps the current volume.
        pub volume: Option<u8>,
        pub sound: Vec<SoundChange>,
    }

    #[derive(Eq)]
    pub struct PresetItem {
        pub id: ItemId,
        pub title: String,
        pub shuffle: bool,
    }

    /// What `announce` plays. The rooms then return to what they were playing.
    #[derive(Eq)]
    #[serde(tag = "kind")]
    pub enum Announcement {
        /// Spoken with a Windows voice.
        Text { text: String },
        /// The built-in chime.
        Chime,
    }
}
