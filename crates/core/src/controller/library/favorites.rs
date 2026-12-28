//! The household's favorites. Real speakers list a new or removed one only after some seconds, so
//! a change is waited for, and shown as made in the meantime.

use std::time::{SystemTime, UNIX_EPOCH};

use tokio::time::sleep;

use super::{
    items::{self, Playable},
    or_warn, playlists, queue,
};
use crate::{
    controller::SonosController,
    didl::{self, DidlObject, Resource},
    error::{Error, Result},
    household::To,
    soap::Service,
    store::{FavoriteChange, History},
    types::{Item, ItemId, ItemKind, RoomId, Settings},
};

const LIST: &str = "FV:2";
/// How often the list is read to see a change arrive.
const LOOKS: u32 = 30;
/// How long a change is shown as made before the speakers' own list is believed again, in seconds.
const REMEMBERED: u64 = 60;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn changes(c: &SonosController) -> Vec<FavoriteChange> {
    let now = now();
    let history = or_warn("recent changes to favorites are not known", c.store.read::<History>());
    let mut changes = history.unwrap_or_default().favorite_changes;
    changes.retain(|change| now.saturating_sub(change.at) < REMEMBERED);
    changes
}

/// Changes what is remembered. The speakers have the favorites, so a failure is not theirs.
fn update(c: &SonosController, change: impl FnOnce(&mut Vec<FavoriteChange>)) {
    let result = c.store.update::<History>(|history| {
        change(&mut history.favorite_changes);
        Ok(())
    });
    or_warn("a change to the favorites is not remembered", result);
}

/// Keeps what was just done to the favorite `id`, in place of anything kept for it before.
fn remember(c: &SonosController, id: &str, elements: Option<String>) {
    let at = now();
    update(c, |changes| {
        changes.retain(|k| k.id != id && at.saturating_sub(k.at) < REMEMBERED);
        changes.push(FavoriteChange { id: id.to_owned(), elements, at });
    });
}

/// The favorites as they are: what the speakers list, with the changes they do not show yet.
async fn current(c: &SonosController) -> Result<Vec<DidlObject>> {
    let mut listed = items::browse_all(c, LIST).await?;
    let mut arrived = Vec::new();
    for change in changes(c) {
        let Some(elements) = &change.elements else {
            let before = listed.len();
            listed.retain(|o| o.id != change.id);
            if listed.len() == before {
                arrived.push(change.id);
            }
            continue;
        };
        let Some(object) = didl::parse(elements)?.into_iter().next() else { continue };
        let object = DidlObject { id: change.id, ..object };
        if listed.iter().any(|o| o.id == object.id || (is_guess(&object) && same(o, &object))) {
            arrived.push(object.id);
        } else {
            listed.push(object);
        }
    }
    // From now on the speakers are believed: a later change in another app must not be undone.
    if !arrived.is_empty() {
        update(c, |changes| changes.retain(|change| !arrived.contains(&change.id)));
    }
    Ok(listed)
}

fn same(one: &DidlObject, other: &DidlObject) -> bool {
    items::song(items::uri_of(one)) == items::song(items::uri_of(other))
}

/// True for a favorite that was sent to the speakers and has no id, because their answer was lost.
fn is_guess(object: &DidlObject) -> bool {
    object.id.starts_with('?')
}

pub(super) async fn find(c: &SonosController, id: &str) -> Result<DidlObject> {
    current(c).await?.into_iter().find(|o| o.id == id).ok_or(Error::ItemNotFound)
}

/// Waits, up to a limit, until the speakers' own list shows the change.
async fn wait(c: &SonosController, there: impl Fn(&[DidlObject]) -> bool + Send) -> Result<()> {
    for look in 0..LOOKS {
        if there(&items::browse_all(c, LIST).await?) {
            // This forgets the change. If it fails, the next look at the favorites does so.
            let _ = current(c).await;
            return Ok(());
        }
        if look + 1 < LOOKS {
            sleep(super::pause()).await;
        }
    }
    Err(Error::FavoritesNotUpdated)
}

pub async fn list_favorites(c: &SonosController) -> Result<Vec<Item>> {
    let current = current(c).await?;
    let mut favorites: Vec<Item> = current.iter().filter(|o| !is_guess(o)).map(row).collect();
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
        favoritable: false,
        ..items::item(object, object.id.clone())
    }
}

