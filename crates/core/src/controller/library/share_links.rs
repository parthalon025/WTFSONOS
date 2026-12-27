use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{PlayMode, RoomId, ShareLink},
};

pub async fn inspect_share_link(_: &SonosController, _url: String) -> Result<ShareLink> {
    Err(Error::NotImplemented("inspect_share_link"))
}

pub async fn play_share_link(
    _: &SonosController,
    _room: RoomId,
    _url: String,
    _mode: PlayMode,
) -> Result<()> {
    Err(Error::NotImplemented("play_share_link"))
}
