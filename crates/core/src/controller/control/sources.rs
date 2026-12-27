//! TV, line-in, the queue and streams, and what starts by itself.

use super::{capabilities::capabilities, locked, optional, zone};
use crate::{
    controller::SonosController,
    didl::{self, DidlObject, NO_ACCOUNT},
    error::{Error, Result},
    household::To,
    soap::{Args, Service, SoapResponse},
    types::{Autoplay, AutoplaySource, Capabilities, LineIn, RoomId, SourceChoice},
};

pub async fn switch_source(c: &SonosController, room: RoomId, source: SourceChoice) -> Result<()> {
    // The URI names a coordinator, so the groups are read first.
    let topology = c.household.refresh().await?;
    let coordinator = topology.group_of(&room)?.coordinator().id.clone();
    match source {
        SourceChoice::Tv => {
            require(c, &room, "a TV input", |can| can.tv).await?;
            // The room itself takes the TV, leaving a group it only follows.
            let uri = format!("x-sonos-htastream:{room}:spdif");
            load(c, To::Room(&room), &uri, "").await?;
            c.household.refresh().await?;
            transport(c, To::Room(&room), "Play", &[("Speed", "1")]).await
        }
        SourceChoice::LineIn { room: input } => {
            require(c, &input, "line-in", |can| can.line_in).await?;
            let uri = format!("x-rincon-stream:{input}");
            load(c, To::Coordinator(&room), &uri, "").await?;
            transport(c, To::Coordinator(&room), "Play", &[("Speed", "1")]).await
        }
        SourceChoice::Queue => {
            let last = locked(&c.cache.queue_tracks).get(&coordinator).copied();
            let to = To::Coordinator(&room);
            load(c, to, &format!("x-rincon-queue:{coordinator}#0"), "").await?;
            if let Some(track) = last.filter(|track| *track > 1) {
                let args = [("Unit", "TRACK_NR"), ("Target", &track.to_string())];
                // The queue may have become shorter since.
                optional(transport(c, to, "Seek", &args).await)?;
            }
            // An empty queue is a fine source with nothing to start.
            match transport(c, to, "Play", &[("Speed", "1")]).await {
                Err(Error::TransitionUnavailable) => Ok(()),
                other => other,
            }
        }
    }
}

pub async fn play_url(
    c: &SonosController,
    room: RoomId,
    url: String,
    title: Option<String>,
) -> Result<()> {
    if c.household.assistant_limits()?.is_some_and(|limits| !limits.allow_play_url) {
        return Err(Error::AssistantNotAllowed("play web addresses".to_owned()));
    }
    let url = url.trim();
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"));
    let has_host = rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'));
    if !has_host || url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(Error::InvalidInput("Enter an http or https address.".to_owned()));
    }
    let title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| url.to_owned());
    let metadata = didl::write(&DidlObject {
        id: "-1".to_owned(),
        parent_id: "-1".to_owned(),
        title,
        class: "object.item.audioItem.audioBroadcast".to_owned(),
        account: Some(NO_ACCOUNT.to_owned()),
        ..Default::default()
    });
    let to = To::Coordinator(&room);
    load(c, to, url, &metadata).await?;
    transport(c, to, "Play", &[("Speed", "1")]).await
}

pub async fn get_autoplay(
    c: &SonosController,
    room: RoomId,
    source: AutoplaySource,
) -> Result<Autoplay> {
    let source = require_autoplay(c, &room, source).await?;
    let args = [("Source", source)];
    let read = |action: &'static str| properties(c, &room, action, &args);
    let (target, volume, uses_volume, linked) = tokio::join!(
        read("GetAutoplayRoomUUID"),
        read("GetAutoplayVolume"),
        read("GetUseAutoplayVolume"),
        read("GetAutoplayLinkedZones"),
    );
    let target = target?.text("RoomUUID")?.to_owned();
    let volume = volume?.number("CurrentVolume")?;
    Ok(Autoplay {
        room: (!target.is_empty()).then_some(RoomId(target)),
        volume: uses_volume?.flag("UseVolume")?.then_some(volume),
        include_grouped_rooms: linked?.flag("IncludeLinkedZones")?,
    })
}

