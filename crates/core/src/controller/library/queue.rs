//! The queue, and the transport requests the other modules of this lane share with it.

use super::{
    history,
    items::{self, Playable},
};
use crate::{
    controller::SonosController,
    didl,
    error::{Error, Result},
    household::To,
    soap::{Service, SoapResponse},
    types::{Item, ItemId, ItemKind, ItemPage, PlayMode, RoomId},
};

/// The queue's address is named after the speaker that holds it.
pub(super) fn queue_uri(lead: &RoomId) -> String {
    format!("x-rincon-queue:{lead}#0")
}

/// The room leading `room`'s group, read now: what follows changes what it plays, and telling a
/// grouped room to change its source would pull it out of the group.
pub(crate) async fn lead(c: &SonosController, room: &RoomId) -> Result<RoomId> {
    Ok(c.household.refresh().await?.group_of(room)?.coordinator().id.clone())
}

async fn transport(
    c: &SonosController,
    to: To<'_>,
    action: &str,
    args: &[(&str, &str)],
) -> Result<SoapResponse> {
    c.household.call(to, Service::AvTransport, action, args).await
}

pub(super) struct Media {
    pub uri: String,
    pub metadata: String,
    /// Tracks in the queue, when the queue is the source.
    pub tracks: u32,
}

/// What the transport is set to.
pub(super) async fn media(c: &SonosController, to: To<'_>) -> Result<Media> {
    let answer = transport(c, to, "GetMediaInfo", &[]).await?;
    Ok(Media {
        uri: answer.text("CurrentURI")?.to_owned(),
        metadata: answer.text("CurrentURIMetaData")?.to_owned(),
        tracks: answer.number("NrTracks")?,
    })
}

pub(super) struct Position {
    /// 1-based.
    pub track: u32,
    pub uri: String,
    pub metadata: String,
    pub seconds: Option<u32>,
}

/// Where in the source the transport is.
pub(super) async fn position(c: &SonosController, to: To<'_>) -> Result<Position> {
    let answer = transport(c, to, "GetPositionInfo", &[]).await?;
    Ok(Position {
        track: answer.number("Track")?,
        uri: answer.text("TrackURI")?.to_owned(),
        metadata: answer.text("TrackMetaData")?.to_owned(),
        seconds: didl::parse_time(answer.text("RelTime")?),
    })
}

pub(super) async fn set_source(
    c: &SonosController,
    to: To<'_>,
    uri: &str,
    metadata: &str,
) -> Result<()> {
    let args = [("CurrentURI", uri), ("CurrentURIMetaData", metadata)];
    transport(c, to, "SetAVTransportURI", &args).await.map(drop)
}

pub(super) async fn start(c: &SonosController, to: To<'_>) -> Result<()> {
    transport(c, to, "Play", &[("Speed", "1")]).await.map(drop)
}

pub(super) async fn seek(c: &SonosController, to: To<'_>, unit: &str, target: &str) -> Result<()> {
    transport(c, to, "Seek", &[("Unit", unit), ("Target", target)]).await.map(drop)
}

async fn seek_track(c: &SonosController, lead: &RoomId, track: u32) -> Result<()> {
    seek(c, To::Coordinator(lead), "TRACK_NR", &track.to_string()).await
}

/// Notes where the queue is, before something else takes over as the source.
pub(crate) async fn remember_place(c: &SonosController, lead: &RoomId) -> Result<()> {
    let to = To::Coordinator(lead);
    if media(c, to).await?.uri == queue_uri(lead) {
        let track = position(c, to).await?.track;
        history::set_queue_place(c, lead, Some(track))?;
    }
    Ok(())
}

/// Makes the queue the source. True when something else was.
async fn select_queue(c: &SonosController, lead: &RoomId) -> Result<bool> {
    let to = To::Coordinator(lead);
    let uri = queue_uri(lead);
    if media(c, to).await?.uri == uri {
        return Ok(false);
    }
    set_source(c, to, &uri, "").await?;
    Ok(true)
}

/// The 1-based queue track playing now, or the one last played before TV or radio took over.
async fn queue_place(c: &SonosController, lead: &RoomId) -> Result<Option<u32>> {
    if media(c, To::Coordinator(lead)).await?.uri == queue_uri(lead) {
        Ok(Some(position(c, To::Coordinator(lead)).await?.track))
    } else {
        history::queue_place(c, lead)
    }
}

