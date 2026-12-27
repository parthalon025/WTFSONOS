//! The queue, and the transport requests the other modules of this lane share with it.

use std::collections::HashMap;

use super::{
    history,
    items::{self, Playable},
};
use crate::{
    controller::{SonosController, control},
    didl,
    error::{Error, Result},
    household::To,
    soap::{Service, SoapResponse},
    types::{Item, ItemId, ItemKind, ItemPage, PlayMode, RoomId, SavedQueue},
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

/// Turns shuffle off for the group's queue, making the queue the source first: only then can a
/// speaker be told. Another source loses nothing, the queue is about to be replaced and played.
pub(super) async fn unshuffle(c: &SonosController, room: &RoomId) -> Result<()> {
    let lead = lead(c, room).await?;
    if length(c, &lead).await? > 0 {
        select_queue(c, &lead).await?;
        control::playback::set_shuffle(c, lead, false).await?;
    }
    Ok(())
}

/// Every entry of the queue by its song, and the list's update id.
async fn songs(c: &SonosController, lead: &RoomId) -> Result<(Vec<String>, u32)> {
    let page = items::browse(c, To::Coordinator(lead), "Q:0", 0, u32::MAX).await?;
    let songs = page.objects.iter().map(|o| items::song(items::uri_of(o))).collect();
    Ok((songs, page.update_id))
}

/// Where the song with this address is in the queue now, 1-based, nearest to `near`.
pub(super) async fn place_of(
    c: &SonosController,
    lead: &RoomId,
    uri: &str,
    near: u32,
) -> Result<Option<u32>> {
    let (queue, _) = songs(c, lead).await?;
    let song = items::song(uri);
    let found = (1..).zip(&queue).filter(|(_, each)| **each == song).map(|(place, _)| place);
    Ok(found.min_by_key(|place: &u32| place.abs_diff(near)))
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
        PlayMode::Add => add(c, &lead, what).await,
        PlayMode::Next => play_next(c, &lead, what).await,
        PlayMode::Replace => replace(c, &lead, what).await,
    }
}

async fn from_queue(c: &SonosController, lead: &RoomId) -> Result<bool> {
    Ok(media(c, To::Coordinator(lead)).await?.uri == queue_uri(lead))
}

/// Adds to the end. While something else is the source, the place to return to is a number, which
/// an addition in shuffle mode can move to another song.
async fn add(c: &SonosController, lead: &RoomId, what: &Playable) -> Result<()> {
    if history::queue_place(c, lead)?.is_none() || from_queue(c, lead).await? {
        return enqueue(c, lead, what, 0, false).await.map(drop);
    }
    let added = add_and_find(c, lead, what, 0, false).await?;
    match added.found.and_then(|found| found.current) {
        Some(current) => history::set_queue_place(c, lead, Some(one_based(current))),
        None => Ok(()),
    }
}

async fn play_next(c: &SonosController, lead: &RoomId, what: &Playable) -> Result<()> {
    let place = queue_place(c, lead).await?;
    // Another app may have shortened the queue since the place was remembered.
    let at = match place {
        Some(track) => track.min(length(c, lead).await?) + 1,
        None => 0,
    };
    let added = add_and_find(c, lead, what, at, true).await?;
    let found = added.found.ok_or(Error::QueueMoved)?;
    let current = move_after(c, lead, found).await?;
    match current {
        // The poller notes the place while the queue plays.
        Some(current) if !from_queue(c, lead).await? => {
            history::set_queue_place(c, lead, Some(one_based(current)))
        }
        _ => Ok(()),
    }
}

/// Adds before removing, so that a refused item leaves the queue as it was. What is removed is what
/// was there before, wherever the new music went.
async fn replace(c: &SonosController, lead: &RoomId, what: &Playable) -> Result<()> {
    let added = add_and_find(c, lead, what, 0, false).await?;
    if added.count == 0 {
        return Err(Error::InvalidInput("There is nothing to play in there.".into()));
    }
    let found = added.found.ok_or(Error::QueueMoved)?;
    // Neighbours go in one request. From the end, so that earlier places do not move.
    let mut update_id = found.update_id;
    let mut end = found.new.len();
    for run in found.new.chunk_by(|a, b| a == b).rev() {
        let start = end - run.len();
        if !run[0] {
            let count = u32::try_from(run.len()).unwrap_or(u32::MAX);
            update_id = remove_range(c, lead, update_id, one_based(start), count).await?;
        }
        end = start;
    }
    select_queue(c, lead).await?;
    seek_track(c, lead, 1).await?;
    start(c, To::Coordinator(lead)).await?;
    history::set_queue_place(c, lead, Some(1))
}

