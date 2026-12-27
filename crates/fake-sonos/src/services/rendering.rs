use super::{Answer, INVALID_ACTION, INVALID_ARGS, NOT_COORDINATOR, bit};
use crate::{Request, state::Household};

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    if r.service == "GroupRenderingControl" { group(h, r) } else { room(h, r) }
}

fn room(h: &mut Household, r: &Request) -> Answer {
    let p = h.player_mut(&r.player);
    let one = |name, value: String| Ok(vec![(name, value)]);
    let done = Ok(vec![]);
    match r.action.as_str() {
        "GetVolume" => {
            let volume = match r.need("Channel")? {
                "Master" => p.volume,
                "LF" => p.left,
                "RF" => p.right,
                _ => return Err(INVALID_ARGS),
            };
            one("CurrentVolume", volume.to_string())
        }
        "SetVolume" => {
            let level = level(r.number_in("DesiredVolume", 0, 100)?);
            match r.need("Channel")? {
                "Master" => p.volume = level,
                "LF" => p.left = level,
                "RF" => p.right = level,
                _ => return Err(INVALID_ARGS),
            }
            done
        }
        "SetRelativeVolume" => {
            r.need("Channel")?;
            p.volume = level(i32::from(p.volume) + r.number_in("Adjustment", -100, 100)?);
            one("NewVolume", p.volume.to_string())
        }
        "GetMute" => {
            r.need("Channel")?;
            one("CurrentMute", bit(p.muted))
        }
        "SetMute" => {
            r.need("Channel")?;
            p.muted = r.flag("DesiredMute")?;
            done
        }
        "GetBass" => one("CurrentBass", p.bass.to_string()),
        "GetTreble" => one("CurrentTreble", p.treble.to_string()),
        "SetBass" => {
            p.bass = small(r.number_in("DesiredBass", -10, 10)?);
            done
        }
        "SetTreble" => {
            p.treble = small(r.number_in("DesiredTreble", -10, 10)?);
            done
        }
        "GetLoudness" => {
            r.need("Channel")?;
            one("CurrentLoudness", bit(p.loudness))
        }
        "SetLoudness" => {
            r.need("Channel")?;
            p.loudness = r.flag("DesiredLoudness")?;
            done
        }
        "ResetBasicEQ" => {
            (p.bass, p.treble, p.loudness, p.left, p.right) = (0, 0, true, 100, 100);
            Ok(vec![
                ("Bass", "0".to_owned()),
                ("Treble", "0".to_owned()),
                ("Loudness", "1".to_owned()),
                ("LeftVolume", "100".to_owned()),
                ("RightVolume", "100".to_owned()),
            ])
        }
        "GetEQ" => {
            let value = p.eq.get(r.need("EQType")?).ok_or(INVALID_ARGS)?;
            one("CurrentValue", value.to_string())
        }
        "SetEQ" => {
            let kind = r.need("EQType")?;
            let range = match kind {
                "DialogLevel" => 0..=4,
                "SubGain" | "SurroundLevel" | "MusicSurroundLevel" => -15..=15,
                "HeightChannelLevel" => -10..=10,
                "SubCrossover" => 0..=110,
                "AudioDelay" => 0..=5,
                "VolumeScalingFactor" => 1..=100,
                _ => 0..=1,
            };
            let value: i32 = r.number("DesiredValue")?;
            let current = p.eq.get_mut(kind).filter(|_| range.contains(&value));
            *current.ok_or(INVALID_ARGS)? = value;
            done
        }
        "GetSupportsOutputFixed" => one("CurrentSupportsFixed", bit(p.model.line_in)),
        "GetOutputFixed" => one("CurrentFixed", bit(p.output_fixed)),
        "SetOutputFixed" if p.model.line_in => {
            p.output_fixed = r.flag("DesiredFixed")?;
            done
        }
        "GetRoomCalibrationStatus" => Ok(vec![
            ("RoomCalibrationEnabled", bit(p.trueplay == Some(true))),
            ("RoomCalibrationAvailable", bit(p.trueplay.is_some())),
        ]),
        "SetRoomCalibrationStatus" => {
            let on = r.flag("RoomCalibrationEnabled")?;
            *p.trueplay.as_mut().ok_or(INVALID_ARGS)? = on;
            done
        }
        _ => Err(INVALID_ACTION),
    }
}

fn group(h: &mut Household, r: &Request) -> Answer {
    let members = match h.group_of(&r.player) {
        Some(group) if group.coordinator == r.player => group.members.clone(),
        _ => return Err(NOT_COORDINATOR),
    };
    match r.action.as_str() {
        "SnapshotGroupVolume" => {
            let volumes = members.iter().map(|m| (m.clone(), h.player(m).volume)).collect();
            h.player_mut(&r.player).volume_snapshot = Some(volumes);
            Ok(vec![])
        }
        "GetGroupVolume" => Ok(vec![("CurrentVolume", average(h, &members).to_string())]),
        "SetGroupVolume" => {
            scale(h, r, &members, r.number_in("DesiredVolume", 0, 100)?);
            Ok(vec![])
        }
        "SetRelativeGroupVolume" => {
            let by = r.number_in("Adjustment", -100, 100)?;
            let to = average(h, &members) + by;
            scale(h, r, &members, to.clamp(0, 100));
            Ok(vec![("NewVolume", average(h, &members).to_string())])
        }
        "GetGroupMute" => Ok(vec![("CurrentMute", bit(members.iter().all(|m| h.player(m).muted)))]),
        "SetGroupMute" => {
            let muted = r.flag("DesiredMute")?;
            for member in &members {
                h.player_mut(member).muted = muted;
            }
            Ok(vec![])
        }
        _ => Err(INVALID_ACTION),
    }
}

/// Moves every member in proportion to the last snapshot, as speakers do. A loud member can end
/// up well above the group's own level.
fn scale(h: &mut Household, r: &Request, members: &[String], to: i32) {
    let snapshot = h.player(&r.player).volume_snapshot.clone().unwrap_or_default();
    let before: Vec<i32> = members
        .iter()
        .map(|m| i32::from(snapshot.get(m).copied().unwrap_or_else(|| h.player(m).volume)))
        .collect();
    let sum: i32 = before.iter().sum();
    let count = i32::try_from(members.len()).unwrap_or(1);
    for (member, volume) in members.iter().zip(before) {
        let new = if sum == 0 { to } else { volume * to * count / sum };
        h.player_mut(member).volume = level(new);
    }
}

fn average(h: &Household, members: &[String]) -> i32 {
    let sum: i32 = members.iter().map(|m| i32::from(h.player(m).volume)).sum();
    sum / i32::try_from(members.len()).unwrap_or(1).max(1)
}

fn level(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 100)).unwrap_or(0)
}

fn small(value: i32) -> i8 {
    i8::try_from(value).unwrap_or(0)
}
