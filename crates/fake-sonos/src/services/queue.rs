//! The AVTransport actions that edit the queue and saved playlists.

use super::{Answer, INVALID_ACTION, INVALID_ARGS, NOT_COORDINATOR};
use crate::{
    Request,
    state::{Entry, Household, Player},
};

pub(super) const ACTIONS: [&str; 9] = [
    "AddMultipleURIsToQueue",
    "AddURIToQueue",
    "AddURIToSavedQueue",
    "CreateSavedQueue",
    "RemoveAllTracksFromQueue",
    "RemoveTrackRangeFromQueue",
    "ReorderTracksInQueue",
    "ReorderTracksInSavedQueue",
    "SaveQueue",
];

/// What a real speaker answers to an outdated `UpdateID`.
const STALE_UPDATE_ID: u16 = 1028;
const UNKNOWN_ITEM: u16 = 814;
const PLAYLIST_CLASS: &str = "object.container.playlistContainer";

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    let id = r.player.as_str();
    let edits_saved = matches!(
        r.action.as_str(),
        "AddURIToSavedQueue" | "CreateSavedQueue" | "ReorderTracksInSavedQueue"
    );
    if !edits_saved && !h.is_coordinator(id) {
        return Err(NOT_COORDINATOR);
    }
    match r.action.as_str() {
        "AddURIToQueue" => {
            let added = described_tracks(h, r)?;
            enqueue(h, r, added)
        }
        "AddMultipleURIsToQueue" => {
            r.need("UpdateID")?;
            r.need("ContainerURI")?;
            r.need("ContainerMetaData")?;
            let count: usize = r.number("NumberOfURIs")?;
            let uris: Vec<_> = r.need("EnqueuedURIs")?.split(' ').collect();
            if count > 16 || uris.len() != count {
                return Err(INVALID_ARGS);
            }
            // Metadata documents are joined by spaces, and contain spaces themselves.
            let metadata = r.need("EnqueuedURIsMetaData")?;
            let documents: Vec<_> = metadata.split_inclusive("</DIDL-Lite>").collect();
            let added = uris
                .iter()
                .enumerate()
                .flat_map(|(i, uri)| tracks(h, uri, documents.get(i).unwrap_or(&"").trim()))
                .collect();
            enqueue(h, r, added)
        }
        "RemoveTrackRangeFromQueue" => {
            check_update_id(h, r)?;
            let (start, count): (usize, usize) =
                (r.number("StartingIndex")?, r.number("NumberOfTracks")?);
            let p = h.player_mut(id);
            if start == 0 || start - 1 + count > p.queue.len() {
                return Err(INVALID_ARGS);
            }
            // The track the queue is at keeps its number in step, or the next one takes its place.
            let at = usize::try_from(p.transport.track).unwrap_or(1);
            if at >= start {
                let at = if at >= start + count { at - count } else { start };
                p.transport.track = u32::try_from(at).unwrap_or(1);
            }
            p.queue.drain(start - 1..start - 1 + count);
            p.queue_update_id += 1;
            stop_when_empty(p);
            Ok(vec![("NewUpdateID", p.queue_update_id.to_string())])
        }
        "ReorderTracksInQueue" => {
            check_update_id(h, r)?;
            let (start, count, before): (usize, usize, usize) = (
                r.number("StartingIndex")?,
                r.number("NumberOfTracks")?,
                r.number("InsertBefore")?,
            );
            let p = h.player_mut(id);
            let end = start + count;
            if start == 0 || end - 1 > p.queue.len() || before == 0 || before > p.queue.len() + 1 {
                return Err(INVALID_ARGS);
            }
            if !(start..=end).contains(&before) {
                let at = usize::try_from(p.transport.track).unwrap_or(1);
                let to = if (start..end).contains(&at) {
                    at - start + if before > start { before - count } else { before }
                } else {
                    let left = if at >= end { at - count } else { at };
                    let into = if before > start { before - count } else { before };
                    if left >= into { left + count } else { left }
                };
                p.transport.track = u32::try_from(to).unwrap_or(1);
                let moved: Vec<_> = p.queue.drain(start - 1..end - 1).collect();
                let at = if before > start { before - count } else { before } - 1;
                p.queue.splice(at..at, moved);
            }
            p.queue_update_id += 1;
            Ok(vec![])
        }
        "RemoveAllTracksFromQueue" => {
            let p = h.player_mut(id);
            p.queue.clear();
            p.queue_update_id += 1;
            stop_when_empty(p);
            Ok(vec![])
        }
        "SaveQueue" => {
            let (title, object) = (r.need("Title")?.to_owned(), r.need("ObjectID")?.to_owned());
            let mut queue = h.player(id).queue.clone();
            queue.truncate(queue.len().saturating_sub(h.save_drops));
            let playlist = if object.is_empty() { create(h, &title) } else { object };
            if !h.entries.iter().any(|e| e.id == playlist) {
                return Err(INVALID_ARGS);
            }
            h.entries.retain(|e| e.parent != playlist);
            append(h, &playlist, queue);
            Ok(vec![("AssignedObjectID", playlist)])
        }
        "CreateSavedQueue" => {
            let title = r.need("Title")?.to_owned();
            r.need("EnqueuedURI")?;
            r.need("EnqueuedURIMetaData")?;
            let playlist = create(h, &title);
            Ok(vec![
                ("NumTracksAdded", "0".to_owned()),
                ("NewQueueLength", "0".to_owned()),
                ("AssignedObjectID", playlist),
                ("NewUpdateID", h.update_id.to_string()),
            ])
        }
        "AddURIToSavedQueue" => {
            let playlist = saved(h, r)?;
            r.need("AddAtIndex")?;
            let added = described_tracks(h, r)?;
            let count = added.len();
            append(h, &playlist, added);
            let length = h.entries.iter().filter(|e| e.parent == playlist).count();
            Ok(vec![
                ("NumTracksAdded", count.to_string()),
                ("NewQueueLength", length.to_string()),
                ("NewUpdateID", h.update_id.to_string()),
            ])
        }
        "ReorderTracksInSavedQueue" => reorder_saved(h, r),
        _ => Err(INVALID_ACTION),
    }
}