pub async fn set_autoplay(
    c: &SonosController,
    room: RoomId,
    source: AutoplaySource,
    autoplay: Autoplay,
) -> Result<()> {
    let source = require_autoplay(c, &room, source).await?;
    if let Some(target) = &autoplay.room {
        zone(c, target).await?;
    }
    if autoplay.volume.is_some_and(|v| v > 100) {
        return Err(Error::InvalidInput("The volume must be 0 to 100.".to_owned()));
    }
    let write = async |action: &str, name: &str, value: &str| {
        let args = [(name, value), ("Source", source)];
        properties(c, &room, action, &args).await.map(drop)
    };
    let bit = |on: bool| if on { "1" } else { "0" };
    // The volume comes before the room, so autoplay never starts with an old one.
    if let Some(volume) = autoplay.volume {
        write("SetAutoplayVolume", "Volume", &volume.to_string()).await?;
    }
    write("SetUseAutoplayVolume", "UseVolume", bit(autoplay.volume.is_some())).await?;
    let linked = bit(autoplay.include_grouped_rooms);
    write("SetAutoplayLinkedZones", "IncludeLinkedZones", linked).await?;
    let target = autoplay.room.as_ref().map_or("", RoomId::as_str);
    write("SetAutoplayRoomUUID", "RoomUUID", target).await
}

pub async fn get_line_in(c: &SonosController, room: RoomId) -> Result<LineIn> {
    require(c, &room, "line-in", |can| can.line_in).await?;
    let (name, level) = tokio::join!(
        audio_in(c, &room, "GetAudioInputAttributes", &[]),
        audio_in(c, &room, "GetLineInLevel", &[]),
    );
    Ok(LineIn {
        name: name?.text("CurrentName")?.to_owned(),
        level: level?.number("CurrentLeftLineInLevel")?,
        // Speakers report this only in events.
        connected: None,
    })
}

pub async fn set_line_in(c: &SonosController, room: RoomId, name: String, level: u8) -> Result<()> {
    require(c, &room, "line-in", |can| can.line_in).await?;
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) || level > 12 {
        return Err(Error::InvalidInput(
            "Line-in needs a name and a level from 0 to 12.".to_owned(),
        ));
    }
    let current = audio_in(c, &room, "GetAudioInputAttributes", &[]).await?;
    let icon = current.get("CurrentIcon").unwrap_or_default();
    let args = [("DesiredName", name), ("DesiredIcon", icon)];
    audio_in(c, &room, "SetAudioInputAttributes", &args).await?;
    let level = level.to_string();
    let args = [("DesiredLeftLineInLevel", level.as_str()), ("DesiredRightLineInLevel", &level)];
    audio_in(c, &room, "SetLineInLevel", &args).await.map(drop)
}

async fn require(
    c: &SonosController,
    room: &RoomId,
    what: &str,
    can: fn(&Capabilities) -> bool,
) -> Result<()> {
    if !can(&capabilities(c, &zone(c, room).await?).await?) {
        return Err(Error::NotSupported(what.to_owned()));
    }
    Ok(())
}

/// Checks the input exists and gives its name in the speaker's words.
async fn require_autoplay(
    c: &SonosController,
    room: &RoomId,
    source: AutoplaySource,
) -> Result<&'static str> {
    match source {
        AutoplaySource::Tv => require(c, room, "a TV input", |can| can.tv).await.map(|()| "TV"),
        AutoplaySource::LineIn => {
            require(c, room, "line-in", |can| can.line_in).await.map(|()| "Line")
        }
    }
}

async fn transport(c: &SonosController, to: To<'_>, action: &str, args: Args<'_>) -> Result<()> {
    c.household.call(to, Service::AvTransport, action, args).await.map(drop)
}

async fn load(c: &SonosController, to: To<'_>, uri: &str, metadata: &str) -> Result<()> {
    let args = [("CurrentURI", uri), ("CurrentURIMetaData", metadata)];
    transport(c, to, "SetAVTransportURI", &args).await
}

async fn properties(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: Args<'_>,
) -> Result<SoapResponse> {
    c.household.call(To::Room(room), Service::DeviceProperties, action, args).await
}

async fn audio_in(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: Args<'_>,
) -> Result<SoapResponse> {
    c.household.call(To::Room(room), Service::AudioIn, action, args).await
}
