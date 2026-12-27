//! DeviceProperties, AudioIn and HTControl.

use super::{Answer, INVALID_ACTION, INVALID_ARGS, bit, on_off};
use crate::{
    Request,
    state::{Bond, Household},
};

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    let id = r.player.as_str();
    let one = |name, value: String| Ok(vec![(name, value)]);
    let done = Ok(vec![]);
    if let Some(answer) = bonding(h, r) {
        return answer;
    }
    if r.action == "SetZoneAttributes" {
        let name = r.need("DesiredZoneName")?.to_owned();
        for argument in ["DesiredIcon", "DesiredConfiguration", "DesiredTargetRoomName"] {
            r.need(argument)?;
        }
        let bonded = |b: &Option<Bond>| b.as_ref().is_some_and(|b| b.primary == id);
        for player in h.players.iter_mut().filter(|p| p.id == id || bonded(&p.bond)) {
            player.name.clone_from(&name);
        }
        return done;
    }

    let p = h.player_mut(id);
    match r.action.as_str() {
        "GetZoneAttributes" => Ok(vec![
            ("CurrentZoneName", p.name.clone()),
            ("CurrentIcon", String::new()),
            ("CurrentConfiguration", "1".to_owned()),
            ("CurrentTargetRoomName", String::new()),
        ]),
        "GetZoneInfo" => Ok(vec![
            ("SerialNumber", format!("FAKE-{}", p.address.port())),
            ("SoftwareVersion", "99.9-99999".to_owned()),
            ("DisplaySoftwareVersion", "99.9".to_owned()),
            ("HardwareVersion", "1.0.0.0-1.0".to_owned()),
            ("IPAddress", p.address.ip().to_string()),
            ("MACAddress", "FA:KE:00:00:00:01".to_owned()),
            ("CopyrightInfo", String::new()),
            ("ExtraInfo", String::new()),
            ("HTAudioIn", "0".to_owned()),
            ("Flags", "0".to_owned()),
        ]),
        "GetLEDState" => one("CurrentLEDState", on_off(p.status_light)),
        "SetLEDState" => {
            p.status_light = switch(r, "DesiredLEDState")?;
            done
        }
        "GetButtonLockState" => one("CurrentButtonLockState", on_off(p.touch_lock)),
        "SetButtonLockState" => {
            p.touch_lock = switch(r, "DesiredButtonLockState")?;
            done
        }
        action if action.contains("Autoplay") => {
            let source = r.need("Source")?;
            if !["TV", "Line"].contains(&source) {
                return Err(INVALID_ARGS);
            }
            let entry = p
                .autoplay
                .entry(source.to_owned())
                .or_insert_with(|| (r.player.clone(), 25, false, true));
            match action {
                "GetAutoplayRoomUUID" => return one("RoomUUID", entry.0.clone()),
                "GetAutoplayVolume" => return one("CurrentVolume", entry.1.to_string()),
                "GetUseAutoplayVolume" => return one("UseVolume", bit(entry.2)),
                "GetAutoplayLinkedZones" => return one("IncludeLinkedZones", bit(entry.3)),
                "SetAutoplayRoomUUID" => r.need("RoomUUID")?.clone_into(&mut entry.0),
                "SetAutoplayVolume" => entry.1 = r.number("Volume")?,
                "SetUseAutoplayVolume" => entry.2 = r.flag("UseVolume")?,
                "SetAutoplayLinkedZones" => entry.3 = r.flag("IncludeLinkedZones")?,
                _ => return Err(INVALID_ACTION),
            }
            done
        }
        "GetAudioInputAttributes" => Ok(vec![
            ("CurrentName", p.line_in_name.clone()),
            ("CurrentIcon", "AudioComponent".to_owned()),
        ]),
        "SetAudioInputAttributes" => {
            r.need("DesiredIcon")?;
            r.need("DesiredName")?.clone_into(&mut p.line_in_name);
            done
        }
        "GetLineInLevel" => Ok(vec![
            ("CurrentLeftLineInLevel", p.line_in_level.0.to_string()),
            ("CurrentRightLineInLevel", p.line_in_level.1.to_string()),
        ]),
        "SetLineInLevel" => {
            let side = |name| r.number_in(name, 0, 12).map(|v| u8::try_from(v).unwrap_or(0));
            p.line_in_level = (side("DesiredLeftLineInLevel")?, side("DesiredRightLineInLevel")?);
            done
        }
        "GetIRRepeaterState" => one("CurrentIRRepeaterState", p.ir_repeater.clone()),
        "SetIRRepeaterState" => {
            p.ir_repeater = on_off(switch(r, "DesiredIRRepeaterState")?);
            done
        }
        "GetLEDFeedbackState" => one("LEDFeedbackState", p.ir_feedback.clone()),
        "SetLEDFeedbackState" => {
            p.ir_feedback = on_off(switch(r, "LEDFeedbackState")?);
            done
        }
        _ => Err(INVALID_ACTION),
    }
}

