//! What the tools answer: rooms by name, no addresses, and text from speakers made harmless.

use std::collections::{BTreeMap, HashMap};

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use wtfsonos_core::types::{
    Alarm, Group, Item, ItemPage, PcAudioState, PcAudioStatus, Preset, Recurrence, Room, RoomId,
    Sound, Source, System,
};

const LONGEST_TEXT: usize = 200;

/// Titles and names come from speakers and services. Control characters could pose as new lines
/// of instructions, and very long text is not a title.
pub fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(LONGEST_TEXT).collect()
}

fn cleaned(text: Option<&String>) -> Option<String> {
    text.map(|t| clean(t))
}

/// The word a core enum is written as, such as "playing".
fn word(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(word)) => word,
        _ => String::new(),
    }
}

/// Room names by id.
#[derive(Default)]
pub struct Names(HashMap<RoomId, String>);

impl Names {
    pub fn new(system: &System) -> Self {
        Self(system.rooms.iter().map(|r| (r.id.clone(), clean(&r.name))).collect())
    }

    pub fn of(&self, room: &RoomId) -> String {
        self.0.get(room).cloned().unwrap_or_else(|| "a room that is gone".to_owned())
    }

    fn all<'a>(&self, rooms: impl IntoIterator<Item = &'a RoomId>) -> Vec<String> {
        rooms.into_iter().map(|r| self.of(r)).collect()
    }

    /// What a group is called: its rooms, the leading one first.
    fn group(&self, group: &Group) -> String {
        self.all(&group.members).join(" + ")
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Done {
    /// What was done.
    pub done: String,
    /// The playlist, alarm or favorite that was made, if any.
    pub item: Option<ItemView>,
}

impl Done {
    pub fn new(done: impl Into<String>) -> Self {
        Self { done: done.into(), item: None }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SystemView {
    pub rooms: Vec<RoomView>,
    pub groups: Vec<GroupView>,
    /// The loudest level an assistant can set.
    pub volume_cap: u8,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub id: String,
    pub name: String,
    pub model: String,
    pub volume: u8,
    pub muted: bool,
    /// The group it plays in.
    pub group: String,
    pub reachable: bool,
    pub tv: bool,
    pub line_in: bool,
    pub battery_percent: Option<u8>,
    pub fixed_volume: bool,
    pub locked_volume: Option<u8>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupView {
    pub id: String,
    pub name: String,
    pub coordinator: String,
    pub rooms: Vec<String>,
    pub volume: u8,
    pub muted: bool,
    pub state: String,
    pub source: String,
    /// Title and artist of what plays.
    pub playing: Option<String>,
}

impl SystemView {
    pub fn new(system: &System, volume_cap: u8) -> Self {
        let names = Names::new(system);
        let group_of = |room: &Room| {
            let group = system.groups.iter().find(|g| g.members.contains(&room.id));
            group.map(|g| names.group(g)).unwrap_or_default()
        };
        let rooms = system
            .rooms
            .iter()
            .map(|room| RoomView {
                id: room.id.0.clone(),
                name: clean(&room.name),
                model: clean(&room.model),
                volume: room.volume,
                muted: room.muted,
                group: group_of(room),
                reachable: room.reachable,
                tv: room.capabilities.tv,
                line_in: room.capabilities.line_in,
                battery_percent: room.battery.map(|b| b.percent),
                fixed_volume: room.fixed_volume,
                locked_volume: room.locked_volume,
            })
            .collect();
        let groups = system
            .groups
            .iter()
            .map(|group| {
                let track = group.playback.track.as_ref();
                GroupView {
                    id: group.id.0.clone(),
                    name: names.group(group),
                    coordinator: names.of(&group.coordinator),
                    rooms: names.all(&group.members),
                    volume: group.volume,
                    muted: group.muted,
                    state: word(group.playback.state),
                    source: source(&group.playback.source, &names).0,
                    playing: track.map(|t| match &t.artist {
                        Some(artist) => format!("{} - {}", clean(&t.title), clean(artist)),
                        None => clean(&t.title),
                    }),
                }
            })
            .collect();
        Self { rooms, groups, volume_cap }
    }
}

/// The kind of source, and which one.
fn source(source: &Source, names: &Names) -> (String, Option<String>) {
    let (kind, detail) = match source {
        Source::None => ("none", None),
        Source::Queue => ("queue", None),
        Source::Radio { name } => ("radio", cleaned(name.as_ref())),
        Source::Tv { audio_format } => ("tv", audio_format.clone()),
        Source::LineIn { room, .. } => ("line_in", Some(names.of(room))),
        Source::PcAudio => ("pc_audio", None),
        Source::AirPlay => ("airplay", None),
        Source::Other { name } => ("other", cleaned(name.as_ref())),
    };
    (kind.to_owned(), detail)
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    pub room: String,
    pub group: String,
    /// The rooms playing together, the leading one first.
    pub rooms: Vec<String>,
    pub state: String,
    pub source: String,
    /// The station, TV format or line-in room.
    pub source_detail: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub station: Option<String>,
    pub position_seconds: Option<u32>,
    pub duration_seconds: Option<u32>,
    /// 1-based.
    pub queue_position: Option<u32>,
    pub shuffle: bool,
    pub repeat: String,
    pub crossfade: bool,
    pub sleep_timer_seconds: Option<u32>,
    /// What control_playback can do with this source.
    pub actions: Vec<String>,
    pub volume: u8,
    pub muted: bool,
    pub group_volume: u8,
    pub group_muted: bool,
    pub volume_cap: u8,
    /// The settings this room supports, by the names set_sound takes.
    pub sound: BTreeMap<String, Value>,
}

impl StatusView {
    /// `None` when the room is not in the system.
    pub fn new(system: &System, room: &RoomId, sound: &Sound, volume_cap: u8) -> Option<Self> {
        let names = Names::new(system);
        let own = system.rooms.iter().find(|r| r.id == *room)?;
        let group = system.groups.iter().find(|g| g.members.contains(room))?;
        let playback = &group.playback;
        let track = playback.track.as_ref();
        let (kind, detail) = source(&playback.source, &names);
        let allowed = playback.actions;
        let actions = [
            ("play", allowed.play),
            ("pause", allowed.pause),
            ("stop", allowed.stop),
            ("next", allowed.next),
            ("previous", allowed.previous),
            ("seek", allowed.seek),
        ];
        Some(Self {
            room: clean(&own.name),
            group: names.group(group),
            rooms: names.all(&group.members),
            state: word(playback.state),
            source: kind,
            source_detail: detail,
            title: track.map(|t| clean(&t.title)),
            artist: track.and_then(|t| cleaned(t.artist.as_ref())),
            album: track.and_then(|t| cleaned(t.album.as_ref())),
            station: track.and_then(|t| cleaned(t.station.as_ref())),
            position_seconds: playback.position_seconds,
            duration_seconds: playback.duration_seconds,
            queue_position: playback.queue_position,
            shuffle: playback.shuffle,
            repeat: word(playback.repeat),
            crossfade: playback.crossfade,
            sleep_timer_seconds: playback.sleep_timer_seconds,
            actions: actions.iter().filter(|a| a.1).map(|a| a.0.to_owned()).collect(),
            volume: own.volume,
            muted: own.muted,
            group_volume: group.volume,
            group_muted: group.muted,
            volume_cap,
            sound: sound_settings(sound),
        })
    }
}

fn sound_settings(sound: &Sound) -> BTreeMap<String, Value> {
    let settings: [(&str, Value); 16] = [
        ("bass", sound.bass.into()),
        ("treble", sound.treble.into()),
        ("loudness", sound.loudness.into()),
        ("balance", sound.balance.into()),
        ("night_sound", sound.night_sound.into()),
        ("speech_enhancement", sound.speech_enhancement.into()),
        ("lip_sync", sound.lip_sync.into()),
        ("surrounds_enabled", sound.surrounds_enabled.into()),
        ("surround_tv_level", sound.surround_tv_level.into()),
        ("surround_music_level", sound.surround_music_level.into()),
        ("surround_music_mode", sound.surround_music_mode.map(word).into()),
        ("sub_enabled", sound.sub_enabled.into()),
        ("sub_level", sound.sub_level.into()),
        ("sub_crossover", sound.sub_crossover.into()),
        ("height_level", sound.height_level.into()),
        ("trueplay", sound.trueplay.into()),
    ];
    settings
        .into_iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VolumeView {
    pub target: String,
    /// The level now. Null when only mute was changed.
    pub volume: Option<u8>,
    pub muted: Option<bool>,
    pub volume_cap: u8,
    /// True when the user's limit held the level down.
    pub capped: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub album: Option<String>,
    pub duration_seconds: Option<u32>,
    pub playable: bool,
    /// True when browse_music can open it with container_id.
    pub container: bool,
}

impl From<&Item> for ItemView {
    fn from(item: &Item) -> Self {
        Self {
            id: item.id.0.clone(),
            kind: word(item.kind),
            title: clean(&item.title),
            subtitle: cleaned(item.subtitle.as_ref()),
            album: cleaned(item.album.as_ref()),
            duration_seconds: item.duration_seconds,
            playable: item.playable,
            container: item.container,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListView {
    pub items: Vec<ItemView>,
    pub offset: u32,
    pub total: u32,
}

impl From<ItemPage> for ListView {
    fn from(page: ItemPage) -> Self {
        let items = page.items.iter().map(ItemView::from).collect();
        Self { items, offset: page.offset, total: page.total }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueueView {
    pub tracks: Vec<QueueTrack>,
    pub total: u32,
    /// Pass it to edit_queue, so that a queue that changed since is left alone.
    pub update_id: u32,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueueTrack {
    /// Counting from 1, as edit_queue takes it.
    pub position: u32,
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_seconds: Option<u32>,
}

impl From<ItemPage> for QueueView {
    fn from(page: ItemPage) -> Self {
        let tracks = (page.offset.saturating_add(1)..)
            .zip(&page.items)
            .map(|(position, item)| QueueTrack {
                position,
                id: item.id.0.clone(),
                title: clean(&item.title),
                artist: cleaned(item.subtitle.as_ref()),
                album: cleaned(item.album.as_ref()),
                duration_seconds: item.duration_seconds,
            })
            .collect();
        Self { tracks, total: page.total, update_id: page.update_id }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AlarmsView {
    pub alarms: Vec<AlarmView>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlarmView {
    pub id: String,
    pub room: String,
    pub time: String,
    pub recurrence: String,
    /// The days, when recurrence is "days".
    pub days: Vec<String>,
    pub enabled: bool,
    pub volume: u8,
    pub duration_minutes: Option<u32>,
    pub sound: String,
    pub shuffle: bool,
    pub repeat: String,
    pub include_linked_rooms: bool,
}

impl AlarmView {
    pub fn new(alarm: &Alarm, names: &Names) -> Self {
        const DAYS: [&str; 7] =
            ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
        let settings = &alarm.settings;
        let (recurrence, days) = match &settings.recurrence {
            Recurrence::Once => ("once", Vec::new()),
            Recurrence::Daily => ("daily", Vec::new()),
            Recurrence::Weekdays => ("weekdays", Vec::new()),
            Recurrence::Weekends => ("weekends", Vec::new()),
            Recurrence::Days { days } => {
                let named = days.iter().filter_map(|&d| DAYS.get(usize::from(d)));
                ("days", named.map(|&d| d.to_owned()).collect())
            }
        };
        Self {
            id: alarm.id.0.clone(),
            room: names.of(&settings.room),
            time: settings.time.clone(),
            recurrence: recurrence.to_owned(),
            days,
            enabled: settings.enabled,
            volume: settings.volume,
            duration_minutes: settings.duration_minutes,
            sound: clean(&alarm.sound_title),
            shuffle: settings.shuffle,
            repeat: word(settings.repeat),
            include_linked_rooms: settings.include_grouped_rooms,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PresetsView {
    /// For "list".
    pub presets: Option<Vec<PresetView>>,
    /// For "apply".
    pub done: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PresetView {
    pub id: String,
    pub name: String,
    /// The first room leads.
    pub rooms: Vec<PresetRoomView>,
    pub plays: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PresetRoomView {
    pub room: String,
    /// Null keeps the volume. An assistant's limit applies when the preset is applied.
    pub volume: Option<u8>,
}

impl PresetView {
    pub fn new(preset: &Preset, names: &Names) -> Self {
        let contents = &preset.contents;
        let rooms = contents
            .rooms
            .iter()
            .map(|r| PresetRoomView { room: names.of(&r.room), volume: r.volume })
            .collect();
        Self {
            id: preset.id.0.clone(),
            name: clean(&contents.name),
            rooms,
            plays: contents.item.as_ref().map(|i| clean(&i.title)),
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PcAudioView {
    /// "off", "waiting", "starting", "streaming", "releasing" or "failed".
    pub state: String,
    /// The room that plays or is about to.
    pub room: Option<String>,
    /// Every room that plays it: those grouped with the room play it too.
    pub heard_in: Vec<String>,
    /// The room a Windows output is tied to, if the user tied one.
    pub routed_room: Option<String>,
    pub seconds_until_release: Option<u32>,
    pub problem: Option<String>,
}

impl PcAudioView {
    pub fn new(status: &PcAudioStatus, system: &System) -> Self {
        let names = Names::new(system);
        let (state, room, seconds, problem) = match &status.state {
            PcAudioState::Off => ("off", None, None, None),
            PcAudioState::Waiting => ("waiting", None, None, None),
            PcAudioState::Starting { room } => ("starting", Some(room), None, None),
            PcAudioState::Streaming { room } => ("streaming", Some(room), None, None),
            PcAudioState::Releasing { room, seconds } => {
                ("releasing", Some(room), Some(*seconds), None)
            }
            PcAudioState::Failed { message } => ("failed", None, None, Some(clean(message))),
        };
        let group = room.and_then(|r| system.groups.iter().find(|g| g.members.contains(r)));
        Self {
            state: state.to_owned(),
            room: room.map(|r| names.of(r)),
            heard_in: group.map(|g| names.all(&g.members)).unwrap_or_default(),
            routed_room: status.route.as_ref().map(|r| names.of(&r.room)),
            seconds_until_release: seconds,
            problem,
        }
    }
}
