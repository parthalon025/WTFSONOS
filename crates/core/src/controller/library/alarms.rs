use super::{
    items::{self, Playable},
    queue,
};
use crate::{
    controller::SonosController,
    didl,
    error::{Error, Result},
    household::To,
    soap::{Service, SoapResponse},
    types::{
        Alarm, AlarmId, AlarmSettings, Clock, DateOrder, ItemId, ItemKind, Recurrence, RepeatMode,
        RoomId,
    },
};

/// The sound built into every speaker.
const CHIME: &str = "x-rincon-buzzer:0";

/// The arguments of `CreateAlarm`, and the attribute `ListAlarms` gives each back as.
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

/// One alarm as the speakers store it: the values of `FIELDS`, in that order.
struct Stored {
    id: String,
    values: [String; 10],
}

impl Stored {
    fn value(&self, argument: &str) -> &str {
        let at = FIELDS.iter().position(|(a, _)| *a == argument);
        at.map_or("", |at| &self.values[at])
    }

    fn set(&mut self, argument: &str, value: &str) {
        for ((a, _), stored) in FIELDS.iter().zip(&mut self.values) {
            if *a == argument {
                value.clone_into(stored);
            }
        }
    }
}

async fn call(c: &SonosController, action: &str, args: &[(&str, &str)]) -> Result<SoapResponse> {
    c.household.call(To::Any, Service::AlarmClock, action, args).await
}

async fn stored(c: &SonosController) -> Result<Vec<Stored>> {
    let answer = call(c, "ListAlarms", &[]).await?;
    let xml = answer.text("CurrentAlarmList")?;
    let document = roxmltree::Document::parse(xml)
        .map_err(|e| Error::BadResponse(format!("the alarm list, {e}")))?;
    Ok(document
        .descendants()
        .filter(|n| n.has_tag_name("Alarm"))
        .filter_map(|node| {
            let id = node.attribute("ID")?.to_owned();
            let values =
                FIELDS.map(|(_, attribute)| node.attribute(attribute).unwrap_or("").to_owned());
            Some(Stored { id, values })
        })
        .collect())
}

async fn stored_alarm(c: &SonosController, id: &str) -> Result<Stored> {
    stored(c).await?.into_iter().find(|a| a.id == id).ok_or(Error::ItemNotFound)
}

fn title_of(metadata: &str) -> Option<String> {
    let object = didl::parse(metadata).ok()?.into_iter().next()?;
    Some(object.title).filter(|t| !t.is_empty())
}

/// What an alarm plays, for the item id `a:<alarm>`.
pub(super) async fn sound_of(c: &SonosController, id: &str) -> Result<Playable> {
    let alarm = stored_alarm(c, id).await?;
    let metadata = alarm.value("ProgramMetaData").to_owned();
    let kind = didl::parse(&metadata)
        .ok()
        .and_then(|objects| objects.into_iter().next())
        .map_or(ItemKind::Other, |object| items::kind_of(&object.class));
    Ok(Playable {
        uri: alarm.value("ProgramURI").to_owned(),
        title: title_of(&metadata).unwrap_or_default(),
        metadata,
        kind,
    })
}

fn alarm(stored: &Stored) -> Result<Alarm> {
    let bad = |what: &str| Error::BadResponse(format!("the alarm list, {what}"));
    let start =
        didl::parse_time(stored.value("StartLocalTime")).ok_or_else(|| bad("a start time"))?;
    let (shuffle, repeat) = match stored.value("PlayMode") {
        "REPEAT_ALL" => (false, RepeatMode::All),
        "REPEAT_ONE" => (false, RepeatMode::One),
        "SHUFFLE_NOREPEAT" => (true, RepeatMode::Off),
        "SHUFFLE" => (true, RepeatMode::All),
        "SHUFFLE_REPEAT_ONE" => (true, RepeatMode::One),
        _ => (false, RepeatMode::Off),
    };
    let chime = stored.value("ProgramURI") == CHIME;
    let sound_title = if chime {
        "Sonos chime".to_owned()
    } else {
        title_of(stored.value("ProgramMetaData")).unwrap_or_else(|| "Unknown sound".to_owned())
    };
    Ok(Alarm {
        id: AlarmId(stored.id.clone()),
        settings: AlarmSettings {
            room: RoomId::from(stored.value("RoomUUID")),
            enabled: stored.value("Enabled") == "1",
            time: format!("{:02}:{:02}", start / 3600, start / 60 % 60),
            recurrence: recurrence(stored.value("Recurrence")).ok_or_else(|| bad("a repeat"))?,
            duration_minutes: didl::parse_time(stored.value("Duration")).map(|s| s / 60),
            volume: stored.value("Volume").parse().map_err(|_| bad("a volume"))?,
            item: (!chime).then(|| ItemId(format!("a:{}", stored.id))),
            shuffle,
            repeat,
            include_grouped_rooms: stored.value("IncludeLinkedZones") == "1",
        },
        sound_title,
    })
}

