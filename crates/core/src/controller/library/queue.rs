//! The queue, and the transport requests the other modules of this lane share with it.
//!
//! Every edit holds a [`Turn`], names the queue it was planned on, and stops when it meets another
//! one. An addition cannot name one: what it did is read afterwards.

use std::ops::Range;

use tokio::time::{Instant, sleep};

pub(super) use super::order::find as find_place;
use super::{
    history,
    items::{self, Playable},
    order::{self, Mark},
};
use crate::{
    controller::{SonosController, control},
    didl,
    error::{Error, Result},
    household::To,
    soap::{Args, Service, SoapResponse},
    types::{Item, ItemId, ItemKind, ItemPage, PlayMode, QueuePlace, RoomId, SavedQueue},
};

/// How often the list is read to see whether an edit was made whose answer was lost.
const LOOKS: u32 = 20;
/// And for how many seconds, when the speaker does not answer that either.
const LONGEST_LOOK: u64 = 15;

/// The queue's address is named after the speaker that holds it.
pub(super) fn queue_uri(lead: &RoomId) -> String {
    format!("x-rincon-queue:{lead}#0")
}

/// The room leading `room`'s group, read now: what follows changes what it plays, and telling a
/// grouped room to change its source would pull it out of the group.
pub(crate) async fn lead(c: &SonosController, room: &RoomId) -> Result<RoomId> {
    Ok(c.household.refresh().await?.group_of(room)?.coordinator().id.clone())
}

/// The right to edit the queue of `lead`, until it is dropped. Requests go to that very room: when
/// it stops leading, it refuses them, and no other queue is touched.
pub(crate) struct Turn {
    lead: RoomId,
    _turn: super::Turn,
}

/// Ask for it before anything else: what a person pressed last must come last.
pub(crate) async fn turn(c: &SonosController, room: &RoomId) -> Result<Turn> {
    // As far as is known, because asking the speakers could change the order.
    let mut lead = match c.household.topology().await?.group_of(room) {
        Ok(group) => group.coordinator().id.clone(),
        Err(_) => lead(c, room).await?,
    };
    loop {
        let name = format!("queue-{}", items::fingerprint(lead.as_str()));
        let turn = super::turn(c, &name, super::limit(super::LONGEST_TURN)).await?;
        // The groups may have changed since.
        let now = self::lead(c, room).await?;
        if now == lead {
            return Ok(Turn { lead, _turn: turn });
        }
        lead = now;
    }
}

fn unfinished(left: &'static str, cause: Error) -> Error {
    Error::Unfinished { left, cause: Box::new(cause) }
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
}

