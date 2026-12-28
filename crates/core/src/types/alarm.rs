use super::{AlarmId, ItemId, RepeatMode, RoomId, contract};

contract! {
    pub struct Alarm {
        pub id: AlarmId,
        #[serde(flatten)]
        pub settings: AlarmSettings,
        /// The title of what it plays.
        pub sound_title: String,
    }

    #[derive(Eq)]
    pub struct AlarmSettings {
        pub room: RoomId,
        pub enabled: bool,
        /// Local time as "HH:MM".
        pub time: String,
        pub recurrence: Recurrence,
        pub duration_minutes: Option<u32>,
        pub volume: u8,
        /// Null plays the Sonos chime.
        pub item: Option<ItemId>,
        pub shuffle: bool,
        pub repeat: RepeatMode,
        /// Also play in the rooms grouped with `room`.
        pub include_grouped_rooms: bool,
    }

    #[derive(Eq)]
    #[serde(tag = "kind")]
    pub enum Recurrence {
        Once,
        Daily,
        Weekdays,
        Weekends,
        /// 0 is Sunday.
        Days { days: Vec<u8> },
    }

    /// The clock the speakers use for alarms.
    #[derive(Eq)]
    pub struct Clock {
        /// Sonos time zone index.
        pub time_zone: u8,
        pub adjust_for_daylight_saving: bool,
        pub twenty_four_hour: bool,
        pub date_order: DateOrder,
    }

    #[derive(Copy, Eq)]
    pub enum DateOrder {
        DayMonthYear,
        MonthDayYear,
        YearMonthDay,
    }
}