/// `ONCE`, `DAILY`, `WEEKDAYS`, `WEEKENDS`, or `ON_` and day numbers, where 0 is Sunday.
fn recurrence(text: &str) -> Option<Recurrence> {
    Some(match text {
        "ONCE" => Recurrence::Once,
        "DAILY" => Recurrence::Daily,
        "WEEKDAYS" => Recurrence::Weekdays,
        "WEEKENDS" => Recurrence::Weekends,
        _ => {
            let days = text.strip_prefix("ON_")?;
            let days = days.chars().map(|d| d.to_digit(7).and_then(|d| u8::try_from(d).ok()));
            Recurrence::Days { days: days.collect::<Option<_>>()? }
        }
    })
}

fn recurrence_text(recurrence: &Recurrence) -> Result<String> {
    Ok(match recurrence {
        Recurrence::Once => "ONCE".to_owned(),
        Recurrence::Daily => "DAILY".to_owned(),
        Recurrence::Weekdays => "WEEKDAYS".to_owned(),
        Recurrence::Weekends => "WEEKENDS".to_owned(),
        Recurrence::Days { days } => {
            let mut days = days.clone();
            days.sort_unstable();
            days.dedup();
            if days.is_empty() || days.iter().any(|&d| d > 6) {
                return Err(Error::InvalidInput("Choose at least one day of the week.".into()));
            }
            format!("ON_{}", days.iter().map(u8::to_string).collect::<String>())
        }
    })
}

fn start_time(time: &str) -> Result<String> {
    let seconds = didl::parse_time(&format!("{time}:00"));
    let valid = time.len() == 5 && seconds.is_some_and(|s| s < 24 * 3600);
    if valid {
        Ok(format!("{time}:00"))
    } else {
        Err(Error::InvalidInput("Enter the time as hours and minutes, such as 07:30.".into()))
    }
}

/// The arguments for `CreateAlarm` and `UpdateAlarm`, in the order of `FIELDS`.
async fn values(c: &SonosController, settings: &AlarmSettings) -> Result<[String; 10]> {
    c.household.topology().await?.room(&settings.room)?;
    if settings.volume > 100 {
        return Err(Error::InvalidInput("The volume must be 0 to 100.".into()));
    }
    let (uri, metadata) = match &settings.item {
        Some(item) => {
            let what = items::resolve(c, item, Some(&settings.room)).await?;
            (what.uri, what.metadata)
        }
        None => (CHIME.to_owned(), String::new()),
    };
    let duration = match settings.duration_minutes {
        Some(minutes @ 1..=1439) => didl::format_time(minutes * 60),
        Some(_) => return Err(Error::InvalidInput("Choose a length of up to 23 hours.".into())),
        None => String::new(),
    };
    let play_mode = match (settings.shuffle, settings.repeat) {
        (false, RepeatMode::Off) => "NORMAL",
        (false, RepeatMode::All) => "REPEAT_ALL",
        (false, RepeatMode::One) => "REPEAT_ONE",
        (true, RepeatMode::Off) => "SHUFFLE_NOREPEAT",
        (true, RepeatMode::All) => "SHUFFLE",
        (true, RepeatMode::One) => "SHUFFLE_REPEAT_ONE",
    };
    let bit = |on: bool| if on { "1" } else { "0" }.to_owned();
    Ok([
        start_time(&settings.time)?,
        duration,
        recurrence_text(&settings.recurrence)?,
        bit(settings.enabled),
        settings.room.as_str().to_owned(),
        uri,
        metadata,
        play_mode.to_owned(),
        settings.volume.to_string(),
        bit(settings.include_grouped_rooms),
    ])
}

