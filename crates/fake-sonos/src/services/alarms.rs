use std::collections::BTreeMap;

use super::{Answer, INVALID_ACTION, INVALID_ARGS, NOT_COORDINATOR};
use crate::{
    Request,
    state::{Alarm, Household, escape},
};

const ALREADY_EXISTS: u16 = 801;
const NO_SUCH_ALARM: u16 = 800;
const TRANSITION_UNAVAILABLE: u16 = 701;

/// Argument of `CreateAlarm`, and the attribute `ListAlarms` gives it back as.
const FIELDS: [(&str, &str); 10] = [
    ("StartLocalTime", "StartTime"),
    ("Duration", "Duration"),
    ("Recurrence", "Recurrence"),
    ("Enabled", "Enabled"),
    ("RoomUUID", "RoomUUID"),
    ("ProgramURI", "ProgramURI"),
    ("ProgramMetaData", "ProgramMetaData"),
    ("PlayMode", "PlayMode"),
    ("Volume", "Volume"),
    ("IncludeLinkedZones", "IncludeLinkedZones"),
];

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    match r.action.as_str() {
        // An AVTransport action. The fake has no ringing alarm: a playing group stands for one.
        "SnoozeAlarm" => {
            if !h.is_coordinator(&r.player) {
                return Err(NOT_COORDINATOR);
            }
            r.need("Duration")?;
            if h.player(&r.player).transport.state != "PLAYING" {
                return Err(TRANSITION_UNAVAILABLE);
            }
            Ok(vec![])
        }
        "ListAlarms" => {
            let alarms: String = h.alarms.iter().map(describe).collect();
            Ok(vec![
                ("CurrentAlarmList", format!("<Alarms>{alarms}</Alarms>")),
                ("CurrentAlarmListVersion", format!("RINCON_FAKE:{}", h.next_id)),
            ])
        }
        "CreateAlarm" => {
            let fields = fields(h, r, None)?;
            let id = h.new_id();
            h.alarms.push(Alarm { id, fields });
            Ok(vec![("AssignedID", id.to_string())])
        }
        "UpdateAlarm" => {
            let id = r.number("ID")?;
            let fields = fields(h, r, Some(id))?;
            h.alarms.iter_mut().find(|a| a.id == id).ok_or(NO_SUCH_ALARM)?.fields = fields;
            Ok(vec![])
        }
        "DestroyAlarm" => {
            let id: u32 = r.number("ID")?;
            let before = h.alarms.len();
            h.alarms.retain(|a| a.id != id);
            if h.alarms.len() == before { Err(NO_SUCH_ALARM) } else { Ok(vec![]) }
        }
        "GetTimeZone" => {
            Ok(vec![("Index", h.time_zone.clone()), ("AutoAdjustDst", h.adjust_dst.clone())])
        }
        "SetTimeZone" => {
            h.time_zone = r.number::<u8>("Index")?.to_string();
            r.need("AutoAdjustDst")?.clone_into(&mut h.adjust_dst);
            Ok(vec![])
        }
        "GetFormat" => Ok(vec![
            ("CurrentTimeFormat", h.time_format.clone()),
            ("CurrentDateFormat", h.date_format.clone()),
        ]),
        "SetFormat" => {
            r.need("DesiredTimeFormat")?.clone_into(&mut h.time_format);
            r.need("DesiredDateFormat")?.clone_into(&mut h.date_format);
            Ok(vec![])
        }
        _ => Err(INVALID_ACTION),
    }
}

fn fields(
    h: &Household,
    r: &Request,
    replaces: Option<u32>,
) -> Result<BTreeMap<String, String>, u16> {
    let fields: BTreeMap<_, _> = FIELDS
        .iter()
        .map(|(argument, _)| Ok(((*argument).to_owned(), r.need(argument)?.to_owned())))
        .collect::<Result<_, u16>>()?;
    if h.find(&fields["RoomUUID"]).is_none() || fields["Volume"].parse::<u8>().is_err() {
        return Err(INVALID_ARGS);
    }
    let same = |a: &Alarm| {
        Some(a.id) != replaces
            && ["RoomUUID", "StartLocalTime", "Recurrence"]
                .iter()
                .all(|f| a.fields[*f] == fields[*f])
    };
    if h.alarms.iter().any(same) { Err(ALREADY_EXISTS) } else { Ok(fields) }
}

fn describe(alarm: &Alarm) -> String {
    let attributes: String = FIELDS
        .iter()
        .map(|(argument, attribute)| {
            let value = alarm.fields.get(*argument).map_or("", String::as_str);
            format!(" {attribute}=\"{}\"", escape(value))
        })
        .collect();
    format!("<Alarm ID=\"{}\"{attributes}/>", alarm.id)
}
