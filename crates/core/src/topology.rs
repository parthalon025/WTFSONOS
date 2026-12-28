//! Which speakers exist, how they are bonded into rooms, and how rooms are grouped.

use std::net::{IpAddr, SocketAddr};

use crate::{
    error::{Error, Result},
    types::{ConnectionKind, GroupId, MicrophoneState, PlayerId, PlayerRole, RoomId},
};

pub const SONOS_PORT: u16 = 1400;

/// A parsed `ZoneGroupState`. Satellites and the second half of a pair are folded into their room.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Topology {
    pub groups: Vec<ZoneGroup>,
    /// Hidden players that belong to no room, such as a Sub that is not bonded.
    pub spare: Vec<ZonePlayer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZoneGroup {
    pub id: GroupId,
    /// The coordinator is first.
    pub rooms: Vec<Zone>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub id: RoomId,
    pub name: String,
    /// The primary player is first.
    pub players: Vec<ZonePlayer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZonePlayer {
    pub id: PlayerId,
    pub address: SocketAddr,
    pub role: PlayerRole,
    pub connection: ConnectionKind,
    pub microphone: MicrophoneState,
}

impl ZoneGroup {
    pub fn coordinator(&self) -> &Zone {
        &self.rooms[0]
    }
}

impl Zone {
    pub fn primary(&self) -> &ZonePlayer {
        &self.players[0]
    }
}

impl Topology {
    pub fn rooms(&self) -> impl Iterator<Item = &Zone> {
        self.groups.iter().flat_map(|g| &g.rooms)
    }

    pub fn players(&self) -> impl Iterator<Item = &ZonePlayer> {
        self.rooms().flat_map(|r| &r.players).chain(&self.spare)
    }

    pub fn room(&self, id: &RoomId) -> Result<&Zone> {
        self.rooms().find(|r| r.id == *id).ok_or(Error::RoomNotFound)
    }

    pub fn group_of(&self, id: &RoomId) -> Result<&ZoneGroup> {
        self.groups.iter().find(|g| g.rooms.iter().any(|r| r.id == *id)).ok_or(Error::RoomNotFound)
    }

    /// The room a person or an assistant names: a room's id or name, or a group's id or name,
    /// which stands for its coordinator. A group's name is its rooms' names joined with " + ".
    /// Names ignore case. It never reads `target` as an address.
    pub fn named(&self, target: &str) -> Result<RoomId> {
        let target = target.trim();
        if let Some(room) = self.rooms().find(|r| r.id.as_str() == target) {
            return Ok(room.id.clone());
        }
        if let Some(group) = self.groups.iter().find(|g| g.id.as_str() == target) {
            return Ok(group.coordinator().id.clone());
        }
        let wanted = target.to_lowercase();
        let mut rooms = self.rooms().filter(|r| r.name.to_lowercase() == wanted);
        match (rooms.next(), rooms.next()) {
            (Some(room), None) => return Ok(room.id.clone()),
            (Some(_), Some(_)) => {
                let message = "Two rooms share that name. Use the room's id.";
                return Err(Error::InvalidInput(message.to_owned()));
            }
            _ => {}
        }
        let mut parts: Vec<_> = wanted.split(" + ").collect();
        parts.sort_unstable();
        let group = self.groups.iter().filter(|g| g.rooms.len() > 1).find(|g| {
            let mut names: Vec<_> = g.rooms.iter().map(|r| r.name.to_lowercase()).collect();
            names.sort_unstable();
            names == parts
        });
        if let Some(group) = group {
            return Ok(group.coordinator().id.clone());
        }
        let mut names: Vec<_> = self.rooms().map(|r| r.name.as_str()).collect();
        names.sort_unstable();
        Err(Error::InvalidInput(format!(
            "No room or group has that name. The rooms are: {}.",
            names.join(", ")
        )))
    }

    pub fn player(&self, id: &PlayerId) -> Result<&ZonePlayer> {
        self.players().find(|p| p.id == *id).ok_or(Error::RoomNotFound)
    }

    /// Refuses a system with a speaker outside the local network. Anything on the network can answer
    /// a search, and must not be able to send this app's requests somewhere else.
    pub fn on_this_network(self) -> Result<Self> {
        let here = |p: &ZonePlayer| is_local(p.address.ip(), crate::loopback_only());
        if self.players().all(here) {
            Ok(self)
        } else {
            Err(Error::BadResponse("ZoneGroupState, a speaker outside your network".to_owned()))
        }
    }

    /// Parses the `ZoneGroupState` argument of `GetZoneGroupState`.
    pub fn parse(xml: &str) -> Result<Self> {
        let bad = |what: &str| Error::BadResponse(format!("ZoneGroupState, {what}"));
        let document = roxmltree::Document::parse(xml).map_err(|e| bad(&e.to_string()))?;
        let mut topology = Self::default();

        for group in document.descendants().filter(|n| n.has_tag_name("ZoneGroup")) {
            let coordinator = group.attribute("Coordinator").unwrap_or_default();
            let members: Vec<_> =
                group.children().filter(|n| n.has_tag_name("ZoneGroupMember")).collect();
            let (hidden, visible): (Vec<_>, Vec<_>) =
                members.into_iter().partition(|m| m.attribute("Invisible") == Some("1"));

            let mut rooms = Vec::new();
            for member in visible {
                let primary = player(member, PlayerRole::Primary)?;
                let mut players = vec![primary];
                for satellite in member.children().filter(|n| n.has_tag_name("Satellite")) {
                    let map = member
                        .attribute("HTSatChanMapSet")
                        .or_else(|| satellite.attribute("HTSatChanMapSet"));
                    let role = role_in(map, satellite.attribute("UUID"));
                    players.push(player(satellite, role)?);
                }
                rooms.push(Zone {
                    id: RoomId::from(&players[0].id),
                    name: member.attribute("ZoneName").unwrap_or_default().to_owned(),
                    players,
                });
            }
            for member in hidden {
                let map = member.attribute("ChannelMapSet");
                let bonded = player(member, role_in(map, member.attribute("UUID")))?;
                let room =
                    rooms.iter_mut().find(|r| channel_map(map).any(|(id, _)| id == r.id.as_str()));
                match room {
                    Some(room) => room.players.push(bonded),
                    None => topology.spare.push(bonded),
                }
            }

            rooms.sort_by_key(|r| r.id.as_str() != coordinator);
            if rooms.first().is_some_and(|r| r.id.as_str() == coordinator) {
                let id = GroupId::from(group.attribute("ID").unwrap_or(coordinator));
                topology.groups.push(ZoneGroup { id, rooms });
            }
        }
        if topology.groups.is_empty() {
            return Err(bad("no rooms"));
        }
        Ok(topology)
    }
}

fn player(node: roxmltree::Node<'_, '_>, role: PlayerRole) -> Result<ZonePlayer> {
    let id = node.attribute("UUID").filter(|id| !id.is_empty());
    let address = node.attribute("Location").and_then(address_in_url);
    match (id, address) {
        (Some(id), Some(address)) => {
            let connection = match node.attribute("EthLink") {
                Some("1") => ConnectionKind::Wired,
                Some("0") => ConnectionKind::Wireless,
                _ => ConnectionKind::Unknown,
            };
            // As in SoCo: without a voice service there is no microphone to speak of.
            let voice = node.attribute("VoiceConfigState").is_some_and(|state| state != "0");
            let microphone = match node.attribute("MicEnabled") {
                Some("1") if voice => MicrophoneState::On,
                Some("0") if voice => MicrophoneState::Off,
                _ => MicrophoneState::None,
            };
            let id = PlayerId::from(id);
            Ok(ZonePlayer { id, address, role, connection, microphone })
        }
        _ => Err(Error::BadResponse("ZoneGroupState, a speaker without an id or address".into())),
    }
}

/// `http://<address>:<port>/…` to an address. Speakers always give a numeric address.
pub fn address_in_url(url: &str) -> Option<SocketAddr> {
    let host = url.strip_prefix("http://")?.split('/').next()?;
    host.parse().ok().or_else(|| Some(SocketAddr::new(host.parse().ok()?, SONOS_PORT)))
}

/// The private and link-local addresses speakers get. This PC itself counts in development builds.
fn is_local(address: IpAddr, development: bool) -> bool {
    match address {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_link_local() || (development && v4.is_loopback())
        }
        IpAddr::V6(_) => false,
    }
}

