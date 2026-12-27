use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Item, ItemId, ItemPage, PlayMode, RoomId},
};

pub async fn get_queue(
    _: &SonosController,
    _room: RoomId,
    _offset: u32,
    _limit: u32,
) -> Result<ItemPage> {
    Err(Error::NotImplemented("get_queue"))
}

pub async fn play_item(
    _: &SonosController,
    _room: RoomId,
    _item: ItemId,
    _mode: PlayMode,
) -> Result<()> {
    Err(Error::NotImplemented("play_item"))
}

pub async fn play_queue_position(_: &SonosController, _room: RoomId, _index: u32) -> Result<()> {
    Err(Error::NotImplemented("play_queue_position"))
}

pub async fn remove_from_queue(
    _: &SonosController,
    _room: RoomId,
    _indexes: Vec<u32>,
    _update_id: u32,
) -> Result<()> {
    Err(Error::NotImplemented("remove_from_queue"))
}

pub async fn move_in_queue(
    _: &SonosController,
    _room: RoomId,
    _start: u32,
    _count: u32,
    _insert_before: u32,
    _update_id: u32,
) -> Result<()> {
    Err(Error::NotImplemented("move_in_queue"))
}

pub async fn clear_queue(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("clear_queue"))
}

pub async fn save_queue_as_playlist(
    _: &SonosController,
    _room: RoomId,
    _title: String,
) -> Result<Item> {
    Err(Error::NotImplemented("save_queue_as_playlist"))
}
