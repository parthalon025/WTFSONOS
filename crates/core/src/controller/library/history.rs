//! What was played and searched for, and where each queue was. Kept only on this PC.

use std::time::{SystemTime, UNIX_EPOCH};

use super::{
    items::{self, Playable},
    queue,
};
use crate::{
    controller::{SonosController, control::art::playing_art_id},
    error::{Error, Result},
    household::To,
    store::{History, PlayedSource},
    types::{
        HistoryEntry, Item, ItemId, ItemKind, Playback, PlaybackState, QueuePlace, RoomId, Source,
        System,
    },
};

const MAX_PLAYED: usize = 100;
const MAX_SEARCHES: usize = 20;

pub async fn list_recently_played(c: &SonosController) -> Result<Vec<HistoryEntry>> {
    Ok(c.store.read::<History>()?.played)
}

pub async fn list_recent_searches(c: &SonosController) -> Result<Vec<String>> {
    Ok(c.store.read::<History>()?.searches)
}

/// Keeps `now_playing`, so that what plays at this moment does not come straight back.
pub async fn clear_history(c: &SonosController) -> Result<()> {
    c.store.update::<History>(|history| {
        history.played.clear();
        history.searches.clear();
        history.sources.clear();
        Ok(())
    })?;
    Ok(())
}

pub(super) fn record_search(c: &SonosController, words: &str) -> Result<()> {
    c.store.update::<History>(|history| {
        let lower = words.to_lowercase();
        history.searches.retain(|s| s.to_lowercase() != lower);
        history.searches.insert(0, words.to_owned());
        history.searches.truncate(MAX_SEARCHES);
        Ok(())
    })?;
    Ok(())
}

pub(super) fn played_source(c: &SonosController, id: &str) -> Result<Playable> {
    let mut history = c.store.read::<History>()?;
    let id = ItemId::from(id);
    let source = history.sources.remove(&id).ok_or(Error::ItemNotFound)?;
    let item =
        history.played.into_iter().find(|e| e.item.id == id).ok_or(Error::ItemNotFound)?.item;
    Ok(Playable { uri: source.uri, metadata: source.metadata, title: item.title, kind: item.kind })
}

/// None too when the history cannot be read: the queue then starts at the top.
pub(super) fn queue_place(c: &SonosController, lead: &RoomId) -> Option<QueuePlace> {
    super::or_warn("the place in a queue is not known", c.store.read::<History>())?
        .queue_songs
        .remove(lead)
}

pub(super) fn set_queue_place(
    c: &SonosController,
    lead: &RoomId,
    place: Option<QueuePlace>,
) -> Result<()> {
    c.store.update::<History>(|history| {
        match place {
            Some(place) => history.queue_songs.insert(lead.clone(), place),
            None => history.queue_songs.remove(lead),
        };
        Ok(())
    })?;
    Ok(())
}

/// Tells one play from the next without asking a speaker. None for what is not worth keeping.
fn heard_as(playback: &Playback) -> Option<String> {
    let track = playback.track.as_ref();
    let text = |value: Option<&String>| value.map_or("", String::as_str).to_owned();
    match &playback.source {
        Source::Queue => {
            let track = track?;
            let parts = [&track.title, &text(track.artist.as_ref()), &text(track.album.as_ref())];
            Some(format!("queue\u{1f}{}\u{1f}{}\u{1f}{}", parts[0], parts[1], parts[2]))
        }
        // By station, not by song.
        Source::Radio { name } => {
            let station = name.as_ref().or_else(|| track?.station.as_ref());
            let title = station.or_else(|| track.map(|t| &t.title))?;
            Some(format!("radio\u{1f}{title}"))
        }
        _ => None,
    }
}

/// Adds what `system` shows as newly playing to the history.
pub async fn record_played(c: &SonosController, system: &System) -> Result<()> {
    let history = c.store.read::<History>()?;
    let mut outcome = Ok(());
    for group in &system.groups {
        let (lead, playback) = (&group.coordinator, &group.playback);
        // Not while stopped: a queue that was just selected again reports its first track.
        let in_queue = playback.source == Source::Queue
            && matches!(playback.state, PlaybackState::Playing | PlaybackState::Paused);
        let key = heard_as(playback).filter(|key| {
            playback.state == PlaybackState::Playing && history.now_playing.get(lead) != Some(key)
        });
        // Another song can have the same number, after the queue was replaced.
        if let Some(track) = playback.queue_position.filter(|_| in_queue)
            && (key.is_some() || history.queue_songs.get(lead).map(|p| p.track) != Some(track))
            && let Err(error) = queue::note_place(c, lead, track).await
        {
            outcome = Err(error);
        }
        let Some(key) = key else { continue };
        // One silent group must not keep the others out of the history.
        match entry(c, lead, playback).await {
            Ok(Some((entry, source))) => add(c, lead, key, entry, source)?,
            Ok(None) => {}
            Err(error) => outcome = Err(error),
        }
    }
    outcome
}

/// Asks the speaker for the address of what it plays, which `System` does not carry.
async fn entry(
    c: &SonosController,
    lead: &RoomId,
    playback: &Playback,
) -> Result<Option<(HistoryEntry, PlayedSource)>> {
    let to = To::Coordinator(lead);
    let (uri, metadata, station) = match &playback.source {
        Source::Radio { name } => {
            let media = queue::media(c, to).await?;
            (media.uri, media.metadata, Some(name.clone()))
        }
        _ => {
            let track = queue::position(c, to).await?;
            (track.uri, track.metadata, None)
        }
    };
    if uri.is_empty() {
        return Ok(None);
    }
    let (what, described) = items::reported(uri, metadata);
    let track = playback.track.clone().unwrap_or_default();
    let first = |choices: [Option<String>; 3]| {
        choices.into_iter().flatten().find(|t| !t.is_empty()).unwrap_or_default()
    };
    let art = playing_art_id(described.art_uri.as_deref(), &what.uri);
    let (kind, title, subtitle, album, art, duration_seconds) = match station {
        Some(name) => {
            let title = first([name, track.station, Some(what.title)]);
            (ItemKind::Station, title, None, None, art, None)
        }
        None => (
            ItemKind::Track,
            first([Some(what.title), Some(track.title), None]),
            described.creator.or(track.artist),
            described.album.or(track.album),
            art.or(track.art),
            playback.duration_seconds,
        ),
    };
    if title.is_empty() {
        return Ok(None);
    }
    let item = Item {
        id: ItemId(format!("h:{}", items::fingerprint(&items::song(&what.uri)))),
        kind,
        title,
        subtitle,
        album,
        art,
        duration_seconds,
        playable: true,
        container: false,
        favoritable: items::apple_song(&what.uri).is_some(),
    };
    let played_at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let source = PlayedSource { uri: what.uri, metadata: what.metadata };
    Ok(Some((HistoryEntry { item, played_at }, source)))
}

fn add(
    c: &SonosController,
    lead: &RoomId,
    key: String,
    entry: HistoryEntry,
    source: PlayedSource,
) -> Result<()> {
    c.store.update::<History>(|history| {
        let id = entry.item.id.clone();
        history.played.retain(|e| e.item.id != id);
        history.played.insert(0, entry);
        history.played.truncate(MAX_PLAYED);
        history.sources.insert(id, source);
        let kept = &history.played;
        history.sources.retain(|id, _| kept.iter().any(|e| e.item.id == *id));
        history.now_playing.insert(lead.clone(), key);
        Ok(())
    })?;
    Ok(())
}