/// Makes the group play its queue again, at the track it last played there. It does not start
/// playing.
pub(crate) async fn return_to_queue(c: &SonosController, room: RoomId) -> Result<()> {
    let lead = lead(c, &room).await?;
    if !select_queue(c, &lead).await? {
        return Ok(());
    }
    let tracks = media(c, To::Coordinator(&lead)).await?.tracks;
    match history::queue_place(c, &lead)? {
        Some(track) if (1..=tracks).contains(&track) => seek_track(c, &lead, track).await,
        _ => Ok(()),
    }
}

pub async fn get_queue(
    c: &SonosController,
    room: RoomId,
    offset: u32,
    limit: u32,
) -> Result<ItemPage> {
    // A grouped room answers with a queue of its own rather than an error, so ask who leads.
    let lead = lead(c, &room).await?;
    let page = items::browse(c, To::Coordinator(&lead), "Q:0", offset, limit).await?;
    let items = (offset..)
        .zip(&page.objects)
        .map(|(index, object)| {
            items::item(object, items::position_id("q", lead.as_str(), index, object))
        })
        .collect();
    Ok(ItemPage { items, offset, total: page.total, update_id: page.update_id })
}

pub async fn play_item(
    c: &SonosController,
    room: RoomId,
    item: ItemId,
    mode: PlayMode,
) -> Result<()> {
    let playable = items::resolve(c, &item, Some(&room)).await?;
    play(c, &room, &playable, mode).await
}

/// Plays, or adds to the queue, something already resolved.
pub(super) async fn play(
    c: &SonosController,
    room: &RoomId,
    what: &Playable,
    mode: PlayMode,
) -> Result<()> {
    let lead = lead(c, room).await?;
    let to = To::Coordinator(&lead);
    if what.is_stream() {
        if mode != PlayMode::Replace {
            let message = "Radio and inputs can only be played now, not added to the queue.";
            return Err(Error::InvalidInput(message.into()));
        }
        remember_place(c, &lead).await?;
        set_source(c, to, &what.uri, &what.metadata).await?;
        return start(c, to).await;
    }
    match mode {
        PlayMode::Add => enqueue(c, &lead, what, 0, false).await.map(drop),
        PlayMode::Next => {
            let place = queue_place(c, &lead).await?;
            // Another app may have shortened the queue since the place was remembered.
            let length = length(c, &lead).await?;
            let after = place.map_or(0, |track| track.min(length) + 1);
            enqueue(c, &lead, what, after, true).await.map(drop)
        }
        PlayMode::Replace => replace(c, &lead, what).await,
    }
}

/// Adds before removing, so that a refused item leaves the queue as it was.
async fn replace(c: &SonosController, lead: &RoomId, what: &Playable) -> Result<()> {
    let (first, added) = enqueue(c, lead, what, 0, false).await?;
    if added == 0 {
        return Err(Error::InvalidInput("There is nothing to play in there.".into()));
    }
    if first > 1 {
        remove_range(c, lead, 0, 1, first - 1).await?;
    }
    select_queue(c, lead).await?;
    seek_track(c, lead, 1).await?;
    start(c, To::Coordinator(lead)).await?;
    history::set_queue_place(c, lead, Some(1))
}

/// Returns the 1-based place of the first track added, and how many were added. `at` is a 1-based
/// place, or 0 for the end.
async fn enqueue(
    c: &SonosController,
    lead: &RoomId,
    what: &Playable,
    at: u32,
    next: bool,
) -> Result<(u32, u32)> {
    let at = at.to_string();
    let args = [
        ("EnqueuedURI", what.uri.as_str()),
        ("EnqueuedURIMetaData", what.metadata.as_str()),
        ("DesiredFirstTrackNumberEnqueued", at.as_str()),
        ("EnqueueAsNext", if next { "1" } else { "0" }),
    ];
    let answer = transport(c, To::Coordinator(lead), "AddURIToQueue", &args).await?;
    Ok((answer.number("FirstTrackNumberEnqueued")?, answer.number("NumTracksAdded")?))
}

pub async fn play_queue_position(c: &SonosController, room: RoomId, index: u32) -> Result<()> {
    let lead = lead(c, &room).await?;
    if index >= length(c, &lead).await? {
        return Err(Error::ItemNotFound);
    }
    select_queue(c, &lead).await?;
    seek_track(c, &lead, index + 1).await?;
    start(c, To::Coordinator(&lead)).await?;
    history::set_queue_place(c, &lead, Some(index + 1))
}

