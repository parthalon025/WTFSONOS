use super::{Answer, INVALID_ACTION, INVALID_ARGS, NOT_COORDINATOR, bit};
use crate::{
    Request,
    state::{Household, Player, Transport, didl},
};

const TRANSITION_UNAVAILABLE: u16 = 701;
const ILLEGAL_SEEK: u16 = 711;
const PLAY_MODE_UNSUPPORTED: u16 = 712;
const ILLEGAL_MIME_TYPE: u16 = 714;

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    let id = r.player.as_str();
    match r.action.as_str() {
        // Any player answers these.
        "SetAVTransportURI" => return set_uri(h, r),
        "BecomeCoordinatorOfStandaloneGroup" => {
            h.leave(id);
            let group = h.group_of(id).map(|g| g.id.clone()).unwrap_or_default();
            return Ok(vec![("DelegatedGroupCoordinatorID", String::new()), ("NewGroupID", group)]);
        }
        "GetTransportInfo" => {
            let state = h.player(id).transport.state;
            return Ok(vec![
                ("CurrentTransportState", state.to_owned()),
                ("CurrentTransportStatus", "OK".to_owned()),
                ("CurrentSpeed", "1".to_owned()),
            ]);
        }
        "GetPositionInfo" => return Ok(position(h.player(id))),
        "GetMediaInfo" => {
            let p = h.player(id);
            let tracks = if p.plays_queue() { p.queue.len() } else { 1 };
            return Ok(vec![
                ("NrTracks", tracks.to_string()),
                ("MediaDuration", "NOT_IMPLEMENTED".to_owned()),
                ("CurrentURI", p.transport.uri.clone()),
                ("CurrentURIMetaData", p.transport.metadata.clone()),
                ("NextURI", String::new()),
                ("NextURIMetaData", String::new()),
                ("PlayMedium", "NETWORK".to_owned()),
                ("RecordMedium", "NOT_IMPLEMENTED".to_owned()),
                ("WriteStatus", "NOT_IMPLEMENTED".to_owned()),
            ]);
        }
        _ => {}
    }

    if !h.is_coordinator(id) {
        return Err(match r.action.as_str() {
            "Play" | "Pause" | "Stop" | "Next" | "Previous" | "Seek" => TRANSITION_UNAVAILABLE,
            "SetPlayMode" => PLAY_MODE_UNSUPPORTED,
            _ => NOT_COORDINATOR,
        });
    }
    if r.action == "DelegateGroupCoordinationTo" {
        let new = r.need("NewCoordinator")?.to_owned();
        let rejoin = r.flag("RejoinGroup")?;
        if new == id || h.group_of(id).is_none_or(|g| !g.members.contains(&new)) {
            return Err(INVALID_ARGS);
        }
        h.hand_over(id, &new);
        if !rejoin {
            h.leave(id);
        }
        return Ok(vec![]);
    }

    let p = h.player_mut(id);
    let tracks = u32::try_from(p.queue.len()).unwrap_or(u32::MAX);
    let from_queue = p.plays_queue();
    match r.action.as_str() {
        "Play" => {
            r.need("Speed")?;
            if p.transport.uri.is_empty() || (from_queue && tracks == 0) {
                return Err(TRANSITION_UNAVAILABLE);
            }
            p.transport.state = "PLAYING";
            Ok(vec![])
        }
        "Pause" => {
            if p.transport.state != "PLAYING" {
                return Err(TRANSITION_UNAVAILABLE);
            }
            p.transport.state = "PAUSED_PLAYBACK";
            Ok(vec![])
        }
        "Stop" => {
            p.transport.state = "STOPPED";
            Ok(vec![])
        }
        "Next" | "Previous" => {
            let track = if r.action == "Next" {
                p.transport.track + 1
            } else {
                p.transport.track.saturating_sub(1)
            };
            if !from_queue || track == 0 || track > tracks {
                return Err(ILLEGAL_SEEK);
            }
            (p.transport.track, p.transport.seconds) = (track, 0);
            Ok(vec![])
        }
        "Seek" => {
            let target = r.need("Target")?;
            match r.need("Unit")? {
                "TRACK_NR" => {
                    let track = target.parse().map_err(|_| INVALID_ARGS)?;
                    if !from_queue || track == 0 || track > tracks {
                        return Err(ILLEGAL_SEEK);
                    }
                    (p.transport.track, p.transport.seconds) = (track, 0);
                }
                "REL_TIME" => {
                    let seconds = seconds(target).ok_or(INVALID_ARGS)?;
                    if seconds > duration(p) {
                        return Err(ILLEGAL_SEEK);
                    }
                    p.transport.seconds = seconds;
                }
                "TIME_DELTA" => {
                    let (sign, time) = match target.strip_prefix('-') {
                        Some(time) => (-1, time),
                        None => (1, target.trim_start_matches('+')),
                    };
                    let delta = i64::from(seconds(time).ok_or(INVALID_ARGS)?) * sign;
                    let end = i64::from(duration(p));
                    let to = (i64::from(p.transport.seconds) + delta).clamp(0, end);
                    p.transport.seconds = u32::try_from(to).unwrap_or(0);
                }
                _ => return Err(INVALID_ARGS),
            }
            Ok(vec![])
        }
        "GetTransportSettings" => Ok(vec![
            ("PlayMode", p.transport.play_mode.clone()),
            ("RecQualityMode", "NOT_IMPLEMENTED".to_owned()),
        ]),
        "SetPlayMode" => {
            let mode = r.need("NewPlayMode")?;
            let known = [
                "NORMAL",
                "REPEAT_ALL",
                "REPEAT_ONE",
                "SHUFFLE_NOREPEAT",
                "SHUFFLE",
                "SHUFFLE_REPEAT_ONE",
            ];
            if !known.contains(&mode) || !from_queue {
                return Err(PLAY_MODE_UNSUPPORTED);
            }
            mode.clone_into(&mut p.transport.play_mode);
            Ok(vec![])
        }
        "GetCrossfadeMode" => Ok(vec![("CrossfadeMode", bit(p.transport.crossfade))]),
        "SetCrossfadeMode" => {
            let on = r.flag("CrossfadeMode")?;
            if !from_queue {
                return Err(NOT_COORDINATOR);
            }
            p.transport.crossfade = on;
            Ok(vec![])
        }
        "GetCurrentTransportActions" => {
            let actions = match p.transport.uri.as_str() {
                _ if from_queue && tracks > 0 => {
                    "Set, Stop, Pause, Play, X_DLNA_SeekTime, Next, Previous, X_DLNA_SeekTrackNr"
                }
                "" => "Set",
                uri if uri.starts_with("x-sonos-htastream:") => "Set, Play",
                _ => "Set, Stop, Pause, Play",
            };
            Ok(vec![("Actions", actions.to_owned())])
        }
        "ConfigureSleepTimer" => {
            let timer = r.need("NewSleepTimerDuration")?;
            if !timer.is_empty() && seconds(timer).is_none() {
                return Err(INVALID_ARGS);
            }
            timer.clone_into(&mut p.transport.sleep_timer);
            Ok(vec![])
        }
        "GetRemainingSleepTimerDuration" => Ok(vec![
            ("RemainingSleepTimerDuration", p.transport.sleep_timer.clone()),
            ("CurrentSleepTimerGeneration", "1".to_owned()),
        ]),
        _ => Err(INVALID_ACTION),
    }
}

