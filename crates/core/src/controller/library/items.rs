//! What the speakers' lists hold, and what an item id points at.
//!
//! An id only ever names something that is already in a list on a speaker, or in the history. It
//! never carries an address, so a made-up id cannot make a speaker play a chosen URL.

use super::{alarms, favorites, history};
use crate::{
    controller::{SonosController, control::art::art_id},
    didl::{self, DidlObject},
    error::{Error, Result},
    household::To,
    soap::Service,
    types::{Item, ItemId, ItemKind, RoomId},
};

/// The most a speaker returns in one answer.
const MAX_PAGE: u32 = 1000;

/// Something a speaker can be told to play.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Playable {
    pub uri: String,
    pub metadata: String,
    pub title: String,
    pub kind: ItemKind,
}

impl Playable {
    /// Streams and inputs are played directly: a queue cannot hold them.
    pub fn is_stream(&self) -> bool {
        const STREAMS: [&str; 9] = [
            "x-rincon-mp3radio:",
            "x-sonosapi-stream:",
            "x-sonosapi-radio:",
            "x-sonosapi-hls:",
            "aac:",
            "hls-radio:",
            "x-rincon-stream:",
            "x-sonos-htastream:",
            "x-sonos-vli:",
        ];
        self.kind == ItemKind::Station || STREAMS.iter().any(|scheme| self.uri.starts_with(scheme))
    }
}

pub(super) struct Page {
    pub objects: Vec<DidlObject>,
    pub total: u32,
    pub update_id: u32,
}

/// Up to `count` children of `id`, from the 0-based `start`, in as many requests as that takes.
///
/// It keeps the update id of the first answer. If the list changes in between, an edit made with that
/// id is refused, as with any list that is out of date.
pub(super) async fn browse(
    c: &SonosController,
    to: To<'_>,
    id: &str,
    start: u32,
    count: u32,
) -> Result<Page> {
    let count = count.max(1);
    let mut page = answer(c, to, id, start, count).await?;
    loop {
        let got = u32::try_from(page.objects.len()).unwrap_or(u32::MAX);
        let next = start.saturating_add(got);
        if got >= count || next >= page.total {
            return Ok(page);
        }
        let more = answer(c, to, id, next, count - got).await?;
        if more.objects.is_empty() {
            return Ok(page);
        }
        page.objects.extend(more.objects);
    }
}

/// One answer of a speaker, which can hold less than was asked for.
async fn answer(c: &SonosController, to: To<'_>, id: &str, start: u32, count: u32) -> Result<Page> {
    let (start, count) = (start.to_string(), count.min(MAX_PAGE).to_string());
    request(c, to, id, "BrowseDirectChildren", &start, &count).await
}

/// Every child of a household list.
pub(super) async fn browse_all(c: &SonosController, id: &str) -> Result<Vec<DidlObject>> {
    Ok(browse(c, To::Any, id, 0, u32::MAX).await?.objects)
}

/// The object with this id among the children of a household list.
pub(super) async fn find(c: &SonosController, list: &str, id: &str) -> Result<DidlObject> {
    browse_all(c, list).await?.into_iter().find(|o| o.id == id).ok_or(Error::ItemNotFound)
}

async fn request(
    c: &SonosController,
    to: To<'_>,
    id: &str,
    flag: &str,
    start: &str,
    count: &str,
) -> Result<Page> {
    let args = [
        ("ObjectID", id),
        ("BrowseFlag", flag),
        ("Filter", "*"),
        ("StartingIndex", start),
        ("RequestedCount", count),
        ("SortCriteria", ""),
    ];
    let answer = c.household.call(to, Service::ContentDirectory, "Browse", &args).await?;
    Ok(Page {
        objects: didl::parse(answer.text("Result")?)?,
        total: answer.number("TotalMatches")?,
        update_id: answer.number("UpdateID")?,
    })
}

pub(super) fn kind_of(class: &str) -> ItemKind {
    let has = |part: &str| class.contains(part);
    match class {
        _ if has("audioBroadcast") => ItemKind::Station,
        _ if has("podcast") => ItemKind::Show,
        _ if has("container.album") => ItemKind::Album,
        _ if has("person.composer") => ItemKind::Composer,
        _ if has("person") => ItemKind::Artist,
        _ if has("genre") => ItemKind::Genre,
        _ if has("playlistContainer") => ItemKind::Playlist,
        _ if class.starts_with("object.container") => ItemKind::Folder,
        _ if has("item.audioItem") => ItemKind::Track,
        _ => ItemKind::Other,
    }
}

/// The service type of Apple Music, whose songs are the streaming tracks confirmed as favorites.
pub(super) const APPLE_MUSIC: u32 = 52231;

