//! Names, details, lights and buttons.

use super::{
    capabilities::{capabilities, parse_battery, player_info},
    join_all, optional, zone,
};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::{Service, SoapResponse},
    topology::ZonePlayer,
    types::{DeviceControlChange, DeviceControls, DeviceDetails, RoomId, SpeakerUpdate},
};

/// Longer names are cut off by the official apps.
const MAX_NAME_CHARS: usize = 64;

pub async fn rename_room(c: &SonosController, room: RoomId, name: String) -> Result<()> {
    let name = name.trim();
    let length = name.chars().count();
    if length == 0 || length > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(Error::InvalidInput(format!(
            "A room name needs 1 to {MAX_NAME_CHARS} characters."
        )));
    }
    let (to, service) = (To::Room(&room), Service::DeviceProperties);
    // The other attributes are written along with the name, so they are read first.
    let current = c.household.call(to, service, "GetZoneAttributes", &[]).await?;
    let kept = |name: &str| current.get(name).unwrap_or_default();
    let args = [
        ("DesiredZoneName", name),
        ("DesiredIcon", kept("CurrentIcon")),
        ("DesiredConfiguration", kept("CurrentConfiguration")),
        ("DesiredTargetRoomName", kept("CurrentTargetRoomName")),
    ];
    c.household.call(to, service, "SetZoneAttributes", &args).await?;
    c.household.refresh().await.map(drop)
}

pub async fn get_device_details(c: &SonosController, room: RoomId) -> Result<Vec<DeviceDetails>> {
    let zone = zone(c, &room).await?;
    let details = join_all(zone.players.iter().map(|p| details(c, p)).collect()).await;
    // A bonded speaker that does not answer is left out. None answering is an error.
    let mut failure = Ok(());
    let found: Vec<_> =
        details.into_iter().filter_map(|d| d.map_err(|e| failure = Err(e)).ok()).collect();
    if found.is_empty() {
        failure?;
    }
    Ok(found)
}

async fn details(c: &SonosController, player: &ZonePlayer) -> Result<DeviceDetails> {
    let (to, service) = (To::Player(&player.id), Service::DeviceProperties);
    let (info, zone_info, battery) = tokio::join!(
        player_info(c, &player.id),
        c.household.call(to, service, "GetZoneInfo", &[]),
        c.household.get(&player.id, "/status/batterystatus"),
    );
    let (info, zone_info) = (info?, zone_info?);
    let text = |name: &str| zone_info.get(name).filter(|v| !v.is_empty()).map(str::to_owned);
    Ok(DeviceDetails {
        id: player.id.clone(),
        role: player.role,
        model: info.model.clone(),
        model_number: Some(info.model_number.clone()).filter(|n| !n.is_empty()),
        serial_number: text("SerialNumber"),
        software_version: text("DisplaySoftwareVersion"),
        hardware_version: text("HardwareVersion"),
        address: player.address.ip().to_string(),
        mac_address: text("MACAddress"),
        connection: player.connection,
        microphone: player.microphone,
        battery: optional(battery)?.and_then(|(_, page)| parse_battery(&page)),
    })
}

pub async fn get_device_controls(c: &SonosController, room: RoomId) -> Result<DeviceControls> {
    let can = capabilities(c, &zone(c, &room).await?).await?;
    let read = async |supported: bool, service: Service, action: &str, name: &str| {
        if !supported {
            return Ok::<_, Error>(None);
        }
        let answer = optional(c.household.call(To::Room(&room), service, action, &[]).await)?;
        Ok(answer.and_then(|a: SoapResponse| a.flag(name).ok()))
    };
    let (properties, theater) = (Service::DeviceProperties, Service::HtControl);
    let (light, lock, repeater, feedback) = tokio::join!(
        read(can.status_light, properties, "GetLEDState", "CurrentLEDState"),
        read(can.touch_lock, properties, "GetButtonLockState", "CurrentButtonLockState"),
        read(can.ir_repeater, theater, "GetIRRepeaterState", "CurrentIRRepeaterState"),
        read(can.ir_feedback_light, theater, "GetLEDFeedbackState", "LEDFeedbackState"),
    );
    Ok(DeviceControls {
        status_light: light?,
        touch_lock: lock?,
        ir_repeater: repeater?,
        ir_feedback_light: feedback?,
    })
}

pub async fn set_device_control(
    c: &SonosController,
    room: RoomId,
    change: DeviceControlChange,
) -> Result<()> {
    use DeviceControlChange as D;
    let can = capabilities(c, &zone(c, &room).await?).await?;
    let (properties, theater) = (Service::DeviceProperties, Service::HtControl);
    let (supported, service, action, argument, on) = match change {
        D::StatusLight(on) => (can.status_light, properties, "SetLEDState", "DesiredLEDState", on),
        D::TouchLock(on) => {
            (can.touch_lock, properties, "SetButtonLockState", "DesiredButtonLockState", on)
        }
        D::IrRepeater(on) => {
            (can.ir_repeater, theater, "SetIRRepeaterState", "DesiredIRRepeaterState", on)
        }
        D::IrFeedbackLight(on) => {
            (can.ir_feedback_light, theater, "SetLEDFeedbackState", "LEDFeedbackState", on)
        }
    };
    if !supported {
        return Err(Error::NotSupported("that setting".to_owned()));
    }
    let args = [(argument, if on { "On" } else { "Off" })];
    c.household.call(To::Room(&room), service, action, &args).await.map(drop)
}

pub async fn check_speaker_update(c: &SonosController) -> Result<SpeakerUpdate> {
    let args = [("UpdateType", "Software"), ("CachedOnly", "0"), ("Version", "")];
    let service = Service::ZoneGroupTopology;
    let answer = c.household.call(To::Any, service, "CheckForUpdate", &args).await?;
    let offered = version_in(answer.get("UpdateItem").unwrap_or_default());
    let Some(offered) = offered else {
        return Ok(SpeakerUpdate { available: false, version: None });
    };
    // Speakers name their own version even when it is the newest.
    let properties = Service::DeviceProperties;
    let installed = c.household.call(To::Any, properties, "GetZoneInfo", &[]).await?;
    let available = installed.get("SoftwareVersion") != Some(offered.as_str());
    Ok(SpeakerUpdate { available, version: available.then_some(offered) })
}

/// The version of an `UpdateItem`.
fn version_in(item: &str) -> Option<String> {
    let document = roxmltree::Document::parse(item).ok()?;
    let version = document.root_element().attribute("Version")?;
    Some(version.to_owned()).filter(|v| !v.is_empty())
}
