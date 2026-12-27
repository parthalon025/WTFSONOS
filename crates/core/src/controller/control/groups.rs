use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::RoomId,
};

pub async fn join_room(_: &SonosController, _room: RoomId, _with: RoomId) -> Result<()> {
    Err(Error::NotImplemented("join_room"))
}

pub async fn leave_group(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("leave_group"))
}

pub async fn set_group_members(
    _: &SonosController,
    _coordinator: RoomId,
    _members: Vec<RoomId>,
) -> Result<()> {
    Err(Error::NotImplemented("set_group_members"))
}

pub async fn group_all(_: &SonosController, _coordinator: RoomId) -> Result<()> {
    Err(Error::NotImplemented("group_all"))
}

pub async fn ungroup_all(_: &SonosController) -> Result<()> {
    Err(Error::NotImplemented("ungroup_all"))
}

pub async fn move_playback(
    _: &SonosController,
    _from: RoomId,
    _to: RoomId,
    _keep_source_joined: bool,
) -> Result<()> {
    Err(Error::NotImplemented("move_playback"))
}