/// Confirmed on real speakers for a saved playlist and for a song from Apple Music. A favorite that
/// is already there is not added twice.
async fn create(c: &SonosController, what: Playable) -> Result<()> {
    let apple = items::apple_song(&what.uri);
    let playlist = what.kind == ItemKind::Playlist && what.uri.starts_with("file:");
    if !playlist && apple.is_none() {
        let message = "Only Sonos playlists and songs from Apple Music can be added to favorites \
                       for now.";
        return Err(Error::InvalidInput(message.into()));
    }
    // One at a time: two adds of the same thing would both find it missing.
    let turn = super::turn(c, "favorites", super::limit(super::LONGEST_TURN)).await?;
    let song = items::song(&what.uri);
    let listed = |objects: &[DidlObject]| {
        objects.iter().any(|object| items::song(items::uri_of(object)) == song)
    };
    // It can be there all along, or added a moment ago and not listed yet.
    if !listed(&current(c).await?) {
        let elements = favorite_of(what, apple);
        let args = [("ContainerID", LIST), ("Elements", elements.as_str())];
        let service = Service::ContentDirectory;
        let answer = c.household.call(To::Any, service, "CreateObject", &args).await;
        let id = match answer.and_then(|answer| answer.text("ObjectID").map(str::to_owned)) {
            // Perhaps it was added. The list will tell, and until then it counts as added.
            Err(lost) if lost.unanswered() => format!("?{song}"),
            id => id?,
        };
        remember(c, &id, Some(elements));
    }
    drop(turn);
    wait(c, listed).await
}

/// What to send to make a favorite of `what`.
fn favorite_of(what: Playable, apple: Option<String>) -> String {
    let source = didl::parse(&what.metadata).ok().and_then(|objects| objects.into_iter().next());
    let art = source.as_ref().and_then(|object| object.art_uri.clone());
    let creator = source.as_ref().and_then(|object| object.creator.clone());
    // What a favorite says to send is an item with no address of its own, whatever it came from.
    let metadata = match (apple, source) {
        // Queue entries name no account, and their own ids mean nothing later.
        (Some(song), _) => {
            let mut object = DidlObject {
                title: what.title.clone(),
                class: "object.item.audioItem.musicTrack".to_owned(),
                ..DidlObject::default()
            };
            items::describe_apple_song(&mut object, &song);
            didl::write(&object)
        }
        (None, Some(object)) => didl::write(&DidlObject {
            id: object.id,
            parent_id: object.parent_id,
            title: object.title,
            class: object.class,
            account: object.account,
            ..DidlObject::default()
        }),
        (None, None) => what.metadata,
    };
    // A saved playlist is a file on the speakers, which has a form of its own.
    let protocol_info = match what.uri.split(':').next().unwrap_or_default() {
        "file" => "file:*:audio/mpegurl:*".to_owned(),
        scheme => format!("{scheme}:*:*:*"),
    };
    didl::write(&DidlObject {
        parent_id: LIST.to_owned(),
        title: what.title,
        class: didl::FAVORITE_CLASS.to_owned(),
        art_uri: art,
        resource: Some(Resource { protocol_info, uri: what.uri, duration_seconds: None }),
        description: Some(creator.unwrap_or_else(|| kind_name(what.kind).to_owned())),
        resource_metadata: Some(metadata),
        ..DidlObject::default()
    })
}

/// Shown under a favorite's title when nobody made it.
fn kind_name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Playlist => "Sonos playlist",
        ItemKind::Station => "Station",
        ItemKind::Album => "Album",
        ItemKind::Track => "Track",
        _ => "Music",
    }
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
        what.title = "Saved song".to_owned();
    }
    create(c, what).await
}

pub async fn remove_favorite(c: &SonosController, item: ItemId) -> Result<()> {
    let id = item.as_str();
    if !id.starts_with("FV:2/") {
        return Err(Error::ItemNotFound);
    }
    playlists::destroy(c, id).await?;
    remember(c, id, None);
    c.store.update::<Settings>(|settings| {
        settings.favorite_order.retain(|kept| *kept != item);
        Ok(())
    })?;
    wait(c, |listed| listed.iter().all(|object| object.id != id)).await
}

pub async fn set_favorite_order(c: &SonosController, items: Vec<ItemId>) -> Result<()> {
    c.store.update::<Settings>(|settings| {
        settings.favorite_order = items;
        Ok(())
    })?;
    Ok(())
}
