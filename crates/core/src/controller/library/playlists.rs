use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Item, ItemId, ItemPage},
};

pub async fn list_playlists(_: &SonosController) -> Result<Vec<Item>> {
    Err(Error::NotImplemented("list_playlists"))
}

pub async fn get_playlist(
    _: &SonosController,
    _playlist: ItemId,
    _offset: u32,
    _limit: u32,
) -> Result<ItemPage> {
    Err(Error::NotImplemented("get_playlist"))
}

pub async fn create_playlist(_: &SonosController, _title: String) -> Result<Item> {
    Err(Error::NotImplemented("create_playlist"))
}

pub async fn add_to_playlist(_: &SonosController, _playlist: ItemId, _item: ItemId) -> Result<()> {
    Err(Error::NotImplemented("add_to_playlist"))
}

pub async fn remove_from_playlist(
    _: &SonosController,
    _playlist: ItemId,
    _indexes: Vec<u32>,
    _update_id: u32,
) -> Result<()> {
    Err(Error::NotImplemented("remove_from_playlist"))
}

pub async fn move_in_playlist(
    _: &SonosController,
    _playlist: ItemId,
    _from: u32,
    _to: u32,
    _update_id: u32,
) -> Result<()> {
    Err(Error::NotImplemented("move_in_playlist"))
}

pub async fn rename_playlist(_: &SonosController, _playlist: ItemId, _title: String) -> Result<()> {
    Err(Error::NotImplemented("rename_playlist"))
}

pub async fn delete_playlist(_: &SonosController, _playlist: ItemId) -> Result<()> {
    Err(Error::NotImplemented("delete_playlist"))
}
