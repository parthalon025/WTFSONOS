//! The one group that the tray, the media panel and the hotkeys are about, and how it is described.

use wtfsonos_core::types::{
    ArtId, Group, PlaybackActions, PlaybackState, Room, RoomId, Settings, Source, System,
};

/// Windows shows no more than this in a tray tooltip.
const TOOLTIP_UNITS: usize = 127;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NowPlaying {
    /// The names of the rooms playing together.
    pub rooms: String,
    pub state: PlaybackState,
    /// Empty when nothing is chosen.
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub art: Option<ArtId>,
    pub actions: PlaybackActions,
}

impl NowPlaying {
    pub fn of(system: &System, settings: &Settings) -> Option<Self> {
        let group = target(system, settings)?;
        let playback = &group.playback;
        let track = playback.track.clone().unwrap_or_default();
        let title = if track.title.is_empty() {
            source_label(&playback.source, &system.rooms)
        } else {
            track.title
        };
        let names: Vec<_> = group.members.iter().map(|id| room_name(&system.rooms, id)).collect();
        Some(Self {
            rooms: plain(&names.join(" + ")),
            state: playback.state,
            title: plain(&title),
            artist: track.artist.as_deref().map(plain),
            album: track.album.as_deref().map(plain),
            art: track.art,
            actions: playback.actions,
        })
    }

    pub fn tooltip(&self) -> String {
        let track = match &self.artist {
            Some(artist) if !artist.is_empty() => format!("{} – {artist}", self.title),
            _ => self.title.clone(),
        };
        let track = match self.state {
            _ if track.is_empty() => "Nothing playing".to_owned(),
            PlaybackState::Playing | PlaybackState::Transitioning => track,
            PlaybackState::Paused | PlaybackState::Stopped => format!("Paused: {track}"),
        };
        shorten(&format!("{}\n{track}", shorten(&self.rooms, 48)), TOOLTIP_UNITS)
    }
}

/// The default room's group. Without one, whatever plays, then the first room that is not hidden.
/// The windows choose the same way until a person picks a room there.
pub fn target<'a>(system: &'a System, settings: &Settings) -> Option<&'a Group> {
    let holding = |room: &RoomId| system.groups.iter().find(|g| g.members.contains(room));
    let playing = || system.groups.iter().find(|g| g.playback.state == PlaybackState::Playing);
    let first = || {
        let mut rooms: Vec<&Room> = system.rooms.iter().collect();
        // The rooms already come in the person's order.
        rooms.sort_by_key(|room| {
            (settings.hidden_rooms.contains(&room.id), !settings.pinned_rooms.contains(&room.id))
        });
        rooms.iter().find_map(|room| holding(&room.id))
    };
    settings.default_room.as_ref().and_then(holding).or_else(playing).or_else(first)
}

fn room_name(rooms: &[Room], id: &RoomId) -> String {
    rooms.iter().find(|r| r.id == *id).map_or("Unknown room", |r| r.name.as_str()).to_owned()
}

fn source_label(source: &Source, rooms: &[Room]) -> String {
    match source {
        Source::None => String::new(),
        Source::Queue => "Queue".to_owned(),
        Source::Radio { name } => name.clone().unwrap_or_else(|| "Radio".to_owned()),
        Source::Tv { .. } => "TV".to_owned(),
        Source::LineIn { room, name } => {
            format!("Line-in: {}", name.clone().unwrap_or_else(|| room_name(rooms, room)))
        }
        Source::PcAudio => "PC sound".to_owned(),
        Source::AirPlay => "AirPlay".to_owned(),
        Source::Other { name } => name.clone().unwrap_or_else(|| "Stream".to_owned()),
    }
}

/// Titles and room names are untrusted: a line break in one could fake a second line.
fn plain(text: &str) -> String {
    text.replace(char::is_control, " ")
}

/// Cuts text to a number of UTF-16 units, which is how Windows counts.
fn shorten(text: &str, units: usize) -> String {
    if text.encode_utf16().count() <= units {
        return text.to_owned();
    }
    let mut left = units - 1;
    let kept = text.chars().take_while(|c| {
        let fits = c.len_utf16() <= left;
        left = left.saturating_sub(c.len_utf16());
        fits
    });
    kept.chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wtfsonos_core::types::{Playback, Track};

    use super::*;

    fn room(id: &str, name: &str) -> Room {
        serde_json::from_value(json!({
            "id": id, "name": name, "model": "", "players": [], "capabilities": {},
            "volume": 10, "muted": false, "fixedVolume": false, "lockedVolume": null,
            "battery": null, "reachable": true,
        }))
        .unwrap()
    }

    fn group(members: &[&str], state: PlaybackState) -> Group {
        Group {
            id: members[0].into(),
            coordinator: members[0].into(),
            members: members.iter().map(|m| (*m).into()).collect(),
            volume: 10,
            muted: false,
            playback: Playback { state, source: Source::Queue, ..Playback::default() },
        }
    }

    fn system() -> System {
        System {
            rooms: vec![room("a", "Attic"), room("b", "Barn"), room("c", "Cellar")],
            groups: vec![
                group(&["a"], PlaybackState::Stopped),
                group(&["b", "c"], PlaybackState::Playing),
            ],
            stale: false,
        }
    }

    #[test]
    fn the_default_room_comes_first_then_what_plays_then_the_first_visible_room() {
        let mut system = system();
        let mut settings = Settings::default();
        let chosen = |system: &System, settings: &Settings| {
            target(system, settings).unwrap().coordinator.to_string()
        };
        assert_eq!(chosen(&system, &settings), "b");
        settings.default_room = Some("a".into());
        assert_eq!(chosen(&system, &settings), "a");
        settings.default_room = Some("gone".into());
        system.groups[1].playback.state = PlaybackState::Paused;
        assert_eq!(chosen(&system, &settings), "a");
        settings.hidden_rooms = vec!["a".into()];
        assert_eq!(chosen(&system, &settings), "b");
        settings.pinned_rooms = vec!["c".into()];
        assert_eq!(chosen(&system, &settings), "b", "the group of the pinned room");
        assert_eq!(target(&System::default(), &settings), None);
    }

    #[test]
    fn the_tooltip_names_the_rooms_and_the_track() {
        let mut system = system();
        let tooltip =
            |system: &System| NowPlaying::of(system, &Settings::default()).unwrap().tooltip();
        assert_eq!(tooltip(&system), "Barn + Cellar\nQueue");
        system.groups[1].playback.track = Some(Track {
            title: "Fake\r\nline".into(),
            artist: Some("Someone".into()),
            ..Track::default()
        });
        assert_eq!(tooltip(&system), "Barn + Cellar\nFake  line – Someone");
        system.groups[1].playback.state = PlaybackState::Paused;
        system.groups.remove(0);
        assert_eq!(tooltip(&system), "Barn + Cellar\nPaused: Fake  line – Someone");
        system.groups[0].playback = Playback::default();
        assert_eq!(tooltip(&system), "Barn + Cellar\nNothing playing");
    }

    #[test]
    fn a_long_tooltip_fits_what_windows_shows() {
        let mut system = system();
        system.rooms[1].name = "x".repeat(200);
        system.groups[1].playback.track =
            Some(Track { title: "\u{1F3B5}".repeat(200), ..Track::default() });
        let tooltip = NowPlaying::of(&system, &Settings::default()).unwrap().tooltip();
        assert!(tooltip.encode_utf16().count() <= TOOLTIP_UNITS);
        assert!(tooltip.contains('\u{1F3B5}'), "a long room name leaves space for the track");
        assert!(tooltip.ends_with('…'));
    }
}