fn stop_when_empty(p: &mut Player) {
    if p.queue.is_empty() && p.plays_queue() {
        (p.transport.state, p.transport.track) = ("STOPPED", 1);
    }
}

/// In shuffle mode a real speaker scatters what is added over the shown queue, songs of a playlist
/// one by one, and the number it answers with is not such a place. Asked to play them next, it puts
/// the first right behind the current one. The songs that were there keep their order.
fn enqueue(h: &mut Household, r: &Request, added: Vec<Entry>) -> Answer {
    let desired: usize = r.number("DesiredFirstTrackNumberEnqueued")?;
    let next = r.flag("EnqueueAsNext")?;
    let length = h.player(&r.player).queue.len();
    let places: Vec<_> = (0..added.len()).map(|number| h.random(length + number + 1)).collect();
    let p = h.player_mut(&r.player);
    let playing = usize::try_from(p.transport.track).unwrap_or(0);
    let at = match desired {
        0 if next && p.plays_queue() => playing.min(p.queue.len()),
        0 => p.queue.len(),
        n => (n - 1).min(p.queue.len()),
    };
    let count = added.len();
    let shuffled = p.transport.play_mode.starts_with("SHUFFLE");
    let mut first = at + 1;
    for (number, track) in added.into_iter().map(readdressed).enumerate() {
        let at = match number {
            0 if shuffled && next && p.plays_queue() => playing.min(p.queue.len()),
            _ if shuffled => places[number],
            _ => at + number,
        };
        if number == 0 && shuffled {
            // Wrong, whatever it says.
            first = if at == 1 { 1 } else { 2 };
        }
        if !p.queue.is_empty() && at < usize::try_from(p.transport.track).unwrap_or(0) {
            p.transport.track += 1;
        }
        p.queue.insert(at, track);
    }
    p.queue_update_id += 1;
    Ok(vec![
        ("FirstTrackNumberEnqueued", first.to_string()),
        ("NumTracksAdded", count.to_string()),
        ("NewQueueLength", p.queue.len().to_string()),
    ])
}

/// A real speaker can queue a song of a service under another address than the one it was given.
fn readdressed(mut track: Entry) -> Entry {
    track.uri = track.uri.map(|uri| {
        if let Some(rest) = uri.strip_prefix("x-sonos-http:") {
            format!("x-sonosapi-hls-static:{}", rest.replacen(".mp4?", "?", 1))
        } else if uri.starts_with("song%3a") {
            format!("x-sonosapi-hls-static:{uri}?sid=204&flags=8232&sn=1")
        } else {
            uri
        }
    });
    track
}

/// What an address adds: the tracks of a playlist or library folder, or one track.
/// A real speaker refuses the account of a music service beside an id that is a place in a list.
fn described_tracks(h: &Household, r: &Request) -> Result<Vec<Entry>, u16> {
    let (uri, metadata) = (r.need("EnqueuedURI")?, r.need("EnqueuedURIMetaData")?);
    let place = ["\"Q:", "\"SQ:"].iter().any(|id| metadata.contains(&format!(" id={id}")));
    if place && metadata.contains("SA_RINCON") {
        return Err(UNKNOWN_ITEM);
    }
    Ok(tracks(h, uri, metadata))
}

