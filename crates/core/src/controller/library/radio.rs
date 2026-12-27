use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Item, ItemId},
};

pub async fn list_radio_stations(_: &SonosController) -> Result<Vec<Item>> {
    Err(Error::NotImplemented("list_radio_stations"))
}

pub async fn add_radio_station(_: &SonosController, _title: String, _url: String) -> Result<()> {
    Err(Error::NotImplemented("add_radio_station"))
}

pub async fn remove_radio_station(_: &SonosController, _item: ItemId) -> Result<()> {
    Err(Error::NotImplemented("remove_radio_station"))
}
