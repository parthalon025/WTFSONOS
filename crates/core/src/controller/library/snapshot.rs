use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{PlaybackSnapshot, RoomId},
};

pub async fn capture_playback(_: &SonosController, _room: RoomId) -> Result<PlaybackSnapshot> {
    Err(Error::NotImplemented("capture_playback"))
}

pub async fn restore_playback(_: &SonosController, _snapshot: PlaybackSnapshot) -> Result<()> {
    Err(Error::NotImplemented("restore_playback"))
}