fn tracks(h: &Household, uri: &str, metadata: &str) -> Vec<Entry> {
    let decoded = uri.split_once('#').map(|(_, id)| id.to_owned());
    let folder = h.entries.iter().find(|e| {
        e.container && (e.uri.as_deref() == Some(uri) || Some(&e.id) == decoded.as_ref())
    });
    if let Some(folder) = folder {
        return h.entries.iter().filter(|e| e.parent == folder.id).cloned().collect();
    }
    if let Some(known) = h.entries.iter().find(|e| !e.container && e.uri.as_deref() == Some(uri)) {
        return vec![known.clone()];
    }
    let title = roxmltree::Document::parse(metadata).ok().and_then(|d| {
        let title = d.descendants().find(|n| n.tag_name().name() == "title")?;
        title.text().map(str::to_owned)
    });
    vec![Entry {
        title: title.unwrap_or_else(|| uri.to_owned()),
        class: "object.item.audioItem.musicTrack".to_owned(),
        uri: Some(uri.to_owned()),
        ..Entry::default()
    }]
}

fn check_update_id(h: &Household, r: &Request) -> Result<(), u16> {
    let sent: u32 = r.number("UpdateID")?;
    // 0 means "whatever the list is now".
    if sent == 0 || sent == h.player(&r.player).queue_update_id {
        Ok(())
    } else {
        Err(STALE_UPDATE_ID)
    }
}

fn saved(h: &Household, r: &Request) -> Result<String, u16> {
    let playlist = r.need("ObjectID")?;
    let sent: u32 = r.number("UpdateID")?;
    if !h.entries.iter().any(|e| e.id == playlist && e.parent == "SQ:") {
        return Err(INVALID_ARGS);
    }
    if sent != h.update_id {
        return Err(STALE_UPDATE_ID);
    }
    Ok(playlist.to_owned())
}

fn create(h: &mut Household, title: &str) -> String {
    let number = h.new_id();
    let id = format!("SQ:{number}");
    h.entries.push(Entry {
        id: id.clone(),
        parent: "SQ:".to_owned(),
        container: true,
        title: title.to_owned(),
        class: PLAYLIST_CLASS.to_owned(),
        uri: Some(format!("file:///jffs/settings/savedqueues.rsq#{number}")),
        ..Entry::default()
    });
    h.update_id += 1;
    id
}

fn append(h: &mut Household, playlist: &str, tracks: Vec<Entry>) {
    h.entries
        .extend(tracks.into_iter().map(|track| Entry { parent: playlist.to_owned(), ..track }));
    renumber(h, playlist);
}

/// Items of a saved playlist are named by their place, from 1.
pub(super) fn renumber(h: &mut Household, playlist: &str) {
    let items = h.entries.iter_mut().filter(|e| e.parent == playlist);
    for (index, entry) in items.enumerate() {
        entry.id = format!("{playlist}/{}", index + 1);
    }
    h.update_id += 1;
}

/// `TrackList` holds 0-based places. `NewPositionList` holds where each goes; empty removes it.
fn reorder_saved(h: &mut Household, r: &Request) -> Answer {
    let playlist = saved(h, r)?;
    let from: Vec<&str> = r.need("TrackList")?.split(',').collect();
    let to: Vec<&str> = r.need("NewPositionList")?.split(',').collect();
    let mut items: Vec<_> = h.entries.iter().filter(|e| e.parent == playlist).cloned().collect();
    let before = items.len();
    let index = |text: &str, length: usize| {
        text.parse::<usize>().ok().filter(|i| *i < length).ok_or(INVALID_ARGS)
    };
    if to == [""] {
        let mut places = from.iter().map(|t| index(t, before)).collect::<Result<Vec<_>, _>>()?;
        places.sort_unstable();
        for place in places.into_iter().rev() {
            items.remove(place);
        }
    } else if let ([from], [to]) = (&from[..], &to[..]) {
        let moved = items.remove(index(from, before)?);
        items.insert(index(to, before)?, moved);
    } else {
        return Err(INVALID_ARGS);
    }
    h.entries.retain(|e| e.parent != playlist);
    let after = items.len();
    h.entries.extend(items);
    renumber(h, &playlist);
    Ok(vec![
        ("QueueLengthChange", format!("-{}", before - after)),
        ("NewQueueLength", after.to_string()),
        ("NewUpdateID", h.update_id.to_string()),
    ])
}
