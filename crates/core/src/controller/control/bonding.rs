use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{BondingOptions, PlayerId, RoomId},
};

pub async fn get_bonding_options(_: &SonosController, _room: RoomId) -> Result<BondingOptions> {
    Err(Error::NotImplemented("get_bonding_options"))
}

pub async fn create_stereo_pair(_: &SonosController, _left: RoomId, _right: RoomId) -> Result<()> {
    Err(Error::NotImplemented("create_stereo_pair"))
}

pub async fn separate_stereo_pair(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("separate_stereo_pair"))
}

pub async fn add_surrounds(
    _: &SonosController,
    _room: RoomId,
    _left: RoomId,
    _right: RoomId,
) -> Result<()> {
    Err(Error::NotImplemented("add_surrounds"))
}

pub async fn remove_surrounds(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("remove_surrounds"))
}

pub async fn add_sub(_: &SonosController, _room: RoomId, _sub: PlayerId) -> Result<()> {
    Err(Error::NotImplemented("add_sub"))
}

pub async fn remove_sub(_: &SonosController, _room: RoomId, _sub: PlayerId) -> Result<()> {
    Err(Error::NotImplemented("remove_sub"))
}
