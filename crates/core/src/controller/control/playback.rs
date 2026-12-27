//! Transport, play modes and the sleep timer. All of it belongs to the group, so it goes to the
//! group's coordinator.

use super::{art::art_id, locked, optional};
use crate::{
    controller::SonosController,
    didl::{self, DidlObject},
    error::{Error, Result},
    household::To,
    soap::{Args, Service, SoapResponse},
    store::PcAudioRestore,
    types::{
        Playback, PlaybackActions, PlaybackState, PlayerId, RepeatMode, RoomId, Source, Track,
    },
};

/// The longest sleep timer: 23:59.
const MAX_SLEEP_MINUTES: u32 = 24 * 60 - 1;

pub async fn get_playback(c: &SonosController, room: RoomId) -> Result<Playback> {
    read_playback(c, &room).await
}

pub(crate) async fn read_playback(c: &SonosController, room: &RoomId) -> Result<Playback> {
    let ask = |action: &'static str| send(c, room, action, &[]);
    let (transport, media, position, modes, actions, crossfade, sleep) = tokio::join!(
        ask("GetTransportInfo"),
        ask("GetMediaInfo"),
        ask("GetPositionInfo"),
        ask("GetTransportSettings"),
        ask("GetCurrentTransportActions"),
        ask("GetCrossfadeMode"),
        ask("GetRemainingSleepTimerDuration"),
    );
    let (transport, media) = (transport?, media?);
    // What a source cannot tell stays at its default.
    let text = |answer: &Option<SoapResponse>, name: &str| {
        answer.as_ref().and_then(|a| a.get(name)).unwrap_or_default().to_owned()
    };
    let position = optional(position)?;
    let uri = media.get("CurrentURI").unwrap_or_default();
    let title = title_of(media.get("CurrentURIMetaData").unwrap_or_default());
    let source = source(c, room, uri, title).await;

    let allowed = text(&optional(actions)?, "Actions");
    let allows = |name: &str| allowed.split(',').any(|a| a.trim() == name);
    let queued = source == Source::Queue;
    let (shuffle, repeat) = play_mode(&text(&optional(modes)?, "PlayMode"));
    // Only a queue or a single file has a length and a place in it.
    let timed = matches!(source, Source::Queue | Source::PcAudio | Source::Other { .. });
    let duration = didl::parse_time(&text(&position, "TrackDuration")).filter(|d| *d > 0 && timed);
    let queue_position = text(&position, "Track").parse().ok().filter(|t| *t > 0 && queued);
    if let Some(track) = queue_position {
        locked(&c.cache.queue_tracks).insert(room.clone(), track);
    }

    Ok(Playback {
        state: match transport.text("CurrentTransportState")? {
            "PLAYING" => PlaybackState::Playing,
            "PAUSED_PLAYBACK" => PlaybackState::Paused,
            "TRANSITIONING" => PlaybackState::Transitioning,
            _ => PlaybackState::Stopped,
        },
        track: track(&source, &text(&position, "TrackMetaData"), &text(&position, "TrackURI")),
        position_seconds: duration.and_then(|_| didl::parse_time(&text(&position, "RelTime"))),
        duration_seconds: duration,
        actions: PlaybackActions {
            play: allows("Play"),
            pause: allows("Pause"),
            stop: allows("Stop"),
            next: allows("Next"),
            previous: allows("Previous"),
            seek: allows("X_DLNA_SeekTime") || allows("Seek"),
            shuffle: queued,
            repeat: queued,
            crossfade: queued,
        },
        shuffle,
        repeat,
        crossfade: optional(crossfade)?.is_some_and(|a| a.flag("CrossfadeMode").unwrap_or(false)),
        sleep_timer_seconds: didl::parse_time(&text(
            &optional(sleep)?,
            "RemainingSleepTimerDuration",
        )),
        queue_position,
        source,
    })
}

async fn send(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: Args<'_>,
) -> Result<SoapResponse> {
    c.household.call(To::Coordinator(room), Service::AvTransport, action, args).await
}

async fn command(c: &SonosController, room: &RoomId, action: &str, args: Args<'_>) -> Result<()> {
    send(c, room, action, args).await.map(drop)
}

fn first_object(metadata: &str) -> Option<DidlObject> {
    didl::parse(metadata).ok()?.into_iter().next()
}

fn title_of(metadata: &str) -> Option<String> {
    first_object(metadata).map(|o| o.title).filter(|t| !t.is_empty())
}

