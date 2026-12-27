//! Remembers what a room is doing before PC sound or an announcement replaces it, and puts it back.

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
    let info = c.household.call(to, Service::AvTransport, "GetTransportInfo", &[]).await?;
    snapshot.state = match info.text("CurrentTransportState")? {
        "PLAYING" => PlaybackState::Playing,
        "PAUSED_PLAYBACK" => PlaybackState::Paused,
        "TRANSITIONING" => PlaybackState::Transitioning,
        _ => PlaybackState::Stopped,
    };
    snapshot.track = (media.uri == queue::queue_uri(&coordinator)).then_some(position.track);
    snapshot.position_seconds = position.seconds.filter(|&s| s > 0);
    (snapshot.uri, snapshot.uri_metadata) = (media.uri, media.metadata);
    Ok(snapshot)
}

/// Every step is tried, and the first failure returned: one refusal must not leave the rest undone.
pub async fn restore_playback(c: &SonosController, snapshot: PlaybackSnapshot) -> Result<()> {
    let levels = restore_levels(c, &snapshot).await;
    let source = restore_source(c, &snapshot).await;
    levels.and(source)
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
        return queue::set_source(c, to, &format!("x-rincon:{lead}"), "").await;
    }

    // A room that had nothing loaded goes back to its queue rather than keep what replaced it.
    let uri = if snapshot.uri.is_empty() { queue::queue_uri(room) } else { snapshot.uri.clone() };
    queue::set_source(c, to, &uri, &snapshot.uri_metadata).await?;
    // Only a queue has places to go back to: a stream carries on from now.
    if let Some(track) = snapshot.track {
        ignore_bad_position(queue::seek(c, to, "TRACK_NR", &track.to_string()).await)?;
        if let Some(seconds) = snapshot.position_seconds {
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

/// The queue may be shorter by now.
fn ignore_bad_position(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::InvalidSeek | Error::TransitionUnavailable) => Ok(()),
        other => other,
    }
}