fn switch(r: &Request, name: &str) -> Result<bool, u16> {
    match r.need(name)? {
        "On" => Ok(true),
        "Off" => Ok(false),
        _ => Err(INVALID_ARGS),
    }
}

fn bonding(h: &mut Household, r: &Request) -> Option<Answer> {
    let (argument, theater) = match r.action.as_str() {
        "AddBondedZones" => ("ChannelMapSet", false),
        "AddHTSatellite" => ("HTSatChanMapSet", true),
        "RemoveBondedZones" => {
            if let Err(code) = r.need("ChannelMapSet").and(r.need("KeepGrouped")) {
                return Some(Err(code));
            }
            let right = h.players.iter().find(|p| is_bonded(&p.bond, &r.player, Some("RF")));
            return Some(separate(h, right.map(|p| p.id.clone())));
        }
        "RemoveHTSatellite" => {
            let satellite = match r.need("SatRoomUUID") {
                Ok(id) => id.to_owned(),
                Err(code) => return Some(Err(code)),
            };
            let bonded = h.find(&satellite).is_some_and(|p| is_bonded(&p.bond, &r.player, None));
            return Some(separate(h, bonded.then_some(satellite)));
        }
        _ => return None,
    };
    Some(r.need(argument).and_then(|map| bond(h, r, map, theater)))
}

fn bond(h: &mut Household, r: &Request, map: &str, theater: bool) -> Answer {
    let entries: Vec<_> = map.split(';').filter_map(|e| e.split_once(':')).collect();
    let first = if theater { "LF,RF" } else { "LF,LF" };
    if entries.first() != Some(&(r.player.as_str(), first)) || entries.len() < 2 {
        return Err(INVALID_ARGS);
    }
    let mut bonds = Vec::new();
    for (id, channels) in &entries[1..] {
        let channel = match (theater, *channels) {
            (true, "LR") => "LR",
            (true, "RR") => "RR",
            (true, "SW") => "SW",
            (false, "RF,RF") => "RF",
            _ => return Err(INVALID_ARGS),
        };
        let speaker = h.find(id).ok_or(INVALID_ARGS)?;
        let wrong_model = !theater && speaker.model != h.player(&r.player).model;
        if wrong_model || (theater && !h.player(&r.player).model.soundbar && channel != "SW") {
            return Err(INVALID_ARGS);
        }
        bonds.push(((*id).to_owned(), channel));
    }
    let name = h.player(&r.player).name.clone();
    for (id, channel) in bonds {
        h.leave(&id);
        h.groups.retain(|g| g.coordinator != id);
        let speaker = h.player_mut(&id);
        speaker.bond = Some(Bond { primary: r.player.clone(), channel });
        speaker.name.clone_from(&name);
    }
    Ok(vec![])
}

fn is_bonded(bond: &Option<Bond>, primary: &str, channel: Option<&str>) -> bool {
    bond.as_ref().is_some_and(|b| b.primary == primary && channel.is_none_or(|c| b.channel == c))
}

fn separate(h: &mut Household, id: Option<String>) -> Answer {
    let id = id.ok_or(INVALID_ARGS)?;
    let number = h.new_id();
    let speaker = h.player_mut(&id);
    speaker.bond = None;
    speaker.name = format!("{} {number}", speaker.name);
    h.groups.push(crate::state::Group {
        id: format!("{id}:{number}"),
        coordinator: id.clone(),
        members: vec![id],
    });
    Ok(vec![])
}