/// What a track is, however the speaker reaches it: a speaker can change `x-sonos-http:` to
/// `x-sonosapi-hls-static:`, and the ending and the query with it. For a track of a music service it
/// is the id inside the address. Other addresses stand for themselves.
pub(super) fn song(uri: &str) -> String {
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    if !query.split('&').any(|pair| pair.starts_with("sid=")) && !path.starts_with("song%3a") {
        return uri.to_owned();
    }
    let id = path.split_once(':').map_or(path, |(_, id)| id);
    let endings = [".mp4", ".mp3", ".flac", ".ogg", ".unknown"];
    let id = endings.iter().find_map(|ending| id.strip_suffix(ending)).unwrap_or(id);
    id.replace("%3A", "%3a")
}

/// The id of an Apple Music song inside its address, which is all a favorite of it needs.
pub(super) fn apple_song(uri: &str) -> Option<String> {
    let id = song(uri);
    let apple = didl::account_for(uri) == Some(didl::service_account(APPLE_MUSIC));
    (apple && id.starts_with("song%3a")).then_some(id)
}

/// An object as a list row. The caller decides `playable` and `container` where they differ.
pub(super) fn item(object: &DidlObject, id: String) -> Item {
    Item {
        id: ItemId(id),
        kind: kind_of(&object.class),
        title: object.title.clone(),
        subtitle: object.creator.clone(),
        album: object.album.clone(),
        art: art_id(object.art_uri.as_deref(), uri_of(object)),
        duration_seconds: object.resource.as_ref().and_then(|r| r.duration_seconds),
        playable: !uri_of(object).is_empty(),
        container: false,
        // Albums and radio stations are not confirmed as favorites on real speakers.
        favoritable: is_playlist(&object.id) || apple_song(uri_of(object)).is_some(),
    }
}

/// The id of a row in a list whose entries have no lasting id of their own: the queue (`q`, by
/// room) and saved playlists (`p`, by playlist). The fingerprint notices when the list changed.
pub(super) fn position_id(prefix: &str, list: &str, index: u32, object: &DidlObject) -> String {
    format!("{prefix}:{list}:{index}:{}", fingerprint(&song(uri_of(object))))
}

pub(super) fn uri_of(object: &DidlObject) -> &str {
    object.resource.as_ref().map_or("", |r| r.uri.as_str())
}

/// FNV-1a. It only has to be stable between processes, not secret.
pub(super) fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// A favorite keeps what to send apart from how it is listed.
pub(super) fn favorite(object: &DidlObject) -> (ItemKind, Option<Playable>) {
    let metadata = object.resource_metadata.clone().unwrap_or_default();
    let inner = didl::parse(&metadata).ok().and_then(|objects| objects.into_iter().next());
    let kind = inner.map_or(ItemKind::Other, |inner| kind_of(&inner.class));
    let uri = uri_of(object).to_owned();
    let title = object.title.clone();
    let playable = (!uri.is_empty()).then_some(Playable { uri, metadata, title, kind });
    (kind, playable)
}

/// Makes what a speaker reports about its source fit to send back later: queue entries arrive
/// without the account that plays them. Also returns the description, empty if there is none.
pub(super) fn reported(uri: String, metadata: String) -> (Playable, DidlObject) {
    let parsed = didl::parse(&metadata).ok().and_then(|objects| objects.into_iter().next());
    let Some(mut object) = parsed else {
        let what = Playable { uri, metadata, title: String::new(), kind: ItemKind::Other };
        return (what, DidlObject::default());
    };
    describe(&mut object, &uri);
    let what = Playable {
        metadata: didl::write(&object),
        title: object.title.clone(),
        kind: kind_of(&object.class),
        uri,
    };
    (what, object)
}

/// Prefix of a song's id at a music service, as speakers want it beside the service's account.
const SONG_ID: &str = "10032020";

/// A song from Apple Music by its id inside the service.
pub(super) fn describe_apple_song(object: &mut DidlObject, song: &str) {
    object.id = format!("{SONG_ID}{song}");
    object.parent_id = "-1".to_owned();
    object.account = Some(didl::service_account(APPLE_MUSIC));
}

/// Adds the account to an object that names none, as entries of a queue do. Real speakers refuse an
/// account of a music service (error 814) beside an id that is only a place in a list.
fn describe(object: &mut DidlObject, uri: &str) {
    if object.account.is_some() {
        return;
    }
    let place = object.id.starts_with("Q:") || object.id.starts_with("SQ:") || object.id == "-1";
    if let Some(song) = apple_song(uri) {
        describe_apple_song(object, &song);
    } else {
        let service = didl::account_for(uri);
        // Without any account a speaker finds the right one by the address.
        if !(place && service.is_some() && kind_of(&object.class) == ItemKind::Track) {
            object.account = Some(service.unwrap_or_else(|| didl::NO_ACCOUNT.to_owned()));
        }
    }
}