async fn length(c: &SonosController, lead: &RoomId) -> Result<u32> {
    Ok(items::browse(c, To::Coordinator(lead), "Q:0", 0, 1).await?.total)
}

/// The queue's length, when it is still the one the caller read.
async fn unchanged_queue(c: &SonosController, lead: &RoomId, update_id: u32) -> Result<u32> {
    let page = items::browse(c, To::Coordinator(lead), "Q:0", 0, 1).await?;
    if page.update_id == update_id { Ok(page.total) } else { Err(Error::ListChanged) }
}

/// Removes `count` tracks from the 1-based `start`. Returns the queue's new update id, or 0, which
/// means "whatever it is now".
async fn remove_range(
    c: &SonosController,
    lead: &RoomId,
    update_id: u32,
    start: u32,
    count: u32,
) -> Result<u32> {
    let (update_id, start, count) = (update_id.to_string(), start.to_string(), count.to_string());
    let args = [
        ("UpdateID", update_id.as_str()),
        ("StartingIndex", start.as_str()),
        ("NumberOfTracks", count.as_str()),
    ];
    let answer = transport(c, To::Coordinator(lead), "RemoveTrackRangeFromQueue", &args).await?;
    Ok(answer.number("NewUpdateID").unwrap_or(0))
}

pub async fn remove_from_queue(
    c: &SonosController,
    room: RoomId,
    mut indexes: Vec<u32>,
    update_id: u32,
) -> Result<()> {
    let lead = lead(c, &room).await?;
    let total = unchanged_queue(c, &lead, update_id).await?;
    indexes.sort_unstable();
    indexes.dedup();
    if indexes.last().is_some_and(|&last| last >= total) {
        return Err(Error::InvalidInput("That track is not in the queue.".into()));
    }
    // Neighbours go in one request. From the end, so that earlier places do not move.
    let mut update_id = update_id;
    for run in indexes.chunk_by(|a, b| a + 1 == *b).rev() {
        let count = u32::try_from(run.len()).unwrap_or(total);
        update_id = remove_range(c, &lead, update_id, run[0] + 1, count).await?;
    }
    Ok(())
}

pub async fn move_in_queue(
    c: &SonosController,
    room: RoomId,
    start: u32,
    count: u32,
    insert_before: u32,
    update_id: u32,
) -> Result<()> {
    let lead = lead(c, &room).await?;
    let total = unchanged_queue(c, &lead, update_id).await?;
    let end = start.checked_add(count).filter(|&end| count > 0 && end <= total);
    let Some(end) = end.filter(|_| insert_before <= total) else {
        return Err(Error::InvalidInput("Those tracks cannot be moved there.".into()));
    };
    if (start..=end).contains(&insert_before) {
        return Ok(());
    }
    let (start, count) = ((start + 1).to_string(), count.to_string());
    let (before, update_id) = ((insert_before + 1).to_string(), update_id.to_string());
    let args = [
        ("StartingIndex", start.as_str()),
        ("NumberOfTracks", count.as_str()),
        ("InsertBefore", before.as_str()),
        ("UpdateID", update_id.as_str()),
    ];
    transport(c, To::Coordinator(&lead), "ReorderTracksInQueue", &args).await.map(drop)
}

pub async fn clear_queue(c: &SonosController, room: RoomId) -> Result<()> {
    let lead = lead(c, &room).await?;
    transport(c, To::Coordinator(&lead), "RemoveAllTracksFromQueue", &[]).await?;
    history::set_queue_place(c, &lead, None)
}

pub async fn save_queue_as_playlist(
    c: &SonosController,
    room: RoomId,
    title: String,
) -> Result<Item> {
    let title = items::name(&title)?;
    let lead = lead(c, &room).await?;
    if length(c, &lead).await? == 0 {
        return Err(Error::InvalidInput("The queue is empty.".into()));
    }
    let args = [("Title", title), ("ObjectID", "")];
    let answer = transport(c, To::Coordinator(&lead), "SaveQueue", &args).await?;
    Ok(new_playlist(answer.text("AssignedObjectID")?, title))
}

pub(super) fn new_playlist(id: &str, title: &str) -> Item {
    Item {
        id: ItemId::from(id),
        kind: ItemKind::Playlist,
        title: title.to_owned(),
        subtitle: None,
        album: None,
        art: None,
        duration_seconds: None,
        playable: true,
        container: true,
    }
}
