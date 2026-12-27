use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Alarm, AlarmId, AlarmSettings, Clock, RoomId},
};

pub async fn list_alarms(_: &SonosController) -> Result<Vec<Alarm>> {
    Err(Error::NotImplemented("list_alarms"))
}

pub async fn create_alarm(_: &SonosController, _alarm: AlarmSettings) -> Result<Alarm> {
    Err(Error::NotImplemented("create_alarm"))
}

pub async fn update_alarm(
    _: &SonosController,
    _id: AlarmId,
    _alarm: AlarmSettings,
) -> Result<Alarm> {
    Err(Error::NotImplemented("update_alarm"))
}

pub async fn set_alarm_enabled(_: &SonosController, _id: AlarmId, _enabled: bool) -> Result<()> {
    Err(Error::NotImplemented("set_alarm_enabled"))
}

pub async fn delete_alarm(_: &SonosController, _id: AlarmId) -> Result<()> {
    Err(Error::NotImplemented("delete_alarm"))
}

pub async fn snooze_alarm(_: &SonosController, _room: RoomId, _minutes: u32) -> Result<()> {
    Err(Error::NotImplemented("snooze_alarm"))
}

pub async fn get_clock(_: &SonosController) -> Result<Clock> {
    Err(Error::NotImplemented("get_clock"))
}

pub async fn set_clock(_: &SonosController, _clock: Clock) -> Result<()> {
    Err(Error::NotImplemented("set_clock"))
}