/// What to send for an ordinary object. `speaker` is needed only for a folder without an address.
fn playable(object: &DidlObject, speaker: Option<&str>) -> Result<Playable> {
    let uri = match (uri_of(object), speaker) {
        ("", Some(speaker)) if object.container => {
            format!("x-rincon-playlist:{speaker}#{}", object.id)
        }
        ("", _) => return Err(Error::ItemNotFound),
        (uri, _) => uri.to_owned(),
    };
    let mut described = object.clone();
    describe(&mut described, &uri);
    Ok(Playable {
        metadata: didl::write(&described),
        title: object.title.clone(),
        kind: kind_of(&object.class),
        uri,
    })
}

/// Turns any `Item.id` back into something to play. `room` is where it is going to play.
pub(super) async fn resolve(
    c: &SonosController,
    id: &ItemId,
    room: Option<&RoomId>,
) -> Result<Playable> {
    let topology = c.household.topology().await?;
    let speaker = match room {
        Some(room) => Some(topology.group_of(room)?.coordinator().id.clone()),
        None => topology.rooms().next().map(|r| r.id.clone()),
    };
    let speaker = speaker.as_ref().map(RoomId::as_str);
    let id = id.as_str();

    if let Some(rest) = id.strip_prefix("q:") {
        let (room, index, print) = split_position(rest)?;
        let room = RoomId::from(room);
        let object = listed(c, To::Coordinator(&room), "Q:0", index, print).await?;
        playable(&object, speaker)
    } else if let Some(rest) = id.strip_prefix("p:") {
        let (playlist, index, print) = split_position(rest)?;
        if !is_playlist(playlist) {
            return Err(Error::ItemNotFound);
        }
        playable(&listed(c, To::Any, playlist, index, print).await?, speaker)
    } else if id.starts_with("h:") {
        history::played_source(c, id)
    } else if let Some(alarm) = id.strip_prefix("a:") {
        alarms::sound_of(c, alarm).await
    } else if id.starts_with("FV:2/") {
        favorite(&favorites::find(c, id).await?)
            .1
            .ok_or_else(|| Error::InvalidInput("This favorite cannot be played from here.".into()))
    } else if is_playlist(id) {
        playable(&find(c, "SQ:", id).await?, speaker)
    } else if id.starts_with("R:0/0/") {
        playable(&find(c, "R:0/0", id).await?, speaker)
    } else if is_library(id) {
        if is_category(id) {
            return Err(Error::InvalidInput("Open it and choose something to play.".into()));
        }
        let page = request(c, To::Any, id, "BrowseMetadata", "0", "1").await?;
        playable(page.objects.first().ok_or(Error::ItemNotFound)?, speaker)
    } else {
        Err(Error::ItemNotFound)
    }
}

/// A saved playlist: `SQ:` and a number.
pub(super) fn is_playlist(id: &str) -> bool {
    id.strip_prefix("SQ:").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Something in the music library (`A:`) or a shared folder (`S:`).
pub(super) fn is_library(id: &str) -> bool {
    id.starts_with("A:") || id.starts_with("S:")
}

/// A whole category such as `A:ALBUM`, which is for opening, not playing.
pub(super) fn is_category(id: &str) -> bool {
    id.strip_prefix("A:").is_some_and(|rest| !rest.contains(['/', ':']))
}

/// `<list>:<index>:<fingerprint>`. The list itself may contain colons.
fn split_position(text: &str) -> Result<(&str, u32, &str)> {
    let mut parts = text.rsplitn(3, ':');
    let (print, index, list) = (parts.next(), parts.next(), parts.next());
    match (list, index.and_then(|i| i.parse().ok()), print) {
        (Some(list), Some(index), Some(print)) => Ok((list, index, print)),
        _ => Err(Error::ItemNotFound),
    }
}

async fn listed(
    c: &SonosController,
    to: To<'_>,
    list: &str,
    index: u32,
    print: &str,
) -> Result<DidlObject> {
    let page = browse(c, to, list, index, 1).await?;
    let found = page.objects.into_iter().next();
    found.filter(|o| fingerprint(&song(uri_of(o))) == print).ok_or(Error::ItemNotFound)
}

/// A name the user typed.
pub(super) fn name(text: &str) -> Result<&str> {
    let text = text.trim();
    match text.chars().count() {
        0 => Err(Error::InvalidInput("Give it a name.".into())),
        1..=128 => Ok(text),
        _ => Err(Error::InvalidInput("Choose a name of up to 128 characters.".into())),
    }
}
