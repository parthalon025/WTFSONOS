use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Autoplay, AutoplaySource, LineIn, RoomId, SourceChoice},
};

pub async fn switch_source(
    _: &SonosController,
    _room: RoomId,
    _source: SourceChoice,
) -> Result<()> {
    Err(Error::NotImplemented("switch_source"))
}

pub async fn play_url(
    _: &SonosController,
    _room: RoomId,
    _url: String,
    _title: Option<String>,
) -> Result<()> {
    Err(Error::NotImplemented("play_url"))
}

pub async fn get_autoplay(
    _: &SonosController,
    _room: RoomId,
    _source: AutoplaySource,
) -> Result<Autoplay> {
    Err(Error::NotImplemented("get_autoplay"))
}

pub async fn set_autoplay(
    _: &SonosController,
    _room: RoomId,
    _source: AutoplaySource,
    _autoplay: Autoplay,
) -> Result<()> {
    Err(Error::NotImplemented("set_autoplay"))
}

pub async fn get_line_in(_: &SonosController, _room: RoomId) -> Result<LineIn> {
    Err(Error::NotImplemented("get_line_in"))
}

pub async fn set_line_in(
    _: &SonosController,
    _room: RoomId,
    _name: String,
    _level: u8,
) -> Result<()> {
    Err(Error::NotImplemented("set_line_in"))
}
