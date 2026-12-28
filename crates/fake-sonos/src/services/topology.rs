use super::{Answer, INVALID_ACTION};
use crate::{
    Request,
    state::{Household, Player, escape},
};

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    match r.action.as_str() {
        "GetZoneGroupState" => Ok(vec![("ZoneGroupState", state(h))]),
        "CheckForUpdate" => {
            r.need("UpdateType")?;
            r.need("CachedOnly")?;
            r.need("Version")?;
            let item = h.newer_software.as_ref().map_or_else(String::new, |version| {
                format!(
                    "<UpdateItem xmlns=\"urn:schemas-rinconnetworks-com:update-1-0\" Type=\"Software\" Version=\"{}\" UpdateURL=\"http://update.example.com/\" DownloadSize=\"0\" ManifestURL=\"\"/>",
                    escape(version)
                )
            });
            Ok(vec![("UpdateItem", item)])
        }
        _ => Err(INVALID_ACTION),
    }
}

fn state(h: &Household) -> String {
    let groups: String = h
        .groups
        .iter()
        .map(|group| {
            let members: String = group.members.iter().map(|id| member(h, h.player(id))).collect();
            format!(
                "<ZoneGroup Coordinator=\"{}\" ID=\"{}\">{members}</ZoneGroup>",
                group.coordinator, group.id
            )
        })
        .collect();
    format!(
        "<ZoneGroupState><ZoneGroups>{groups}</ZoneGroups><VanishedDevices></VanishedDevices></ZoneGroupState>"
    )
}

fn member(h: &Household, primary: &Player) -> String {
    let bonded = |theater: bool| {
        h.players.iter().filter(move |p| {
            p.bond
                .as_ref()
                .is_some_and(|b| b.primary == primary.id && (b.channel != "RF") == theater)
        })
    };
    let channel = |p: &Player| p.bond.as_ref().map_or("", |b| b.channel);

    let satellites: Vec<_> = bonded(true).collect();
    let map: String = satellites.iter().map(|s| format!(";{}:{}", s.id, channel(s))).collect();
    let theater_map = if satellites.is_empty() {
        String::new()
    } else {
        format!(" HTSatChanMapSet=\"{}:LF,RF{map}\"", primary.id)
    };
    let satellites: String = satellites
        .iter()
        .map(|s| format!("<Satellite {}{theater_map} Invisible=\"1\"/>", attributes(s)))
        .collect();

    let mut pair_map = String::new();
    let mut hidden = String::new();
    if let Some(right) = bonded(false).next() {
        pair_map = format!(" ChannelMapSet=\"{}:LF,LF;{}:RF,RF\"", primary.id, right.id);
        hidden = format!("<ZoneGroupMember {}{pair_map} Invisible=\"1\"/>", attributes(right));
    }
    format!(
        "<ZoneGroupMember {}{theater_map}{pair_map}>{satellites}</ZoneGroupMember>{hidden}",
        attributes(primary)
    )
}

fn attributes(p: &Player) -> String {
    // The Arc Ultra has a voice assistant set up, and its microphone is on.
    let microphone =
        if p.model.number == "S45" { " VoiceConfigState=\"2\" MicEnabled=\"1\"" } else { "" };
    // A speaker that is no part of any room, such as a Sub that is not bonded, stays hidden.
    let hidden = if p.is_primary() && p.model.number == "S36" { " Invisible=\"1\"" } else { "" };
    format!(
        "UUID=\"{}\" Location=\"{}\" ZoneName=\"{}\" Icon=\"\" Configuration=\"1\" SoftwareVersion=\"99.9-99999\" BootSeq=\"1\" WirelessMode=\"1\" EthLink=\"0\"{microphone}{hidden}",
        p.id,
        p.location(),
        escape(&p.name)
    )
}
