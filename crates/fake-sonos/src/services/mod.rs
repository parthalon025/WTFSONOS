//! What each UPnP action does to the [`Household`].

mod alarms;
mod content;
mod device;
mod pages;
mod queue;
mod rendering;
mod topology;
mod transport;

use std::str::FromStr;

use crate::{Request, state::Household};

pub(crate) use pages::page;

/// Output arguments, or a UPnP error code.
pub(crate) type Answer = Result<Vec<(&'static str, String)>, u16>;

pub(crate) const INVALID_ACTION: u16 = 401;
pub(crate) const INVALID_ARGS: u16 = 402;
/// What a player answers when only the group's coordinator can do it.
pub(crate) const NOT_COORDINATOR: u16 = 800;

pub(crate) fn control_path(service: &str) -> Option<&'static str> {
    Some(match service {
        "AlarmClock" => "/AlarmClock/Control",
        "AudioIn" => "/AudioIn/Control",
        "AVTransport" => "/MediaRenderer/AVTransport/Control",
        "ContentDirectory" => "/MediaServer/ContentDirectory/Control",
        "DeviceProperties" => "/DeviceProperties/Control",
        "GroupRenderingControl" => "/MediaRenderer/GroupRenderingControl/Control",
        "HTControl" => "/HTControl/Control",
        "MusicServices" => "/MusicServices/Control",
        "RenderingControl" => "/MediaRenderer/RenderingControl/Control",
        "ZoneGroupTopology" => "/ZoneGroupTopology/Control",
        _ => return None,
    })
}

pub(crate) fn control(household: &mut Household, request: &Request) -> Answer {
    match request.service.as_str() {
        "AlarmClock" => alarms::control(household, request),
        "AudioIn" | "DeviceProperties" | "HTControl" => device::control(household, request),
        "AVTransport" if queue::ACTIONS.contains(&request.action.as_str()) => {
            queue::control(household, request)
        }
        "AVTransport" if request.action == "SnoozeAlarm" => alarms::control(household, request),
        "AVTransport" => transport::control(household, request),
        "ContentDirectory" | "MusicServices" => content::control(household, request),
        "GroupRenderingControl" | "RenderingControl" => rendering::control(household, request),
        "ZoneGroupTopology" => topology::control(household, request),
        _ => Err(INVALID_ACTION),
    }
}

impl Request {
    /// An argument that must be present, as a real player insists.
    fn need(&self, name: &str) -> Result<&str, u16> {
        self.arg(name).ok_or(INVALID_ARGS)
    }

    fn number<T: FromStr>(&self, name: &str) -> Result<T, u16> {
        self.need(name)?.parse().map_err(|_| INVALID_ARGS)
    }

    fn number_in(&self, name: &str, low: i32, high: i32) -> Result<i32, u16> {
        let value = self.number(name)?;
        if (low..=high).contains(&value) { Ok(value) } else { Err(INVALID_ARGS) }
    }

    fn flag(&self, name: &str) -> Result<bool, u16> {
        match self.need(name)? {
            "1" => Ok(true),
            "0" => Ok(false),
            _ => Err(INVALID_ARGS),
        }
    }
}

fn bit(on: bool) -> String {
    if on { "1" } else { "0" }.to_owned()
}

fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.to_owned()
}