/// What the transport is set to.
pub(super) async fn media(c: &SonosController, to: To<'_>) -> Result<Media> {
    let answer = transport(c, to, "GetMediaInfo", &[]).await?;
    Ok(Media {
        uri: answer.text("CurrentURI")?.to_owned(),
        metadata: answer.text("CurrentURIMetaData")?.to_owned(),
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
    seek(c, To::Room(lead), "TRACK_NR", &track.to_string()).await
}

pub(super) fn one_based(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX - 1).saturating_add(1)
}

/// What is at the 1-based `track` of the queue, if there is one, and the queue's update id.
pub(super) async fn place_at(
    c: &SonosController,
    lead: &RoomId,
    track: u32,
) -> Result<(Option<QueuePlace>, u32)> {
    let page = items::browse(c, To::Room(lead), "Q:0", track.saturating_sub(2), 3).await?;
    let index = usize::from(track > 1);
    let place = order::note(&songs_of(&page), index).filter(|_| track > 0);
    Ok((place.map(|place| QueuePlace { track, ..place }), page.update_id))
}

/// Notes that the queue is at this 1-based track, to return to later.
pub(super) async fn note_place(c: &SonosController, lead: &RoomId, track: u32) -> Result<()> {
    let (place, _) = place_at(c, lead, track).await?;
    history::set_queue_place(c, lead, place)
}

/// Like [`history::set_queue_place`], when a failure must not stop the music or look like its fault.
fn keep_place(c: &SonosController, lead: &RoomId, place: Option<QueuePlace>) {
    super::or_warn("the place in a queue was not saved", history::set_queue_place(c, lead, place));
}

/// Notes where the queue is, before something else takes over as the source.
pub(crate) async fn remember_place(c: &SonosController, turn: &Turn) -> Result<()> {
    let lead = &turn.lead;
    if from_queue(c, lead).await? {
        let track = position(c, To::Room(lead)).await?.track;
        keep_place(c, lead, place_at(c, lead, track).await?.0);
    }
    Ok(())
}

async fn from_queue(c: &SonosController, lead: &RoomId) -> Result<bool> {
    Ok(media(c, To::Room(lead)).await?.uri == queue_uri(lead))
}

/// Makes the queue the source. True when something else was.
async fn select_queue(c: &SonosController, lead: &RoomId) -> Result<bool> {
    if from_queue(c, lead).await? {
        return Ok(false);
    }
    set_source(c, To::Room(lead), &queue_uri(lead), "").await?;
    Ok(true)
}

/// Makes the group play its queue again, at the song it last played there. It does not start
/// playing.
pub(crate) async fn return_to_queue(c: &SonosController, turn: &Turn) -> Result<()> {
    let lead = &turn.lead;
    if !select_queue(c, lead).await? {
        return Ok(());
    }
    let Some(place) = history::queue_place(c, lead) else { return Ok(()) };
    let (songs, _) = songs(c, lead).await?;
    match find_or_number(&songs, &place) {
        Some(index) => seek_track(c, lead, one_based(index)).await,
        None => Ok(()),
    }
}

/// When the song is gone, what has its number now.
fn find_or_number(songs: &[String], place: &QueuePlace) -> Option<usize> {
    let number = || usize::try_from(place.track).ok()?.checked_sub(1);
    find_place(songs, place).or_else(number).filter(|&index| index < songs.len())
}

fn songs_of(page: &items::Page) -> Vec<String> {
    page.objects.iter().map(|object| items::song(items::uri_of(object))).collect()
}

/// Tells one queue from another: which songs, in which order, how many. A length alone would take
/// somebody else's edit for ours.
fn checksum(songs: &[String]) -> String {
    items::fingerprint(&songs.join("\n"))
}

/// Every entry of the queue by its song, and the list's update id.
pub(super) async fn songs(c: &SonosController, lead: &RoomId) -> Result<(Vec<String>, u32)> {
    let page = items::browse(c, To::Room(lead), "Q:0", 0, u32::MAX).await?;
    Ok((songs_of(&page), page.update_id))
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
    let turn = turn(c, &room).await?;
    let playable = items::resolve(c, &item, Some(&room)).await?;
    play(c, &turn, &playable, mode).await
}

/// Plays, or adds to the queue, something already resolved.
pub(super) async fn play(
    c: &SonosController,
    turn: &Turn,
    what: &Playable,
    mode: PlayMode,
) -> Result<()> {
    if mode == PlayMode::Replace {
        return play_now(c, turn, what, None).await;
    }
    if what.is_stream() {
        let message = "Radio and inputs can only be played now, not added to the queue.";
        return Err(Error::InvalidInput(message.into()));
    }
    let lead = &turn.lead;
    if mode == PlayMode::Next { play_next(c, lead, what).await } else { add(c, lead, what).await }
}

/// Plays it at once, in place of the queue if it is not a stream. With `shuffle`, the queue is
/// shuffled or in order afterwards. Nothing changes when the speaker does not take the music.
pub(super) async fn play_now(
    c: &SonosController,
    turn: &Turn,
    what: &Playable,
    shuffle: Option<bool>,
) -> Result<()> {
    let lead = &turn.lead;
    if what.is_stream() {
        remember_place(c, turn).await?;
        set_source(c, To::Room(lead), &what.uri, &what.metadata).await?;
        return start(c, To::Room(lead)).await;
    }
    replace(c, lead, what, shuffle).await
}

/// Adds to the end, or anywhere in shuffle mode.
async fn add(c: &SonosController, lead: &RoomId, what: &Playable) -> Result<()> {
    let place = if from_queue(c, lead).await? { None } else { history::queue_place(c, lead) };
    let Some(place) = place else {
        let before = length(c, lead).await?;
        return enqueue(c, lead, what, 0, false, before).await.map(drop);
    };
    // The song to return to has another number afterwards, and there may be a new copy of it.
    let (before, _) = songs(c, lead).await?;
    enqueue(c, lead, what, 0, false, count(&before)).await?;
    if let Some(at) = find_place(&before, &place)
        && let Ok((after, _)) = songs(c, lead).await
        && let Some(marks) = order::compare(&before, &after, Some(at), None)
        && let Some(at) = order::current(&marks)
    {
        keep_place(c, lead, order::note(&after, at));
    }
    Ok(())
}

async fn play_next(c: &SonosController, lead: &RoomId, what: &Playable) -> Result<()> {
    const NOT_NEXT: &str = "The music was added to the queue, but it may not all play next.";
    let mut queue = Queue::read(c, lead).await?;
    let playing = from_queue(c, lead).await?;
    let place = if playing {
        queue.position().await?
    } else {
        history::queue_place(c, lead).and_then(|place| find_or_number(&queue.songs, &place))
    };
    let at = place.map_or(1, |place| one_based(place) + 1);
    let added = enqueue(c, lead, what, at, true, count(&queue.songs)).await?;
    let current = queue.gather(added, place, playing).await;
    let current = current.map_err(|cause| unfinished(NOT_NEXT, cause))?;
    // The poller notes the place while the queue plays.
    if !playing {
        keep_place(c, lead, current.and_then(|current| order::note(&queue.songs, current)));
    }
    Ok(())
}

/// The old queue goes in one request, and only after the speaker took the new music.
async fn replace(
    c: &SonosController,
    lead: &RoomId,
    what: &Playable,
    shuffle: Option<bool>,
) -> Result<()> {
    const OLD_STAYS: &str =
        "The new music was added to the queue, but the old songs are still in it.";
    const EMPTY: &str = "The old queue was cleared, but the speaker did not take the new music \
                         again, so the queue is empty.";
    const UNSURE: &str = "The old queue was cleared, but the speaker did not say whether the new \
                          music was added again.";
    let old_stays = |cause| match cause {
        // Nobody knows whether they are.
        Error::Unfinished { .. } => cause,
        _ => unfinished(OLD_STAYS, cause),
    };
    let (before, _) = songs(c, lead).await?;
    let old = count(&before);
    let added = enqueue(c, lead, what, 0, false, old).await?;
    if added == 0 {
        return Err(Error::InvalidInput("There is nothing to play in there.".into()));
    }
    let was_shuffled = shuffle == Some(false) && stop_shuffle(c, lead).await.map_err(old_stays)?;
    let (after, update_id) = songs(c, lead).await.map_err(old_stays)?;
    if count(&after) != old + added || !order::holds(&after, &before) {
        // Somebody else changed the queue meanwhile. It is not ours to clear.
        return Err(old_stays(Error::ListChanged));
    }
    if !was_shuffled && after.starts_with(&before) {
        let rest = &after[before.len()..];
        remove_first(c, lead, update_id, old, rest).await.map_err(old_stays)?;
    } else {
        // The new songs are scattered between the old ones. Taking those out would need a request
        // for each gap, and leave half a queue when one fails.
        clear(c, lead, Some(update_id)).await.map_err(old_stays)?;
        let mut again = enqueue(c, lead, what, 0, false, 0).await;
        if again.as_ref().is_err_and(|error| !matches!(error, Error::Unfinished { .. })) {
            again = enqueue(c, lead, what, 0, false, 0).await;
        }
        again.map_err(|error| match error {
            Error::Unfinished { cause, .. } => unfinished(UNSURE, *cause),
            refused => unfinished(EMPTY, refused),
        })?;
    }
    // The poller notes the new place while the queue plays.
    keep_place(c, lead, None);
    select_queue(c, lead).await?;
    seek_track(c, lead, 1).await?;
    start(c, To::Room(lead)).await?;
    if shuffle == Some(true) {
        control::playback::set_shuffle(c, lead.clone(), true).await?;
    }
    Ok(())
}

/// Turns shuffle off for the queue, making it the source first: only then can a speaker be asked
/// and told. True when it was on.
async fn stop_shuffle(c: &SonosController, lead: &RoomId) -> Result<bool> {
    select_queue(c, lead).await?;
    let settings = transport(c, To::Room(lead), "GetTransportSettings", &[]).await?;
    let on = settings.text("PlayMode")?.starts_with("SHUFFLE");
    if on {
        control::playback::set_shuffle(c, lead.clone(), false).await?;
    }
    Ok(on)
}

/// Removes this many songs from the top, which leaves `rest`.
async fn remove_first(
    c: &SonosController,
    lead: &RoomId,
    update_id: u32,
    count: u32,
    rest: &[String],
) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    settle(c, lead, rest, remove_range(c, lead, update_id, 1, count).await).await.map(drop)
}

