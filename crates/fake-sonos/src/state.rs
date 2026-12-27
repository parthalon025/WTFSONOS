use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
};

#[derive(Debug, Clone, Default)]
pub struct Household {
    pub players: Vec<Player>,
    pub groups: Vec<Group>,
    /// Playlists (`SQ:`), favorites (`FV:2`), radio (`R:0/0`), the library (`A:`) and shares (`S:`).
    pub entries: Vec<Entry>,
    pub alarms: Vec<Alarm>,
    /// Grows with every change to `entries`.
    pub update_id: u32,
    pub time_zone: String,
    pub adjust_dst: String,
    pub time_format: String,
    pub date_format: String,
    /// Software a `CheckForUpdate` offers, if any.
    pub newer_software: Option<String>,
    pub indexing: bool,
    pub next_id: u32,
    /// Real speakers list a new or removed favorite only after some seconds. Here: after this many
    /// more readings of the favorites.
    pub favorite_lag: u32,
    /// Favorites whose change is not listed yet.
    pub unlisted: Vec<Unlisted>,
    /// How many songs `SaveQueue` leaves out, as real speakers sometimes do.
    pub save_drops: usize,
    /// Decides where songs go that are added in shuffle mode. Any number gives other places.
    pub scatter: u64,
}

/// A favorite that was added or removed, and that the list does not show yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Unlisted {
    pub entry: Entry,
    pub removed: bool,
    pub reads_left: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub id: String,
    pub coordinator: String,
    /// Primary players, coordinator included.
    pub members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub id: String,
    pub address: SocketAddr,
    /// The room name.
    pub name: String,
    pub model: &'static Model,
    pub bond: Option<Bond>,
    pub volume: u8,
    pub muted: bool,
    pub left: u8,
    pub right: u8,
    pub bass: i8,
    pub treble: i8,
    pub loudness: bool,
    /// `EQType` to value. Only the types the player supports.
    pub eq: BTreeMap<&'static str, i32>,
    pub output_fixed: bool,
    /// `None` when the room was never tuned.
    pub trueplay: Option<bool>,
    pub status_light: bool,
    pub touch_lock: bool,
    pub ir_repeater: String,
    pub ir_feedback: String,
    pub line_in_name: String,
    pub line_in_level: (u8, u8),
    /// `TV` or `Line` to room id, volume, use volume, include linked rooms.
    pub autoplay: BTreeMap<String, (String, u8, bool, bool)>,
    /// Percent and whether it is charging.
    pub battery: Option<(u8, bool)>,
    pub transport: Transport,
    pub queue: Vec<Entry>,
    pub queue_update_id: u32,
    /// Volumes of the group when a drag started.
    pub volume_snapshot: Option<BTreeMap<String, u8>>,
}

/// Set on players that are not the primary player of a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Bond {
    pub primary: String,
    /// As in a channel map: `RF`, `LR`, `RR` or `SW`.
    pub channel: &'static str,
}

#[derive(Debug, PartialEq)]
pub struct Model {
    pub name: &'static str,
    pub number: &'static str,
    pub soundbar: bool,
    pub line_in: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transport {
    /// `STOPPED`, `PLAYING`, `PAUSED_PLAYBACK` or `TRANSITIONING`.
    pub state: &'static str,
    pub uri: String,
    pub metadata: String,
    /// 1-based, when the queue is the source.
    pub track: u32,
    pub seconds: u32,
    pub play_mode: String,
    pub crossfade: bool,
    /// `HH:MM:SS`, empty when off.
    pub sleep_timer: String,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            state: "STOPPED",
            uri: String::new(),
            metadata: String::new(),
            track: 1,
            seconds: 0,
            play_mode: "NORMAL".to_owned(),
            crossfade: false,
            sleep_timer: String::new(),
        }
    }
}

