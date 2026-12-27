use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Item, ItemId, RoomId},
};

pub async fn list_favorites(_: &SonosController) -> Result<Vec<Item>> {
    Err(Error::NotImplemented("list_favorites"))
}

pub async fn add_favorite(_: &SonosController, _item: ItemId) -> Result<()> {
    Err(Error::NotImplemented("add_favorite"))
}

pub async fn add_playing_to_favorites(_: &SonosController, _room: RoomId) -> Result<()> {
    Err(Error::NotImplemented("add_playing_to_favorites"))
}

pub async fn remove_favorite(_: &SonosController, _item: ItemId) -> Result<()> {
    Err(Error::NotImplemented("remove_favorite"))
}

pub async fn set_favorite_order(_: &SonosController, _items: Vec<ItemId>) -> Result<()> {
    Err(Error::NotImplemented("set_favorite_order"))
}
