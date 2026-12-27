use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::Service,
    types::{Playback, RepeatMode, RoomId},
};

pub async fn get_playback(_: &SonosController, _room: RoomId) -> Result<Playback> {
    Err(Error::NotImplemented("get_playback"))
}

pub async fn play(c: &SonosController, room: RoomId) -> Result<()> {
    let to = To::Coordinator(&room);
    c.household.call(to, Service::AvTransport, "Play", &[("Speed", "1")]).await?;
    Ok(())
}

pub async fn pause(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("pause"))
}

pub async fn stop(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("stop"))
}

pub async fn next_track(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("next_track"))
}

pub async fn previous_track(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("previous_track"))
}

pub async fn seek(_: &SonosController, _room: RoomId, _seconds: u32) -> Result<()> {
    Err(Error::NotImplemented("seek"))
}

pub async fn skip(_: &SonosController, _room: RoomId, _seconds: i32) -> Result<()> {
    Err(Error::NotImplemented("skip"))
}

pub async fn set_shuffle(_: &SonosController, _room: RoomId, _on: bool) -> Result<()> {
    Err(Error::NotImplemented("set_shuffle"))
}

pub async fn set_repeat(_: &SonosController, _room: RoomId, _mode: RepeatMode) -> Result<()> {
    Err(Error::NotImplemented("set_repeat"))
}

pub async fn set_crossfade(_: &SonosController, _room: RoomId, _on: bool) -> Result<()> {
    Err(Error::NotImplemented("set_crossfade"))
}

pub async fn set_sleep_timer(
    _: &SonosController,
    _room: RoomId,
    _minutes: Option<u32>,
) -> Result<()> {
    Err(Error::NotImplemented("set_sleep_timer"))
}