fn set_uri(h: &mut Household, r: &Request) -> Answer {
    let (id, uri) = (r.player.as_str(), r.need("CurrentURI")?);
    let metadata = r.need("CurrentURIMetaData")?;
    if let Some(coordinator) = uri.strip_prefix("x-rincon:") {
        if coordinator == id || !h.is_coordinator(coordinator) {
            return Err(NOT_COORDINATOR);
        }
        h.join(id, coordinator);
        return Ok(vec![]);
    }
    let source =
        |prefix: &str| uri.strip_prefix(prefix).and_then(|rest| rest.split([':', '#']).next());
    let playable = if let Some(owner) = source("x-rincon-queue:") {
        owner == id
    } else if let Some(owner) = source("x-sonos-htastream:") {
        owner == id && h.player(id).model.soundbar
    } else if let Some(owner) = source("x-rincon-stream:") {
        h.find(owner).is_some_and(|p| p.model.line_in)
    } else {
        ["http://", "https://", "x-", "aac://", "hls-radio://", "file://"]
            .iter()
            .any(|scheme| uri.starts_with(scheme))
            // A session of AirPlay or of a music service. Only the app that sends it can start it.
            && !uri.starts_with("x-sonos-vli:")
    };
    if !playable {
        return Err(ILLEGAL_MIME_TYPE);
    }
    if !h.is_coordinator(id) {
        h.leave(id);
    }
    let p = h.player_mut(id);
    p.transport = Transport {
        state: "STOPPED",
        uri: uri.to_owned(),
        metadata: metadata.to_owned(),
        // The mode belongs to the queue, which is still there behind a station.
        play_mode: std::mem::take(&mut p.transport.play_mode),
        sleep_timer: std::mem::take(&mut p.transport.sleep_timer),
        ..Transport::default()
    };
    Ok(vec![])
}

fn position(p: &Player) -> Vec<(&'static str, String)> {
    let index = usize::try_from(p.transport.track).unwrap_or(usize::MAX).saturating_sub(1);
    let current = p.queue.get(index).filter(|_| p.plays_queue());
    let (track, uri, metadata, time) = match current {
        Some(entry) => (
            p.transport.track,
            entry.uri.clone().unwrap_or_default(),
            didl(&[entry]),
            format_time(p.transport.seconds),
        ),
        None => (
            u32::from(!p.transport.uri.is_empty()),
            p.transport.uri.clone(),
            p.transport.metadata.clone(),
            format_time(0),
        ),
    };
    vec![
        ("Track", track.to_string()),
        ("TrackDuration", format_time(duration(p))),
        ("TrackMetaData", metadata),
        ("TrackURI", uri),
        ("RelTime", time),
        ("AbsTime", "NOT_IMPLEMENTED".to_owned()),
        ("RelCount", "2147483647".to_owned()),
        ("AbsCount", "2147483647".to_owned()),
    ]
}

/// Length of the current queue track, or 0.
fn duration(p: &Player) -> u32 {
    let index = usize::try_from(p.transport.track).unwrap_or(usize::MAX).saturating_sub(1);
    let track = p.queue.get(index).filter(|_| p.plays_queue());
    track.and_then(|t| seconds(t.duration.as_deref()?)).unwrap_or(0)
}

fn seconds(time: &str) -> Option<u32> {
    let parts: Vec<u32> = time.split(':').map(str::parse).collect::<Result<_, _>>().ok()?;
    let [hours, minutes, seconds] = parts[..] else { return None };
    (minutes < 60 && seconds < 60).then_some(hours * 3600 + minutes * 60 + seconds)
}

fn format_time(seconds: u32) -> String {
    format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}