/// When the answer to a removal or a move is lost, waits until the queue has the checksum of the
/// `wanted` songs. Then there is no answer, but it is done. Asking again could change another copy
/// of a song.
async fn settle<T>(
    c: &SonosController,
    lead: &RoomId,
    wanted: &[String],
    answer: Result<T>,
) -> Result<Option<T>> {
    let lost = match answer {
        Err(error) if error.unanswered() => error,
        answer => return answer.map(Some),
    };
    let wanted = checksum(wanted);
    let until = Instant::now() + super::limit(LONGEST_LOOK);
    for _ in (0..LOOKS).take_while(|_| Instant::now() < until) {
        if songs(c, lead).await.is_ok_and(|(now, _)| checksum(&now) == wanted) {
            return Ok(None);
        }
        sleep(super::pause()).await;
    }
    Err(unfinished("The speaker did not say whether the queue was changed.", lost))
}

/// Empties the queue. With `update_id`, only while it is still that one.
async fn clear(c: &SonosController, lead: &RoomId, update_id: Option<u32>) -> Result<()> {
    if let Some(update_id) = update_id {
        // Only a removal of a range can name the queue it is meant for.
        let total = unchanged_queue(c, lead, update_id).await?;
        match remove_first(c, lead, update_id, total, &[]).await {
            // That a range can be the whole queue is not confirmed on real speakers.
            Err(Error::Refused { .. }) => drop(unchanged_queue(c, lead, update_id).await?),
            other => return other,
        }
    }
    let cleared = transport(c, To::Room(lead), "RemoveAllTracksFromQueue", &[]).await;
    settle(c, lead, &[], cleared).await.map(drop)
}