fn one_based(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX - 1).saturating_add(1)
}

struct Added {
    count: u32,
    /// None when the queue is not what it was plus this: something else changed it meanwhile.
    found: Option<Found>,
}

/// The queue after an addition.
struct Found {
    /// True for each entry that was added.
    new: Vec<bool>,
    update_id: u32,
    /// Where the track the queue is at has got to, 0-based.
    current: Option<usize>,
}

/// Adds, then reads the queue again to see where the speaker put it. In shuffle mode that is
/// anywhere, and the number the speaker answers with is not that place.
async fn add_and_find(
    c: &SonosController,
    lead: &RoomId,
    what: &Playable,
    at: u32,
    next: bool,
) -> Result<Added> {
    let to = To::Coordinator(lead);
    let (before, _) = songs(c, lead).await?;
    let playing = from_queue(c, lead).await?;
    let place =
        if playing { Some(position(c, to).await?.track) } else { history::queue_place(c, lead)? };
    let place = place.and_then(|p| usize::try_from(p).ok()?.min(before.len()).checked_sub(1));

    let count = enqueue(c, lead, what, at, next).await?;
    let (after, update_id) = songs(c, lead).await?;
    // The speaker moves its own number along with the track.
    let reported = match place {
        Some(place) if playing => usize::try_from(position(c, to).await?.track)
            .ok()
            .and_then(|track| track.checked_sub(1))
            .filter(|&track| after.get(track) == before.get(place)),
        _ => None,
    };
    let asked = usize::try_from(at).ok().and_then(|at| at.checked_sub(1)).unwrap_or(before.len());
    let added = usize::try_from(count).unwrap_or(usize::MAX);
    let found = new_entries(&before, &after, asked, added, reported).map(|new| {
        let old = || new.iter().enumerate().filter(|(_, new)| !**new).map(|(i, _)| i);
        let current = reported.filter(|&i| !new[i]).or_else(|| old().nth(place?));
        Found { new, update_id, current }
    });
    Ok(Added { count, found })
}

/// Which entries of `after` were not in `before`, when `added` of them are and nothing else
/// changed. `asked` is where they were to go, `keep` an entry known to be an old one.
fn new_entries(
    before: &[String],
    after: &[String],
    asked: usize,
    added: usize,
    keep: Option<usize>,
) -> Option<Vec<bool>> {
    if before.len().checked_add(added) != Some(after.len()) {
        return None;
    }
    // Where they were to go is the usual case, and tells two copies of a song apart.
    if asked <= before.len()
        && after[..asked] == before[..asked]
        && after[asked + added..] == before[asked..]
    {
        return Some((0..after.len()).map(|i| (asked..asked + added).contains(&i)).collect());
    }
    let mut left: HashMap<&str, usize> = HashMap::new();
    for song in before {
        *left.entry(song).or_default() += 1;
    }
    let mut new = vec![true; after.len()];
    for i in keep.into_iter().chain(0..after.len()) {
        if new[i]
            && let Some(count) = left.get_mut(after[i].as_str()).filter(|count| **count > 0)
        {
            *count -= 1;
            new[i] = false;
        }
    }
    left.values().all(|&count| count == 0).then_some(new)
}

/// Moves what was added to follow the current track, or to the top when the queue is at none.
/// Returns where the current track is then.
async fn move_after(c: &SonosController, lead: &RoomId, found: Found) -> Result<Option<usize>> {
    #[derive(Clone, Copy, PartialEq)]
    enum Entry {
        Waiting,
        Current,
        Other,
    }
    let mut queue: Vec<Entry> =
        found.new.iter().map(|&new| if new { Entry::Waiting } else { Entry::Other }).collect();
    if let Some(current) = found.current {
        queue[current] = Entry::Current;
    }
    let mut update_id = found.update_id;
    let mut placed = 0;
    while let Some(from) = queue.iter().position(|&e| e == Entry::Waiting) {
        let count = queue[from..].iter().take_while(|&&e| e == Entry::Waiting).count();
        let current = queue.iter().position(|&e| e == Entry::Current);
        let target = current.map_or(0, |current| current + 1) + placed;
        let at = if from < target { target - count } else { target };
        if from != target && from != at {
            let length = u32::try_from(count).unwrap_or(u32::MAX);
            reorder(c, lead, one_based(from), length, one_based(target), update_id).await?;
            // The list has a new id now. A move removes nothing, so the rest need none.
            update_id = 0;
        }
        queue.drain(from..from + count);
        queue.splice(at..at, std::iter::repeat_n(Entry::Other, count));
        placed += count;
    }
    Ok(queue.iter().position(|&e| e == Entry::Current))
}