/// A ContentDirectory object.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub parent: String,
    pub container: bool,
    pub title: String,
    pub class: String,
    pub creator: Option<String>,
    pub album: Option<String>,
    pub uri: Option<String>,
    pub duration: Option<String>,
    /// `r:resMD`, for favorites.
    pub metadata: Option<String>,
    /// `r:description`, for favorites.
    pub description: Option<String>,
}

/// Fields as `CreateAlarm` names them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Alarm {
    pub id: u32,
    pub fields: BTreeMap<String, String>,
}

static ARC_ULTRA: Model =
    Model { name: "Sonos Arc Ultra", number: "S45", soundbar: true, line_in: false };
static ERA_100: Model =
    Model { name: "Sonos Era 100", number: "S39", soundbar: false, line_in: false };
static FIVE: Model = Model { name: "Sonos Five", number: "S24", soundbar: false, line_in: true };
static MOVE_2: Model =
    Model { name: "Sonos Move 2", number: "S44", soundbar: false, line_in: false };
static ONE: Model = Model { name: "Sonos One", number: "S18", soundbar: false, line_in: false };
static SUB: Model = Model { name: "Sonos Sub", number: "S36", soundbar: false, line_in: false };

impl Player {
    fn new(number: u32, name: &str, model: &'static Model) -> Self {
        Self {
            // "FAKE" is not hexadecimal, so no real speaker has such an id.
            id: format!("RINCON_FAKE{number:08}01400"),
            address: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            name: name.to_owned(),
            model,
            bond: None,
            volume: 20,
            muted: false,
            left: 100,
            right: 100,
            bass: 0,
            treble: 0,
            loudness: true,
            eq: BTreeMap::from([("VolumeScalingFactor", 100)]),
            output_fixed: false,
            trueplay: None,
            status_light: true,
            touch_lock: false,
            ir_repeater: "Off".to_owned(),
            ir_feedback: "On".to_owned(),
            line_in_name: "Line-In".to_owned(),
            line_in_level: (1, 1),
            autoplay: BTreeMap::new(),
            battery: None,
            transport: Transport::default(),
            queue: Vec::new(),
            queue_update_id: 1,
            volume_snapshot: None,
        }
    }

    fn bonded_to(mut self, primary: &str, channel: &'static str) -> Self {
        self.bond = Some(Bond { primary: primary.to_owned(), channel });
        self
    }

    pub fn is_primary(&self) -> bool {
        self.bond.is_none()
    }

    pub fn location(&self) -> String {
        format!("http://{}/xml/device_description.xml", self.address)
    }

    pub fn queue_uri(&self) -> String {
        format!("x-rincon-queue:{}#0", self.id)
    }

    pub fn plays_queue(&self) -> bool {
        self.transport.uri == self.queue_uri()
    }

    /// Satellites offer no playback, group volume or music.
    pub(crate) fn services(&self) -> Vec<&'static str> {
        let mut services =
            vec!["DeviceProperties", "RenderingControl", "ZoneGroupTopology", "GroupManagement"];
        let satellite = self.bond.as_ref().is_some_and(|b| b.channel != "RF");
        if !satellite {
            services.extend([
                "AVTransport",
                "AlarmClock",
                "ContentDirectory",
                "GroupRenderingControl",
                "MusicServices",
                "Queue",
                "SystemProperties",
            ]);
            if self.model.line_in || self.model.soundbar {
                services.push("AudioIn");
            }
            if self.model.soundbar {
                services.push("HTControl");
            }
        }
        services
    }
}

impl Household {
    /// Looks up a player that must exist: a miss is a mistake in the test.
    pub fn player(&self, id: &str) -> &Player {
        self.find(id).unwrap_or_else(|| panic!("no player {id}"))
    }

    pub fn player_mut(&mut self, id: &str) -> &mut Player {
        let found = self.players.iter_mut().find(|p| p.id == id);
        found.unwrap_or_else(|| panic!("no player {id}"))
    }

    pub fn find(&self, id: &str) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    /// The primary player of a room, by name.
    pub fn primary(&self, room: &str) -> &Player {
        let found = self.players.iter().find(|p| p.is_primary() && p.name == room);
        found.unwrap_or_else(|| panic!("no room {room}"))
    }