fn count(songs: &[String]) -> u32 {
    u32::try_from(songs.len()).unwrap_or(u32::MAX)
}

/// Returns how many tracks were added to the queue, which had `before`. `at` is a 1-based place, or
/// 0 for the end. In shuffle mode the speaker chooses the places itself, and the number it answers
/// with is not one of them.
async fn enqueue(
    c: &SonosController,
    lead: &RoomId,
    what: &Playable,
    at: u32,
    next: bool,
    before: u32,
) -> Result<u32> {
    let at = at.to_string();
    let args = [
        ("EnqueuedURI", what.uri.as_str()),
        ("EnqueuedURIMetaData", what.metadata.as_str()),
        ("DesiredFirstTrackNumberEnqueued", at.as_str()),
        ("EnqueueAsNext", if next { "1" } else { "0" }),
    ];
    add_once(c, To::Room(lead), "Q:0", before, "AddURIToQueue", &args).await
}

/// Sends an addition to `list`, which had `before` songs, and returns how many it added. When the
/// answer is lost, the list tells whether it was made: trying again could add it twice.
pub(super) async fn add_once(
    c: &SonosController,
    to: To<'_>,
    list: &str,
    before: u32,
    action: &str,
    args: Args<'_>,
) -> Result<u32> {
    let lost = match transport(c, to, action, args).await.and_then(|a| a.number("NumTracksAdded")) {
        Err(error) if error.unanswered() => error,
        answer => return answer,
    };
    let mut last = None;
    let until = Instant::now() + super::limit(LONGEST_LOOK);
    for _ in (0..LOOKS).take_while(|_| Instant::now() < until) {
        sleep(super::pause()).await;
        let now = items::browse(c, to, list, 0, 1).await.ok().map(|page| page.total);
        // Twice the same, so that it is not still being filled.
        if let Some(total) = now.filter(|&total| total > before && now == last) {
            return Ok(total - before);
        }
        last = now;
    }
    // Not even an unchanged list is a no: the speaker may only be slow.
    Err(unfinished("The speaker did not say whether the music was added.", lost))
}

/// A queue while songs are moved in it: what it holds, as far as we know.
struct Queue<'a> {
    c: &'a SonosController,
    lead: &'a RoomId,
    songs: Vec<String>,
    /// None after a move, which does not tell the new one.
    update_id: Option<u32>,
}

impl<'a> Queue<'a> {
    async fn read(c: &'a SonosController, lead: &'a RoomId) -> Result<Self> {
        let (songs, update_id) = songs(c, lead).await?;
        Ok(Self { c, lead, songs, update_id: Some(update_id) })
    }