async fn source(c: &SonosController, room: &RoomId, uri: &str, title: Option<String>) -> Source {
    let (scheme, rest) = uri.split_once(':').unwrap_or((uri, ""));
    let owner = || PlayerId::from(rest.split([':', '#']).next().unwrap_or_default());
    match scheme {
        "" => Source::None,
        "x-rincon-queue" => Source::Queue,
        "x-sonos-htastream" => Source::Tv { audio_format: tv_format(c, &owner()).await },
        "x-rincon-stream" => {
            let room = RoomId::from(&owner());
            let args: Args<'_> = &[];
            let answer = c
                .household
                .call(To::Room(&room), Service::AudioIn, "GetAudioInputAttributes", args)
                .await;
            let name = answer.ok().and_then(|a| a.get("CurrentName").map(str::to_owned));
            Source::LineIn { room, name }
        }
        "x-sonos-vli" if rest.contains(",airplay:") => Source::AirPlay,
        "x-sonos-vli" if rest.contains(",spotify:") => {
            Source::Other { name: Some("Spotify Connect".to_owned()) }
        }
        "http" | "https" | "x-rincon-mp3radio" if sent_by_this_pc(c, room, rest).await => {
            Source::PcAudio
        }
        "x-rincon-mp3radio" | "x-sonosapi-stream" | "x-sonosapi-radio" | "x-sonosapi-hls"
        | "aac" | "hls-radio" => Source::Radio { name: title },
        "x-sonos-http" if rest.starts_with("sonos") => Source::Radio { name: title },
        _ => Source::Other { name: title },
    }
}

/// PC sound is streaming when it saved what this group played before, and the group now plays a
/// numeric address: stations have host names.
async fn sent_by_this_pc(c: &SonosController, room: &RoomId, rest: &str) -> bool {
    let host = rest.trim_start_matches('/').split('/').next().unwrap_or_default();
    if host.parse::<std::net::SocketAddr>().is_err() {
        return false;
    }
    let Ok(PcAudioRestore { playback: Some(before), .. }) = c.store.read() else { return false };
    let Ok(topology) = c.household.topology().await else { return false };
    topology.group_of(room).is_ok_and(|g| g.rooms.iter().any(|r| r.id == before.room))
}

/// What the TV sends, from `HTAudioIn`: the codec in the low 16 bits, then the channel counts
/// (soco/core.py).
async fn tv_format(c: &SonosController, player: &PlayerId) -> Option<String> {
    let room = RoomId::from(player);
    let service = Service::DeviceProperties;
    let answer = c.household.call(To::Room(&room), service, "GetZoneInfo", &[]).await.ok()?;
    audio_format(answer.number("HTAudioIn").ok()?)
}

fn audio_format(code: u32) -> Option<String> {
    let codec = match code & 0xffff {
        2 | 22 => "PCM",
        56 | 57 => "Dolby",
        58 => "Dolby Digital Plus",
        59 => "Dolby Atmos (DD+)",
        60 => "Dolby TrueHD",
        61 => "Dolby Atmos (TrueHD)",
        62 => "Dolby Multichannel PCM",
        63 => "Dolby Atmos (MAT)",
        64 => "MPEG AAC",
        65..=67 => "DTS",
        _ => return None,
    };
    let (ground, lfe, height) = (code >> 24, (code >> 20) & 0xf, (code >> 16) & 0xf);
    Some(match (ground, lfe, height) {
        (0, 0, 0) => codec.to_owned(),
        (_, _, 0) => format!("{codec} {ground}.{lfe}"),
        _ => format!("{codec} {ground}.{lfe}.{height}"),
    })
}

fn track(source: &Source, metadata: &str, uri: &str) -> Option<Track> {
    if matches!(source, Source::None | Source::Tv { .. } | Source::LineIn { .. }) {
        return None;
    }
    let object = first_object(metadata).unwrap_or_default();
    let filled = |text: String| (!text.is_empty()).then_some(text);
    let station = match source {
        Source::Radio { name } => name.clone(),
        _ => None,
    };
    // For radio the item's title is often the stream's address: what is on now says more. While
    // connecting, speakers put a placeholder there.
    let on_now = object.stream_content.filter(|text| !text.starts_with("ZPSTR_"));
    let title = match source {
        Source::Radio { .. } => on_now.or_else(|| station.clone())?,
        _ => filled(object.title)?,
    };
    Some(Track {
        title,
        artist: object.creator,
        album: object.album,
        art: art_id(object.art_uri.as_deref(), uri),
        station,
    })
}

/// A Sonos play mode as shuffle and repeat.
fn play_mode(mode: &str) -> (bool, RepeatMode) {
    match mode {
        "REPEAT_ALL" => (false, RepeatMode::All),
        "REPEAT_ONE" => (false, RepeatMode::One),
        "SHUFFLE_NOREPEAT" => (true, RepeatMode::Off),
        "SHUFFLE" => (true, RepeatMode::All),
        "SHUFFLE_REPEAT_ONE" => (true, RepeatMode::One),
        _ => (false, RepeatMode::Off),
    }
}

