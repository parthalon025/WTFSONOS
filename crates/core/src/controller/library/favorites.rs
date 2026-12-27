use super::{
    items::{self, Playable},
    playlists, queue,
};
use crate::{
    controller::SonosController,
    didl::{self, DidlObject, Resource},
    error::{Error, Result},
    household::To,
    soap::Service,
    types::{Item, ItemId, RoomId, Settings},
};

const LIST: &str = "FV:2";

pub async fn list_favorites(c: &SonosController) -> Result<Vec<Item>> {
    let mut favorites: Vec<Item> = items::browse_all(c, LIST).await?.iter().map(row).collect();
    let order = c.store.read::<Settings>()?.favorite_order;
    // Stable, so those without a place stay in the speakers' order.
    favorites.sort_by_key(|f| order.iter().position(|id| *id == f.id).unwrap_or(order.len()));
    Ok(favorites)
}

fn row(object: &DidlObject) -> Item {
    let (kind, playable) = items::favorite(object);
    Item {
        kind,
        subtitle: object.description.clone().or_else(|| object.creator.clone()),
        playable: playable.is_some(),
        ..items::item(object, object.id.clone())
    }
}

/// Not yet confirmed on real speakers, so neither the interface nor the assistants offer it: see
/// "Waiting for a test on real speakers" in docs/ARCHITECTURE.md. A favorite that is already there
/// is not added twice.
async fn create(c: &SonosController, what: Playable) -> Result<()> {
    let listed = items::browse_all(c, LIST).await?;
    if listed.iter().any(|o| o.resource.as_ref().is_some_and(|r| r.uri == what.uri)) {
        return Ok(());
    }
    let art = didl::parse(&what.metadata)
        .ok()
        .and_then(|objects| objects.into_iter().next())
        .and_then(|object| object.art_uri);
    let scheme = what.uri.split(':').next().unwrap_or_default();
    let elements = didl::write(&DidlObject {
        parent_id: LIST.to_owned(),
        title: what.title,
        class: didl::FAVORITE_CLASS.to_owned(),
        art_uri: art,
        resource: Some(Resource {
            protocol_info: format!("{scheme}:*:*:*"),
            uri: what.uri,
            duration_seconds: None,
        }),
        resource_metadata: Some(what.metadata),
        ..DidlObject::default()
    });
    let args = [("ContainerID", LIST), ("Elements", elements.as_str())];
    c.household.call(To::Any, Service::ContentDirectory, "CreateObject", &args).await?;
    Ok(())
}

pub async fn add_favorite(c: &SonosController, item: ItemId) -> Result<()> {
    let what = items::resolve(c, &item, None).await?;
    create(c, what).await
}

pub async fn add_playing_to_favorites(c: &SonosController, room: RoomId) -> Result<()> {
    let lead = queue::lead(c, &room).await?;
    let to = To::Coordinator(&lead);
    let media = queue::media(c, to).await?;
    let (uri, metadata) = if media.uri == queue::queue_uri(&lead) {
        let track = queue::position(c, to).await?;
        (track.uri, track.metadata)
    } else {
        (media.uri, media.metadata)
    };
    // Inputs, groups and sound this PC sends are not things to come back to.
    let fleeting = [
        "x-rincon:",
        "x-rincon-queue:",
        "x-rincon-stream:",
        "x-sonos-htastream:",
        "x-sonos-vli:",
        "http:",
    ];
    if uri.is_empty() || fleeting.iter().any(|prefix| uri.starts_with(prefix)) {
        return Err(Error::InvalidInput("What is playing cannot be saved.".into()));
    }
    let (mut what, _) = items::reported(uri, metadata);
    if what.title.is_empty() {
        what.title = "Saved station".to_owned();
    }
    create(c, what).await
}

pub async fn remove_favorite(c: &SonosController, item: ItemId) -> Result<()> {
    let id = item.as_str();
    if !id.starts_with("FV:2/") {
        return Err(Error::ItemNotFound);
    }
    playlists::destroy(c, id).await?;
    c.store.update::<Settings>(|settings| {
        settings.favorite_order.retain(|kept| *kept != item);
        Ok(())
    })?;
    Ok(())
}

pub async fn set_favorite_order(c: &SonosController, items: Vec<ItemId>) -> Result<()> {
    c.store.update::<Settings>(|settings| {
        settings.favorite_order = items;
        Ok(())
    })?;
    Ok(())
}