    /// Reads these songs and their neighbours again. Anything else than expected is the work of
    /// somebody else. A move changes nothing outside of what it was checked for.
    async fn check(&mut self, part: Range<usize>) -> Result<u32> {
        let part = part.start.saturating_sub(1)..(part.end + 1).min(self.songs.len());
        let expected = &self.songs[part.clone()];
        let to = To::Room(self.lead);
        let start = count(&self.songs[..part.start]);
        let page = items::browse(self.c, to, "Q:0", start, count(expected)).await?;
        let same = page.total == count(&self.songs)
            && self.update_id.is_none_or(|id| id == page.update_id)
            && songs_of(&page) == expected;
        if !same {
            return Err(Error::ListChanged);
        }
        self.update_id = Some(page.update_id);
        Ok(page.update_id)
    }

    /// Where the speaker is in it, 0-based.
    async fn position(&mut self) -> Result<Option<usize>> {
        let now = position(self.c, To::Room(self.lead)).await?;
        if !from_queue(self.c, self.lead).await? {
            // Somebody chose something else. Then this is not a place in the queue.
            return Err(Error::ListChanged);
        }
        let Some(index) = usize::try_from(now.track).ok().and_then(|track| track.checked_sub(1))
        else {
            return Ok(None);
        };
        match self.songs.get(index) {
            Some(song) if *song == items::song(&now.uri) => {}
            // Not every address is the same in both answers, so the queue itself decides.
            Some(_) => drop(self.check(index..index + 1).await?),
            None if self.songs.is_empty() => return Ok(None),
            None => return Err(Error::ListChanged),
        }
        Ok(Some(index))
    }

    async fn shift(&mut self, from: Range<usize>, before: usize) -> Result<()> {
        let update_id = match self.update_id {
            Some(update_id) => update_id,
            None => self.check(from.start.min(before)..from.end.max(before)).await?,
        };
        let length = count(&self.songs[from.clone()]);
        let (start, to) = (one_based(from.start), one_based(before));
        reorder(self.c, self.lead, start, length, to, update_id).await?;
        order::shift(&mut self.songs, from, before);
        self.update_id = None;
        Ok(())
    }

    /// Finds the songs that were just added, and moves them behind the one the queue is at, or to
    /// the top when it is at none. `place` is where it was before. Returns where it is then.
    async fn gather(
        &mut self,
        added: u32,
        place: Option<usize>,
        playing: bool,
    ) -> Result<Option<usize>> {
        let before = std::mem::replace(self, Self::read(self.c, self.lead).await?).songs;
        if count(&self.songs) != count(&before) + added {
            return Err(Error::ListChanged);
        }
        let now = if playing { self.position().await? } else { None };
        let mut marks =
            order::compare(&before, &self.songs, place, now).ok_or(Error::ListChanged)?;
        loop {
            while let Some((from, to)) = order::next_move(&marks) {
                self.shift(from.clone(), to).await?;
                order::shift(&mut marks, from, to);
            }
            let current = order::current(&marks);
            if !playing {
                return Ok(current);
            }
            let now = self.position().await?;
            let Some(new) = now.filter(|_| now != current) else { return Ok(now) };
            // The song ended meanwhile. What has played since then stays where it is.
            if let Some(current) = current {
                marks[current] = Mark::Old;
            }
            marks[new] = Mark::Current;
            for played in marks[..new].iter_mut().rev().take_while(|mark| **mark == Mark::New) {
                *played = Mark::Old;
            }
        }
    }
}

pub async fn play_queue_position(
    c: &SonosController,
    room: RoomId,
    index: u32,
    update_id: Option<u32>,
) -> Result<()> {
    let Turn { lead, _turn } = turn(c, &room).await?;
    let track = index.checked_add(1).ok_or(Error::ItemNotFound)?;
    let (place, now) = place_at(c, &lead, track).await?;
    if update_id.is_some_and(|update_id| update_id != now) {
        return Err(Error::ListChanged);
    }
    if place.is_none() {
        return Err(Error::ItemNotFound);
    }
    select_queue(c, &lead).await?;
    seek_track(c, &lead, track).await?;
    start(c, To::Room(&lead)).await?;
    keep_place(c, &lead, place);
    Ok(())
}

async fn length(c: &SonosController, lead: &RoomId) -> Result<u32> {
    Ok(items::browse(c, To::Room(lead), "Q:0", 0, 1).await?.total)
}