    pub fn primary_mut(&mut self, room: &str) -> &mut Player {
        let id = self.primary(room).id.clone();
        self.player_mut(&id)
    }

    pub fn group_of(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.members.iter().any(|m| m == id))
    }

    pub fn is_coordinator(&self, id: &str) -> bool {
        self.groups.iter().any(|g| g.coordinator == id)
    }

    /// Room names of the group a room is in, its coordinator first.
    pub fn grouped_with(&self, room: &str) -> Vec<&str> {
        let group = self.group_of(&self.primary(room).id);
        let mut names: Vec<_> = group
            .map(|g| {
                let others = g.members.iter().filter(|m| **m != g.coordinator);
                std::iter::once(&g.coordinator).chain(others).collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
            .map(|id| self.player(id).name.as_str())
            .collect();
        names.dedup();
        names
    }

    /// Puts rooms in one group without any request. The first leads and keeps its music.
    pub fn group(&mut self, rooms: &[&str]) {
        let ids: Vec<_> = rooms.iter().map(|r| self.primary(r).id.clone()).collect();
        for id in &ids[1..] {
            self.join(id, &ids[0]);
        }
    }

    pub(crate) fn join(&mut self, id: &str, coordinator: &str) {
        self.leave(id);
        self.groups.retain(|g| g.members != [id]);
        let new_id = self.new_group_id(coordinator);
        if let Some(group) = self.groups.iter_mut().find(|g| g.coordinator == coordinator) {
            group.members.push(id.to_owned());
            group.id = new_id;
        }
        self.player_mut(id).transport =
            Transport { uri: format!("x-rincon:{coordinator}"), ..Transport::default() };
    }

    /// Puts a player on its own. If it led the group, the next member takes over the music.
    pub(crate) fn leave(&mut self, id: &str) {
        let Some(group) = self.group_of(id).cloned() else { return };
        if group.members.len() == 1 {
            return;
        }
        if group.coordinator == id {
            let next = group.members.iter().find(|m| *m != id).cloned().unwrap_or_default();
            self.hand_over(id, &next);
        }
        let new_id = self.new_group_id(id);
        for group in &mut self.groups {
            group.members.retain(|m| m != id);
        }
        self.groups.push(Group {
            id: new_id,
            coordinator: id.to_owned(),
            members: vec![id.to_owned()],
        });
        self.player_mut(id).transport = Transport::default();
    }

    /// Makes `to` lead the group that `from` leads, with its music and queue.
    pub(crate) fn hand_over(&mut self, from: &str, to: &str) {
        let old = self.player_mut(from);
        let (mut transport, queue) =
            (std::mem::take(&mut old.transport), std::mem::take(&mut old.queue));
        let was_queue = transport.uri == old.queue_uri();
        old.transport.uri = format!("x-rincon:{to}");
        let new_id = self.new_group_id(to);
        let new = self.player_mut(to);
        if was_queue {
            transport.uri = new.queue_uri();
        }
        (new.transport, new.queue) = (transport, queue);
        new.queue_update_id += 1;
        if let Some(group) = self.groups.iter_mut().find(|g| g.coordinator == from) {
            group.coordinator = to.to_owned();
            group.id = new_id;
        }
    }

    /// A number below `limit`, from `scatter`. The same start gives the same numbers.
    pub(crate) fn random(&mut self, limit: usize) -> usize {
        self.scatter =
            self.scatter.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        usize::try_from(self.scatter >> 33).unwrap_or(0) % limit
    }

    fn new_group_id(&mut self, coordinator: &str) -> String {
        format!("{coordinator}:{}", self.new_id())
    }

    pub(crate) fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// The household in [`crate::rooms`], nothing grouped. The Workshop has a queue and is paused.
    pub fn standard() -> Self {
        use crate::rooms::*;
        let mut cinema = Player::new(1, CINEMA, &ARC_ULTRA);
        cinema.eq.extend([
            ("AudioDelay", 0),
            ("DialogLevel", 0),
            ("HeightChannelLevel", 0),
            ("MusicSurroundLevel", 0),
            ("NightMode", 0),
            ("SpeechEnhanceEnabled", 0),
            ("SubCrossover", 0),
            ("SubEnable", 1),
            ("SubGain", 0),
            ("SubPolarity", 0),
            ("SurroundEnable", 1),
            ("SurroundLevel", 0),
            ("SurroundMode", 1),
        ]);
        cinema.trueplay = Some(true);
        let mut greenhouse = Player::new(7, GREENHOUSE, &MOVE_2);
        greenhouse.battery = Some((80, false));
        let mut workshop = Player::new(8, WORKSHOP, &FIVE);
        workshop.queue = (1..=4).map(|n| track(n, "Q:0")).collect();
        workshop.transport = Transport {
            state: "PAUSED_PLAYBACK",
            uri: workshop.queue_uri(),
            track: 2,
            seconds: 65,
            ..Transport::default()
        };

        let (cinema_id, observatory) = (cinema.id.clone(), Player::new(5, OBSERVATORY, &ONE));
        let observatory_id = observatory.id.clone();
        let players = vec![
            cinema,
            Player::new(2, CINEMA, &ERA_100).bonded_to(&cinema_id, "LR"),
            Player::new(3, CINEMA, &ERA_100).bonded_to(&cinema_id, "RR"),
            Player::new(4, CINEMA, &SUB).bonded_to(&cinema_id, "SW"),
            observatory,
            Player::new(6, OBSERVATORY, &ONE).bonded_to(&observatory_id, "RF"),
            greenhouse,
            workshop,
            Player::new(9, BOATHOUSE, &ERA_100),
            Player::new(10, LIGHTHOUSE, &ERA_100),
        ];
        let groups = players
            .iter()
            .filter(|p| p.is_primary())
            .map(|p| Group {
                id: format!("{}:1", p.id),
                coordinator: p.id.clone(),
                members: vec![p.id.clone()],
            })
            .collect();

        Self {
            players,
            groups,
            entries: entries(),
            alarms: Vec::new(),
            update_id: 1,
            time_zone: "8".to_owned(),
            adjust_dst: "1".to_owned(),
            time_format: "12H".to_owned(),
            date_format: "MDY".to_owned(),
            newer_software: None,
            indexing: false,
            next_id: 100,
            favorite_lag: 2,
            unlisted: Vec::new(),
            save_drops: 0,
            scatter: 1,
        }
    }
}

fn track(number: u32, parent: &str) -> Entry {
    Entry {
        id: format!("{parent}/{number}"),
        parent: parent.to_owned(),
        title: format!("Track {number}"),
        class: "object.item.audioItem.musicTrack".to_owned(),
        creator: Some("The Placeholders".to_owned()),
        album: Some("Test & Measure".to_owned()),
        uri: Some(format!("x-file-cifs://nas/music/{number}.flac")),
        duration: Some(format!("0:03:{number:02}")),
        ..Entry::default()
    }
}

fn entries() -> Vec<Entry> {
    let folder = |id: &str, parent: &str, title: &str, class: &str| Entry {
        id: id.to_owned(),
        parent: parent.to_owned(),
        container: true,
        title: title.to_owned(),
        class: class.to_owned(),
        ..Entry::default()
    };
    let playlist = "object.container.playlistContainer";
    let mut entries = vec![
        Entry {
            uri: Some("file:///jffs/settings/savedqueues.rsq#1".to_owned()),
            ..folder("SQ:1", "SQ:", "Morning", playlist)
        },
        Entry {
            id: "FV:2/1".to_owned(),
            parent: "FV:2".to_owned(),
            title: "Placeholder Radio".to_owned(),
            class: "object.itemobject.item.sonos-favorite".to_owned(),
            uri: Some("x-rincon-mp3radio://radio.example.com/live".to_owned()),
            metadata: Some(radio_metadata("Placeholder Radio")),
            ..Entry::default()
        },
        Entry {
            id: "R:0/0/1".to_owned(),
            parent: "R:0/0".to_owned(),
            title: "Example FM".to_owned(),
            class: "object.item.audioItem.audioBroadcast".to_owned(),
            uri: Some("x-rincon-mp3radio://radio.example.com/fm".to_owned()),
            ..Entry::default()
        },
        folder("S://nas/music", "S:", "//nas/music", "object.container"),
        folder("A:ARTIST", "A:", "Artists", playlist),
        folder("A:ALBUMARTIST", "A:", "Album Artists", playlist),
        folder("A:ALBUM", "A:", "Albums", playlist),
        folder("A:GENRE", "A:", "Genres", playlist),
        folder("A:COMPOSER", "A:", "Composers", playlist),
        folder("A:TRACKS", "A:", "Tracks", playlist),
        folder("A:PLAYLISTS", "A:", "Playlists", playlist),
        folder(
            "A:ARTIST/The%20Placeholders",
            "A:ARTIST",
            "The Placeholders",
            "object.container.person.musicArtist",
        ),
        folder(
            "A:ALBUM/Test%20%26%20Measure",
            "A:ALBUM",
            "Test & Measure",
            "object.container.album.musicAlbum",
        ),
    ];
    entries.extend((1..=2).map(|n| track(n, "SQ:1")));
    entries.extend((1..=4).map(|n| track(n, "A:ALBUM/Test%20%26%20Measure")));
    entries.extend((1..=4).map(|n| track(n, "A:TRACKS")));
    entries
}

fn radio_metadata(title: &str) -> String {
    didl(&[&Entry {
        id: "R:0/0/0".to_owned(),
        parent: "R:0/0".to_owned(),
        title: title.to_owned(),
        class: "object.item.audioItem.audioBroadcast".to_owned(),
        ..Entry::default()
    }])
}

/// Entries as a DIDL-Lite document.
pub(crate) fn didl(entries: &[&Entry]) -> String {
    let element = |name: &str, value: &Option<String>| {
        value.as_ref().map_or_else(String::new, |v| format!("<{name}>{}</{name}>", escape(v)))
    };
    let items: String = entries
        .iter()
        .map(|e| {
            let tag = if e.container { "container" } else { "item" };
            let duration = e
                .duration
                .as_ref()
                .map_or_else(String::new, |d| format!(" duration=\"{}\"", escape(d)));
            let res = e.uri.as_ref().map_or_else(String::new, |uri| {
                let scheme = uri.split(':').next().unwrap_or_default();
                format!("<res protocolInfo=\"{scheme}:*:*:*\"{duration}>{}</res>", escape(uri))
            });
            // Real speakers name art for music files. They name none for radio.
            let file = e.uri.as_deref().filter(|uri| uri.starts_with("x-file-cifs:"));
            let art = file.map(|uri| format!("/getaa?s=1&u={}", percent(uri)));
            [
                format!(
                    "<{tag} id=\"{}\" parentID=\"{}\" restricted=\"true\">",
                    escape(&e.id),
                    escape(&e.parent)
                ),
                res,
                format!("<dc:title>{}</dc:title>", escape(&e.title)),
                format!("<upnp:class>{}</upnp:class>", escape(&e.class)),
                element("dc:creator", &e.creator),
                element("upnp:album", &e.album),
                element("upnp:albumArtURI", &art),
                element("r:description", &e.description),
                element("r:resMD", &e.metadata),
                format!("</{tag}>"),
            ]
            .concat()
        })
        .collect();
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" xmlns:r=\"urn:schemas-rinconnetworks-com:metadata-1-0/\" xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\">{items}</DIDL-Lite>"
    )
}

/// A URI as it stands inside the query of another one.
fn percent(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes()
        .map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02x}") })
        .collect()
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
