use super::{items, queue};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::{Service, escape},
    types::{Item, ItemId, ItemPage},
};

/// `AddAtIndex` for "at the end".
const AT_END: &str = "4294967295";

pub async fn list_playlists(c: &SonosController) -> Result<Vec<Item>> {
    let objects = items::browse_all(c, "SQ:").await?;
    Ok(objects.iter().map(|o| Item { container: true, ..items::item(o, o.id.clone()) }).collect())
}

/// Refuses anything that is not a saved playlist, so that no edit can reach another list.
fn checked(playlist: &ItemId) -> Result<&str> {
    let id = playlist.as_str();
    if items::is_playlist(id) { Ok(id) } else { Err(Error::ItemNotFound) }
}

pub async fn get_playlist(
    c: &SonosController,
    playlist: ItemId,
    offset: u32,
    limit: u32,
) -> Result<ItemPage> {
    let id = checked(&playlist)?;
    let page = items::browse(c, To::Any, id, offset, limit).await?;
    let items = (offset..)
        .zip(&page.objects)
        .map(|(index, object)| items::item(object, items::position_id("p", id, index, object)))
        .collect();
    Ok(ItemPage { items, offset, total: page.total, update_id: page.update_id })
}

pub async fn create_playlist(c: &SonosController, title: String) -> Result<Item> {
    let title = items::name(&title)?;
    let args = [("Title", title), ("EnqueuedURI", ""), ("EnqueuedURIMetaData", "")];
    let answer = c.household.call(To::Any, Service::AvTransport, "CreateSavedQueue", &args).await?;
    Ok(queue::new_playlist(answer.text("AssignedObjectID")?, title))
}

pub async fn add_to_playlist(c: &SonosController, playlist: ItemId, item: ItemId) -> Result<()> {
    let id = checked(&playlist)?;
    let what = items::resolve(c, &item, None).await?;
    if what.is_stream() {
        let message = "Radio and inputs cannot be added to a playlist.";
        return Err(Error::InvalidInput(message.into()));
    }
    let page = items::browse(c, To::Any, id, 0, 1).await?;
    let update_id = page.update_id.to_string();
    let args = [
        ("ObjectID", id),
        ("UpdateID", update_id.as_str()),
        ("EnqueuedURI", what.uri.as_str()),
        ("EnqueuedURIMetaData", what.metadata.as_str()),
        ("AddAtIndex", AT_END),
    ];
    queue::add_once(c, To::Any, id, page.total, "AddURIToSavedQueue", &args).await.map(drop)
}

/// The playlist's length, when it is still the one the caller read.
async fn unchanged(c: &SonosController, id: &str, update_id: u32) -> Result<u32> {
    let page = items::browse(c, To::Any, id, 0, 1).await?;
    if page.update_id == update_id { Ok(page.total) } else { Err(Error::ListChanged) }
}

/// `tracks` and `places` are 0-based and separated by commas. Empty `places` removes the tracks.
async fn reorder(
    c: &SonosController,
    id: &str,
    update_id: u32,
    tracks: &str,
    places: &str,
) -> Result<()> {
    let update_id = update_id.to_string();
    let args = [
        ("ObjectID", id),
        ("UpdateID", update_id.as_str()),
        ("TrackList", tracks),
        ("NewPositionList", places),
    ];
    let action = "ReorderTracksInSavedQueue";
    c.household.call(To::Any, Service::AvTransport, action, &args).await?;
    Ok(())
}

pub async fn remove_from_playlist(
    c: &SonosController,
    playlist: ItemId,
    mut indexes: Vec<u32>,
    update_id: u32,
) -> Result<()> {
    let id = checked(&playlist)?;
    let total = unchanged(c, id, update_id).await?;
    indexes.sort_unstable();
    indexes.dedup();
    if indexes.last().is_some_and(|&last| last >= total) {
        return Err(Error::InvalidInput("That track is not in the playlist.".into()));
    }
    if indexes.is_empty() {
        return Ok(());
    }
    let tracks: Vec<_> = indexes.iter().map(u32::to_string).collect();
    reorder(c, id, update_id, &tracks.join(","), "").await
}

pub async fn move_in_playlist(
    c: &SonosController,
    playlist: ItemId,
    from: u32,
    to: u32,
    update_id: u32,
) -> Result<()> {
    let id = checked(&playlist)?;
    let total = unchanged(c, id, update_id).await?;
    if from >= total || to >= total {
        return Err(Error::InvalidInput("That track cannot be moved there.".into()));
    }
    if from == to {
        return Ok(());
    }
    reorder(c, id, update_id, &from.to_string(), &to.to_string()).await
}

/// Not yet confirmed on real speakers.
pub async fn rename_playlist(c: &SonosController, playlist: ItemId, title: String) -> Result<()> {
    let id = checked(&playlist)?;
    let title = items::name(&title)?;
    let old = items::find(c, "SQ:", id).await?.title;
    let tag = |title: &str| format!("<dc:title>{}</dc:title>", escape(title));
    let (current, new) = (tag(&old), tag(title));
    let args =
        [("ObjectID", id), ("CurrentTagValue", current.as_str()), ("NewTagValue", new.as_str())];
    c.household.call(To::Any, Service::ContentDirectory, "UpdateObject", &args).await?;
    Ok(())
}

pub async fn delete_playlist(c: &SonosController, playlist: ItemId) -> Result<()> {
    destroy(c, checked(&playlist)?).await
}

/// The caller has checked that `id` is in the list it means to delete from.
pub(super) async fn destroy(c: &SonosController, id: &str) -> Result<()> {
    let args = [("ObjectID", id)];
    c.household.call(To::Any, Service::ContentDirectory, "DestroyObject", &args).await?;
    Ok(())
}
