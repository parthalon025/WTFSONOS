use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! id {
    ($($(#[$doc:meta])* $name:ident;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]

        pub struct $name(pub String);

        impl $name {
            pub fn as_str(&self) -> &str { &self.0 }
        }
        impl From<&str> for $name {
            fn from(value: &str) -> Self { Self(value.to_owned()) }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
        }
    )*};
}

id! {
    /// One physical speaker, by its UPnP UUID.
    PlayerId;
    /// A room: the id of its primary player. Bonded speakers share their primary's room.
    RoomId;
    /// A group as Sonos names it. It changes whenever the coordinator changes, so use it only as a
    /// list key. Commands take any `RoomId` in the group instead.
    GroupId;
    /// Anything playable: a favorite, playlist, station, library entry or history entry. Opaque.
    ItemId;
    /// A preset stored by WTFSONOS.
    PresetId;
    /// A Sonos alarm.
    AlarmId;
    /// Album art, loadable only through the art proxy. Opaque.
    ArtId;
    /// A Windows sound output.
    OutputId;
}

impl From<&PlayerId> for RoomId {
    fn from(player: &PlayerId) -> Self {
        Self(player.0.clone())
    }
}

impl From<&RoomId> for PlayerId {
    fn from(room: &RoomId) -> Self {
        Self(room.0.clone())
    }
}
