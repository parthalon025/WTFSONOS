use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{RoomId, System},
};

pub async fn set_room_volume(_: &SonosController, _room: RoomId, _level: u8) -> Result<u8> {
    Err(Error::NotImplemented("set_room_volume"))
}

pub async fn adjust_room_volume(_: &SonosController, _room: RoomId, _delta: i8) -> Result<u8> {
    Err(Error::NotImplemented("adjust_room_volume"))
}

pub async fn set_room_mute(_: &SonosController, _room: RoomId, _muted: bool) -> Result<()> {
    Err(Error::NotImplemented("set_room_mute"))
}

pub async fn begin_group_volume(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("begin_group_volume"))
}

pub async fn set_group_volume(_: &SonosController, _room: RoomId, _level: u8) -> Result<u8> {
    Err(Error::NotImplemented("set_group_volume"))
}

pub async fn adjust_group_volume(_: &SonosController, _room: RoomId, _delta: i8) -> Result<u8> {
    Err(Error::NotImplemented("adjust_group_volume"))
}

pub async fn set_group_mute(_: &SonosController, _room: RoomId, _muted: bool) -> Result<()> {
    Err(Error::NotImplemented("set_group_mute"))
}

pub async fn level_group(_: &SonosController, _room: RoomId, _level: u8) -> Result<()> {
    Err(Error::NotImplemented("level_group"))
}

pub async fn lock_room_volume(
    _: &SonosController,
    _room: RoomId,
    _level: Option<u8>,
) -> Result<()> {
    Err(Error::NotImplemented("lock_room_volume"))
}

/// Puts rooms in `system` that drifted from their locked volume back to it.
pub async fn hold_locked_volumes(_: &SonosController, _system: &System) -> Result<()> {
    Err(Error::NotImplemented("hold_locked_volumes"))
}
