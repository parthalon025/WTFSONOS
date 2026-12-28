//! Remembers what a room is doing before PC sound or an announcement replaces it, and puts it back.

use tokio::time::timeout;

use super::queue;
use crate::{
    controller::SonosController,
    didl,
    error::{Error, Result},
    household::To,
    soap::{Service, SoapResponse},
    types::{PlaybackSnapshot, PlaybackState, RoomId},
};

async fn render(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: &[(&str, &str)],
) -> Result<SoapResponse> {
    c.household.call(To::Room(room), Service::RenderingControl, action, args).await
}

pub(super) async fn volume(c: &SonosController, room: &RoomId) -> Result<u8> {
    render(c, room, "GetVolume", &[("Channel", "Master")]).await?.number("CurrentVolume")
}

pub(super) async fn set_volume(c: &SonosController, room: &RoomId, level: u8) -> Result<()> {
    let level = level.to_string();
    let args = [("Channel", "Master"), ("DesiredVolume", level.as_str())];
    render(c, room, "SetVolume", &args).await.map(drop)
}

async fn muted(c: &SonosController, room: &RoomId) -> Result<bool> {
    render(c, room, "GetMute", &[("Channel", "Master")]).await?.flag("CurrentMute")
}

pub(super) async fn set_mute(c: &SonosController, room: &RoomId, muted: bool) -> Result<()> {
    let args = [("Channel", "Master"), ("DesiredMute", if muted { "1" } else { "0" })];
    render(c, room, "SetMute", &args).await.map(drop)
}

pub async fn capture_playback(c: &SonosController, room: RoomId) -> Result<PlaybackSnapshot> {
    let coordinator = queue::lead(c, &room).await?;
    let mut snapshot = PlaybackSnapshot {
        volume: volume(c, &room).await?,
        muted: muted(c, &room).await?,
        state: PlaybackState::Stopped,
        uri: String::new(),
        uri_metadata: String::new(),
        track: None,
        place: None,
        position_seconds: None,
        coordinator: coordinator.clone(),
        room,
    };
    // A grouped room has no source of its own: restoring it means joining again.
    if snapshot.room != coordinator {
        return Ok(snapshot);
    }
    let to = To::Room(&snapshot.room);
    let media = queue::media(c, to).await?;
    let position = queue::position(c, to).await?;
    snapshot.state = state(c, to).await?;
    snapshot.track = (media.uri == queue::queue_uri(&coordinator)).then_some(position.track);
    if let Some(track) = snapshot.track {
        snapshot.place = queue::place_at(c, &coordinator, track).await?.0;
    }
    snapshot.position_seconds = position.seconds.filter(|&s| s > 0);
    (snapshot.uri, snapshot.uri_metadata) = (media.uri, media.metadata);
    Ok(snapshot)
}

/// Every step is tried: one refusal must not leave the rest undone. When the speaker does not take
/// what it did before, its queue is loaded without playing, and `CannotGoBack` says so.
///
/// When somebody chose something else meanwhile, only the volume is put back.
///
/// Of two failures the one of the source is returned, because it decides whether to try again: what
/// the room has now may be an address of ours, and its next Play would fail without a word.
pub async fn restore_playback(c: &SonosController, snapshot: PlaybackSnapshot) -> Result<()> {
    let now = queue::media(c, To::Room(&snapshot.room)).await.map(|media| media.uri);
    restore(c, &snapshot, Left::With(now.as_deref().unwrap_or_default())).await
}

/// How we left a room, to notice what somebody chose since.
pub(super) enum Left<'a> {
    /// With this address as its source.
    With(&'a str),
    /// On its own, playing nothing.
    Silent,
}

pub(super) async fn restore(
    c: &SonosController,
    snapshot: &PlaybackSnapshot,
    left: Left<'_>,
) -> Result<()> {
    let levels = restore_levels(c, snapshot).await;
    // What somebody just chose may still be on its way, and an edit moves the song to go back to.
    // But no room is left with an address of ours because of a long one.
    let _turn = timeout(super::limit(5), queue::turn(c, &snapshot.room)).await;
    if chosen_since(c, &snapshot.room, left).await.unwrap_or(false) {
        return levels;
    }
    restore_source(c, snapshot).await.and(levels)
}

