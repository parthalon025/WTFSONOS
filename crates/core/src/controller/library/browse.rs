use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{IndexEntry, ItemId, ItemPage, LibraryCategory, LibraryStatus},
};

pub async fn browse_library(
    _: &SonosController,
    _container: Option<ItemId>,
    _offset: u32,
    _limit: u32,
) -> Result<ItemPage> {
    Err(Error::NotImplemented("browse_library"))
}

pub async fn search_library(
    _: &SonosController,
    _category: LibraryCategory,
    _query: String,
    _offset: u32,
    _limit: u32,
) -> Result<ItemPage> {
    Err(Error::NotImplemented("search_library"))
}

pub async fn get_library_index(_: &SonosController, _container: ItemId) -> Result<Vec<IndexEntry>> {
    Err(Error::NotImplemented("get_library_index"))
}

pub async fn get_library_status(_: &SonosController) -> Result<LibraryStatus> {
    Err(Error::NotImplemented("get_library_status"))
}

pub async fn reindex_library(_: &SonosController) -> Result<()> {
    Err(Error::NotImplemented("reindex_library"))
}

pub async fn remove_library_share(_: &SonosController, _share: ItemId) -> Result<()> {
    Err(Error::NotImplemented("remove_library_share"))
}