/// Creates the alarm when `id` is none, and otherwise replaces that one. Returns its id.
/// `same_level` says that a person has set this level for this very alarm.
async fn save(
    c: &SonosController,
    id: Option<&str>,
    values: &[String; 10],
    same_level: bool,
) -> Result<String> {
    let mut args: Vec<_> = id.iter().map(|id| ("ID", *id)).collect();
    args.extend(FIELDS.iter().zip(values).map(|((argument, _), v)| (*argument, v.as_str())));
    let action = if id.is_some() { "UpdateAlarm" } else { "CreateAlarm" };
    let answer = if same_level {
        c.household.put_back(To::Any, Service::AlarmClock, action, &args).await
    } else {
        call(c, action, &args).await
    };
    match answer {
        Ok(answer) => match id {
            Some(id) => Ok(id.to_owned()),
            None => Ok(answer.text("AssignedID")?.to_owned()),
        },
        Err(Error::Refused { code: 801, .. }) => Err(Error::InvalidInput(
            "That room already has an alarm at this time on these days.".into(),
        )),
        Err(error) => Err(error),
    }
}

pub async fn list_alarms(c: &SonosController) -> Result<Vec<Alarm>> {
    stored(c).await?.iter().map(alarm).collect()
}

pub async fn create_alarm(c: &SonosController, settings: AlarmSettings) -> Result<Alarm> {
    let values = values(c, &settings).await?;
    let id = save(c, None, &values, false).await?;
    alarm(&stored_alarm(c, &id).await?)
}

pub async fn update_alarm(
    c: &SonosController,
    id: AlarmId,
    settings: AlarmSettings,
) -> Result<Alarm> {
    let old = stored_alarm(c, id.as_str()).await?;
    let id = old.id;
    let values = values(c, &settings).await?;
    // A person allowed this level for what sounds, where and when. Any other alarm is a new one, and
    // the cap applies to it.
    let same_level =
        FIELDS.iter().zip(old.values.iter().zip(&values)).all(|((argument, _), (old, new))| {
            old == new || ["Enabled", "Duration"].contains(argument)
        });
    save(c, Some(&id), &values, same_level).await?;
    alarm(&stored_alarm(c, &id).await?)
}

/// Sends the alarm back as it is, so nothing else about it changes.
pub async fn set_alarm_enabled(c: &SonosController, id: AlarmId, enabled: bool) -> Result<()> {
    let mut alarm = stored_alarm(c, id.as_str()).await?;
    alarm.set("Enabled", if enabled { "1" } else { "0" });
    save(c, Some(&alarm.id), &alarm.values, true).await?;
    Ok(())
}

pub async fn delete_alarm(c: &SonosController, id: AlarmId) -> Result<()> {
    let id = stored_alarm(c, id.as_str()).await?.id;
    call(c, "DestroyAlarm", &[("ID", id.as_str())]).await?;
    Ok(())
}

pub async fn snooze_alarm(c: &SonosController, room: RoomId, minutes: u32) -> Result<()> {
    if !(1..=120).contains(&minutes) {
        return Err(Error::InvalidInput("Snooze for 1 to 120 minutes.".into()));
    }
    let lead = queue::lead(c, &room).await?;
    let length = didl::format_time(minutes * 60);
    let args = [("Duration", length.as_str())];
    let to = To::Coordinator(&lead);
    match c.household.call(to, Service::AvTransport, "SnoozeAlarm", &args).await {
        Err(Error::TransitionUnavailable) => {
            Err(Error::InvalidInput("No alarm is sounding in this room.".into()))
        }
        other => other.map(drop),
    }
}

pub async fn get_clock(c: &SonosController) -> Result<Clock> {
    let zone = call(c, "GetTimeZone", &[]).await?;
    let format = call(c, "GetFormat", &[]).await?;
    Ok(Clock {
        time_zone: zone.number("Index")?,
        adjust_for_daylight_saving: zone.flag("AutoAdjustDst")?,
        twenty_four_hour: format.text("CurrentTimeFormat")? == "24H",
        date_order: match format.text("CurrentDateFormat")? {
            "DMY" => DateOrder::DayMonthYear,
            "YMD" => DateOrder::YearMonthDay,
            _ => DateOrder::MonthDayYear,
        },
    })
}

pub async fn set_clock(c: &SonosController, clock: Clock) -> Result<()> {
    let zone = clock.time_zone.to_string();
    let adjust = if clock.adjust_for_daylight_saving { "1" } else { "0" };
    call(c, "SetTimeZone", &[("Index", zone.as_str()), ("AutoAdjustDst", adjust)]).await?;
    let time = if clock.twenty_four_hour { "24H" } else { "12H" };
    let date = match clock.date_order {
        DateOrder::DayMonthYear => "DMY",
        DateOrder::MonthDayYear => "MDY",
        DateOrder::YearMonthDay => "YMD",
    };
    let args = [("DesiredTimeFormat", time), ("DesiredDateFormat", date)];
    call(c, "SetFormat", &args).await?;
    Ok(())
}