/// The queue's songs, when it is still the one the caller read.
async fn unchanged_songs(
    c: &SonosController,
    lead: &RoomId,
    update_id: u32,
) -> Result<Vec<String>> {
    let (songs, now) = songs(c, lead).await?;
    if now == update_id { Ok(songs) } else { Err(Error::ListChanged) }
}

/// The queue's length, when it is still the one the caller read.
async fn unchanged_queue(c: &SonosController, lead: &RoomId, update_id: u32) -> Result<u32> {
    let page = items::browse(c, To::Room(lead), "Q:0", 0, 1).await?;
    if page.update_id == update_id { Ok(page.total) } else { Err(Error::ListChanged) }
}

/// Removes `count` tracks from the 1-based `start`, if the queue is still the one with this update
/// id. Returns the new one.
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
    let answer = transport(c, To::Room(lead), "RemoveTrackRangeFromQueue", &args).await?;
    answer.number("NewUpdateID")
}

pub async fn remove_from_queue(
    c: &SonosController,
    room: RoomId,
    mut indexes: Vec<u32>,
    update_id: u32,
) -> Result<()> {
    const PART: &str = "Only some of the songs were removed.";
    let Turn { lead, _turn } = turn(c, &room).await?;
    let mut rest = unchanged_songs(c, &lead, update_id).await?;
    let total = count(&rest);
    indexes.sort_unstable();
    indexes.dedup();
    if indexes.last().is_some_and(|&last| last >= total) {
        return Err(Error::InvalidInput("That track is not in the queue.".into()));
    }
    // Neighbours go in one request. From the end, so that earlier places do not move.
    let mut now = Some(update_id);
    for run in indexes.chunk_by(|a, b| a + 1 == *b).rev() {
        // Without an answer to the last removal, nobody knows which queue this one is.
        let named = now.ok_or_else(|| unfinished(PART, Error::Unreachable))?;
        let removed = remove_range(c, &lead, named, run[0] + 1, run.len() as u32).await;
        let first = count(&rest) == total;
        rest.drain(run[0] as usize..run[0] as usize + run.len());
        now = settle(c, &lead, &rest, removed).await.map_err(|error| match error {
            Error::Unfinished { .. } => error,
            _ if first => error,
            _ => unfinished(PART, error),
        })?;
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
    let Turn { lead, _turn } = turn(c, &room).await?;
    let mut songs = unchanged_songs(c, &lead, update_id).await?;
    let total = self::count(&songs);
    let end = start.checked_add(count).filter(|&end| count > 0 && end <= total);
    let Some(end) = end.filter(|_| insert_before <= total) else {
        return Err(Error::InvalidInput("Those tracks cannot be moved there.".into()));
    };
    if (start..=end).contains(&insert_before) {
        return Ok(());
    }
    let moved = reorder(c, &lead, start + 1, count, insert_before + 1, update_id).await;
    order::shift(&mut songs, start as usize..end as usize, insert_before as usize);
    settle(c, &lead, &songs, moved).await.map(drop)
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
    transport(c, To::Room(lead), "ReorderTracksInQueue", &args).await.map(drop)
}

pub async fn clear_queue(c: &SonosController, room: RoomId, update_id: Option<u32>) -> Result<()> {
    let Turn { lead, _turn } = turn(c, &room).await?;
    clear(c, &lead, update_id).await?;
    keep_place(c, &lead, None);
    Ok(())
}

pub async fn save_queue_as_playlist(
    c: &SonosController,
    room: RoomId,
    title: String,
) -> Result<SavedQueue> {
    let title = items::name(&title)?;
    let Turn { lead, _turn } = turn(c, &room).await?;
    let to = To::Room(&lead);
    let before = length(c, &lead).await?;
    if before == 0 {
        return Err(Error::InvalidInput("The queue is empty.".into()));
    }
    let args = [("Title", title), ("ObjectID", "")];
    let answer = transport(c, to, "SaveQueue", &args).await?;
    let id = answer.text("AssignedObjectID")?;
    // The playlist is made by now: failing to count must not look like failing to save.
    let saved = items::browse(c, to, id, 0, 1).await.ok().map(|page| page.total);
    // Counted now, because another app may have added a song that the playlist does not have.
    let queued = length(c, &lead).await.unwrap_or(before);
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