async fn chosen_since(c: &SonosController, room: &RoomId, left: Left<'_>) -> Result<bool> {
    let to = To::Room(room);
    match left {
        Left::With(address) => {
            let now = queue::media(c, to).await?.uri;
            // A speaker may name the same address with a scheme of its own.
            let known = address.split_once("://").map_or(address, |(_, rest)| rest);
            Ok(!now.is_empty() && (known.is_empty() || !now.contains(known)))
        }
        Left::Silent => Ok(state(c, to).await? == PlaybackState::Playing),
    }
}

async fn state(c: &SonosController, to: To<'_>) -> Result<PlaybackState> {
    let info = c.household.call(to, Service::AvTransport, "GetTransportInfo", &[]).await?;
    Ok(match info.text("CurrentTransportState")? {
        "PLAYING" => PlaybackState::Playing,
        "PAUSED_PLAYBACK" => PlaybackState::Paused,
        "TRANSITIONING" => PlaybackState::Transitioning,
        _ => PlaybackState::Stopped,
    })
}

/// Writes only what differs. The level was read from the speaker, so no cap applies to it.
async fn restore_levels(c: &SonosController, snapshot: &PlaybackSnapshot) -> Result<()> {
    let room = &snapshot.room;
    if volume(c, room).await? != snapshot.volume {
        let level = snapshot.volume.to_string();
        let args = [("Channel", "Master"), ("DesiredVolume", level.as_str())];
        let to = To::Room(room);
        c.household.put_back(to, Service::RenderingControl, "SetVolume", &args).await?;
    }
    if muted(c, room).await? != snapshot.muted {
        set_mute(c, room, snapshot.muted).await?;
    }
    Ok(())
}

async fn restore_source(c: &SonosController, snapshot: &PlaybackSnapshot) -> Result<()> {
    let topology = c.household.refresh().await?;
    let room = &snapshot.room;
    let group = topology.group_of(room)?;
    let to = To::Room(room);

    if snapshot.coordinator != *room {
        // Join whoever leads that room's group now. If the room is gone, stay alone.
        let Ok(wanted) = topology.group_of(&snapshot.coordinator) else { return Ok(()) };
        let lead = &wanted.coordinator().id;
        if group.coordinator().id == *lead || lead == room {
            return Ok(());
        }
        let joined = queue::set_source(c, to, &format!("x-rincon:{lead}"), "").await;
        // In a group of others it hears what they play, and keeps no address of its own.
        let alone = group.coordinator().id == *room;
        return if alone { or_queue(c, room, joined).await } else { joined };
    }

    // A room that had nothing loaded goes back to its queue rather than keep what replaced it.
    let uri = if snapshot.uri.is_empty() { queue::queue_uri(room) } else { snapshot.uri.clone() };
    let chosen = queue::set_source(c, to, &uri, &snapshot.uri_metadata).await;
    or_queue(c, room, chosen).await?;
    // Only a queue has places to go back to: a stream carries on from now.
    if let Some(saved) = snapshot.track {
        // Songs may have been added since, and in shuffle mode anywhere.
        let found = match &snapshot.place {
            Some(place) => queue::songs(c, room).await.map_or(Some(saved), |(songs, _)| {
                queue::find_place(&songs, place).map(queue::one_based)
            }),
            None => Some(saved),
        };
        let track = found.unwrap_or(saved);
        ignore_bad_position(queue::seek(c, to, "TRACK_NR", &track.to_string()).await)?;
        // A place inside a song means nothing in another one.
        if let Some(seconds) = snapshot.position_seconds.filter(|_| found.is_some()) {
            let time = didl::format_time(seconds);
            ignore_bad_position(queue::seek(c, to, "REL_TIME", &time).await)?;
        }
    }
    match snapshot.state {
        PlaybackState::Playing | PlaybackState::Transitioning => queue::start(c, to).await,
        // Pausing would take playing first, which would be heard.
        PlaybackState::Paused | PlaybackState::Stopped => Ok(()),
    }
}

/// Loads the room's queue when the speaker refused its source: an AirPlay session, for example, can
/// only be started by the device that sends it.
async fn or_queue(c: &SonosController, room: &RoomId, chosen: Result<()>) -> Result<()> {
    match chosen {
        Err(error) if !error.may_pass() => {
            tracing::warn!("a room did not take back what it was doing: {error}");
            queue::set_source(c, To::Room(room), &queue::queue_uri(room), "").await?;
            Err(Error::CannotGoBack)
        }
        other => other,
    }
}

/// The queue may be shorter by now.
fn ignore_bad_position(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::InvalidSeek | Error::TransitionUnavailable) => Ok(()),
        other => other,
    }
}
