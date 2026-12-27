use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{RoomId, Sound, SoundChange},
};

pub async fn get_sound(_: &SonosController, _room: RoomId) -> Result<Sound> {
    Err(Error::NotImplemented("get_sound"))
}

pub async fn set_sound(_: &SonosController, _room: RoomId, _change: SoundChange) -> Result<()> {
    Err(Error::NotImplemented("set_sound"))
}

pub async fn reset_sound(_: &SonosController, _room: RoomId) -> Result<Sound> {
    Err(Error::NotImplemented("reset_sound"))
}