/// Splits `<id>:LF,RF;<id>:SW` into ids and channels.
fn channel_map(map: Option<&str>) -> impl Iterator<Item = (&str, &str)> {
    map.unwrap_or_default().split(';').filter_map(|entry| entry.split_once(':'))
}

fn role_in(map: Option<&str>, id: Option<&str>) -> PlayerRole {
    let channels = channel_map(map).find(|(entry, _)| Some(*entry) == id).map(|(_, c)| c);
    match channels.and_then(|c| c.split(',').next()) {
        Some("RF") => PlayerRole::PairRight,
        Some("LR") => PlayerRole::SurroundLeft,
        Some("RR") => PlayerRole::SurroundRight,
        Some("SW") => PlayerRole::Sub,
        _ => PlayerRole::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: &str = r#"<ZoneGroupState><ZoneGroups>
      <ZoneGroup Coordinator="B" ID="B:7">
        <ZoneGroupMember UUID="A" Location="http://192.0.2.1:1400/xml/device_description.xml" ZoneName="Den &amp; Bar"
          HTSatChanMapSet="A:LF,RF;S:SW;L:LR;R:RR">
          <Satellite UUID="S" Location="http://192.0.2.2:1400/xml/device_description.xml" Invisible="1"/>
          <Satellite UUID="L" Location="http://192.0.2.3:1400/xml/device_description.xml" Invisible="1"/>
          <Satellite UUID="R" Location="http://192.0.2.4:1400/xml/device_description.xml" Invisible="1"/>
        </ZoneGroupMember>
        <ZoneGroupMember UUID="B" Location="http://192.0.2.5:4567/xml/device_description.xml" ZoneName="Loft" ChannelMapSet="B:LF,LF;C:RF,RF"/>
        <ZoneGroupMember UUID="C" Location="http://192.0.2.6:1400/xml/device_description.xml" ZoneName="Loft" Invisible="1" ChannelMapSet="B:LF,LF;C:RF,RF"/>
      </ZoneGroup>
      <ZoneGroup Coordinator="X" ID="X:1">
        <ZoneGroupMember UUID="X" Location="http://192.0.2.7:1400/xml/device_description.xml" ZoneName="Sub" Invisible="1"/>
      </ZoneGroup>
    </ZoneGroups><VanishedDevices/></ZoneGroupState>"#;

    #[test]
    fn bonded_speakers_become_one_room_and_the_coordinator_is_first() {
        let topology = Topology::parse(STATE).unwrap();
        assert_eq!(topology.groups.len(), 1);
        let group = &topology.groups[0];
        assert_eq!(group.coordinator().name, "Loft");
        assert_eq!(group.coordinator().primary().address.port(), 4567);
        let roles = |zone: &Zone| zone.players.iter().map(|p| p.role).collect::<Vec<_>>();
        assert_eq!(roles(&group.rooms[0]), [PlayerRole::Primary, PlayerRole::PairRight]);
        assert_eq!(group.rooms[1].name, "Den & Bar");
        assert_eq!(
            roles(&group.rooms[1]),
            [
                PlayerRole::Primary,
                PlayerRole::Sub,
                PlayerRole::SurroundLeft,
                PlayerRole::SurroundRight
            ]
        );
    }

    #[test]
    fn a_hidden_player_without_a_room_is_spare() {
        let topology = Topology::parse(STATE).unwrap();
        assert_eq!(topology.spare.len(), 1);
        assert!(topology.room(&"X".into()).is_err());
    }

    #[test]
    fn a_speaker_outside_the_network_is_refused() {
        use std::net::Ipv4Addr;
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        for address in [v4(10, 1, 2, 3), v4(172, 16, 0, 9), v4(192, 168, 1, 2), v4(169, 254, 1, 1)]
        {
            assert!(is_local(address, false), "{address}");
        }
        assert!(!is_local(v4(127, 0, 0, 1), false) && is_local(v4(127, 0, 0, 1), true));
        for address in [v4(93, 184, 216, 34), v4(172, 32, 0, 1), v4(100, 64, 0, 1), v4(0, 0, 0, 0)]
        {
            assert!(!is_local(address, true), "{address}");
        }
        // The addresses in `STATE` belong to nobody's home.
        assert!(Topology::parse(STATE).unwrap().on_this_network().is_err());
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(Topology::parse("<ZoneGroupState/>").is_err());
        assert!(Topology::parse("nonsense").is_err());
    }
}