/// Returns how many tracks were added. `at` is a 1-based place, or 0 for the end. In shuffle mode
/// the speaker chooses the places itself.
async fn enqueue(
    c: &SonosController,
    lead: &RoomId,
    what: &Playable,
    at: u32,
    next: bool,
) -> Result<u32> {
    let at = at.to_string();
    let args = [
        ("EnqueuedURI", what.uri.as_str()),
        ("EnqueuedURIMetaData", what.metadata.as_str()),
        ("DesiredFirstTrackNumberEnqueued", at.as_str()),
        ("EnqueueAsNext", if next { "1" } else { "0" }),
    ];
    let answer = transport(c, To::Coordinator(lead), "AddURIToQueue", &args).await?;
    answer.number("NumTracksAdded")
}

pub async fn play_queue_position(
    c: &SonosController,
    room: RoomId,
    index: u32,
    update_id: Option<u32>,
) -> Result<()> {
    let lead = lead(c, &room).await?;
    let length = match update_id {
        Some(update_id) => unchanged_queue(c, &lead, update_id).await?,
        None => length(c, &lead).await?,
    };
    if index >= length {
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
    reorder(c, &lead, start + 1, count, insert_before + 1, update_id).await
}

/// Moves `count` tracks from the 1-based `start` to before the 1-based `before`.
async fn reorder(
    c: &SonosController,
    lead: &RoomId,
    start: u32,
    count: u32,
    before: u32,
    update_id: u32,
) -> Result<()> {
    let (start, count) = (start.to_string(), count.to_string());
    let (before, update_id) = (before.to_string(), update_id.to_string());
    let args = [
        ("StartingIndex", start.as_str()),
        ("NumberOfTracks", count.as_str()),
        ("InsertBefore", before.as_str()),
        ("UpdateID", update_id.as_str()),
    ];
    transport(c, To::Coordinator(lead), "ReorderTracksInQueue", &args).await.map(drop)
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
) -> Result<SavedQueue> {
    let title = items::name(&title)?;
    let lead = lead(c, &room).await?;
    let queued = length(c, &lead).await?;
    if queued == 0 {
        return Err(Error::InvalidInput("The queue is empty.".into()));
    }
    let args = [("Title", title), ("ObjectID", "")];
    let answer = transport(c, To::Coordinator(&lead), "SaveQueue", &args).await?;
    let id = answer.text("AssignedObjectID")?;
    // The playlist is made by now: failing to count it must not look like failing to save it.
    let saved = items::browse(c, To::Coordinator(&lead), id, 0, 1).await.ok().map(|p| p.total);
    Ok(SavedQueue { playlist: new_playlist(id, title), queued, saved })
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
        favoritable: true,
    }
}

#[cfg(test)]
mod tests {
    use super::new_entries;

    fn songs(text: &str) -> Vec<String> {
        text.chars().map(String::from).collect()
    }

    #[test]
    fn what_was_added_is_told_from_what_was_there() {
        let found = |before, after, asked, keep| {
            let new = new_entries(&songs(before), &songs(after), asked, 1, keep)?;
            Some(new.iter().map(|&new| if new { '+' } else { '.' }).collect::<String>())
        };
        // Where it was asked to go, even next to a copy of itself.
        assert_eq!(found("abc", "abbc", 2, None).as_deref(), Some("..+."));
        // Anywhere else, as in shuffle mode.
        assert_eq!(found("abc", "xabc", 3, None).as_deref(), Some("+..."));
        // The current track is an old one.
        assert_eq!(found("abc", "cabc", 3, Some(3)).as_deref(), Some("+..."));
        // Something else changed the queue meanwhile.
        assert_eq!(found("abc", "abdx", 3, None), None);
        assert_eq!(found("abc", "abc", 3, None), None);
    }
}