fn mode_name(shuffle: bool, repeat: RepeatMode) -> &'static str {
    match (shuffle, repeat) {
        (false, RepeatMode::Off) => "NORMAL",
        (false, RepeatMode::All) => "REPEAT_ALL",
        (false, RepeatMode::One) => "REPEAT_ONE",
        (true, RepeatMode::Off) => "SHUFFLE_NOREPEAT",
        (true, RepeatMode::All) => "SHUFFLE",
        (true, RepeatMode::One) => "SHUFFLE_REPEAT_ONE",
    }
}

/// Changes one half of the play mode and keeps the other.
async fn change_mode(
    c: &SonosController,
    room: &RoomId,
    change: impl FnOnce(&mut bool, &mut RepeatMode) + Send,
) -> Result<()> {
    let answer = send(c, room, "GetTransportSettings", &[]).await?;
    let (mut shuffle, mut repeat) = play_mode(answer.text("PlayMode")?);
    change(&mut shuffle, &mut repeat);
    command(c, room, "SetPlayMode", &[("NewPlayMode", mode_name(shuffle, repeat))]).await
}

pub async fn play(c: &SonosController, room: RoomId) -> Result<()> {
    command(c, &room, "Play", &[("Speed", "1")]).await
}

pub async fn pause(c: &SonosController, room: RoomId) -> Result<()> {
    command(c, &room, "Pause", &[]).await
}

pub async fn stop(c: &SonosController, room: RoomId) -> Result<()> {
    command(c, &room, "Stop", &[]).await
}

pub async fn next_track(c: &SonosController, room: RoomId) -> Result<()> {
    command(c, &room, "Next", &[]).await
}

pub async fn previous_track(c: &SonosController, room: RoomId) -> Result<()> {
    command(c, &room, "Previous", &[]).await
}

pub async fn seek(c: &SonosController, room: RoomId, seconds: u32) -> Result<()> {
    let target = didl::format_time(seconds);
    command(c, &room, "Seek", &[("Unit", "REL_TIME"), ("Target", &target)]).await
}

pub async fn skip(c: &SonosController, room: RoomId, seconds: i32) -> Result<()> {
    let sign = if seconds < 0 { '-' } else { '+' };
    let target = format!("{sign}{}", didl::format_time(seconds.unsigned_abs()));
    command(c, &room, "Seek", &[("Unit", "TIME_DELTA"), ("Target", &target)]).await
}

pub async fn set_shuffle(c: &SonosController, room: RoomId, on: bool) -> Result<()> {
    change_mode(c, &room, |shuffle, _| *shuffle = on).await
}

pub async fn set_repeat(c: &SonosController, room: RoomId, mode: RepeatMode) -> Result<()> {
    change_mode(c, &room, |_, repeat| *repeat = mode).await
}

pub async fn set_crossfade(c: &SonosController, room: RoomId, on: bool) -> Result<()> {
    let on = if on { "1" } else { "0" };
    command(c, &room, "SetCrossfadeMode", &[("CrossfadeMode", on)]).await
}

pub async fn set_sleep_timer(
    c: &SonosController,
    room: RoomId,
    minutes: Option<u32>,
) -> Result<()> {
    let duration = match minutes {
        None | Some(0) => String::new(),
        Some(minutes) if minutes <= MAX_SLEEP_MINUTES => didl::format_time(minutes * 60),
        Some(_) => {
            return Err(Error::InvalidInput("The sleep timer can be at most 23:59.".to_owned()));
        }
    };
    command(c, &room, "ConfigureSleepTimer", &[("NewSleepTimerDuration", &duration)]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_modes_map_both_ways() {
        for mode in [
            "NORMAL",
            "REPEAT_ALL",
            "REPEAT_ONE",
            "SHUFFLE_NOREPEAT",
            "SHUFFLE",
            "SHUFFLE_REPEAT_ONE",
        ] {
            let (shuffle, repeat) = play_mode(mode);
            assert_eq!(mode_name(shuffle, repeat), mode);
        }
    }

    #[test]
    fn tv_formats_are_named() {
        assert_eq!(audio_format(0), None);
        assert_eq!(audio_format(21), None);
        // Codes SoCo lists: Dolby 5.1 and Dolby TrueHD 7.1.
        assert_eq!(audio_format(84_934_713).as_deref(), Some("Dolby 5.1"));
        assert_eq!(audio_format(118_489_148).as_deref(), Some("Dolby TrueHD 7.1"));
    }
}
