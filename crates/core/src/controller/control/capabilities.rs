//! What each speaker and room can do. A control exists only when the speaker's description and a
//! successful read both say so.

use std::sync::Arc;

use super::{join_all, locked, optional};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::{Args, Service, SoapResponse},
    topology::{Zone, ZonePlayer},
    types::{Capabilities, PlayerId, PlayerRole},
};

// Bits of the `feature1` to `feature3` words of a description, as SoCo decodes them
// (soco/device_features.py).
const LINE_IN_BITS: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x10;
const SUB_OUT: u32 = 0x400_0000;
const STEREO_PAIR: u32 = 0x2;
const TUNABLE_CROSSOVER: u32 = 0x10;
const EQ_BALANCE: u32 = 0x20;
const PORTABLE: u32 = 0x80;
const HEIGHT_TUNING: u32 = 0x10_0000;

/// Models with four Speech Enhancement levels and a separate switch: Arc Ultra and Beam Ultra.
const ULTRA_SOUNDBARS: [&str; 2] = ["S45", "S59"];

/// What a player's description says about it.
#[derive(Debug, Clone, Default)]
pub(crate) struct PlayerInfo {
    pub model: String,
    pub model_number: String,
    services: Vec<String>,
    features: [Option<u32>; 3],
}

impl PlayerInfo {
    fn parse(xml: &str) -> Result<Self> {
        let document = roxmltree::Document::parse(xml)
            .map_err(|e| Error::BadResponse(format!("device description, {e}")))?;
        let text = |name: &str| {
            let found = document.descendants().find(|n| n.tag_name().name() == name);
            found.and_then(|n| n.text()).map(str::trim).map(str::to_owned)
        };
        let services = document
            .descendants()
            .filter(|n| n.tag_name().name() == "serviceType")
            .filter_map(|n| n.text()?.split(':').rev().nth(1).map(str::to_owned))
            .collect();
        let feature = |name: &str| {
            let text = text(name)?;
            match text.strip_prefix("0x") {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => text.parse().ok(),
            }
        };
        Ok(Self {
            model: text("modelName").unwrap_or_default(),
            model_number: text("modelNumber").unwrap_or_default(),
            services,
            features: [feature("feature1"), feature("feature2"), feature("feature3")],
        })
    }

    pub fn lists(&self, service: Service) -> bool {
        self.services.iter().any(|s| s == service.name())
    }

    /// `None` when the description has no such feature word.
    fn flag(&self, word: usize, bits: u32) -> Option<bool> {
        self.features[word - 1].map(|features| features & bits != 0)
    }

    pub fn is_sub(&self) -> bool {
        self.model.split_whitespace().any(|word| word == "Sub")
    }

    /// Soundbars and the Amp: they have a TV input.
    pub fn is_home_theater(&self) -> bool {
        self.lists(Service::HtControl)
    }

    pub fn is_portable(&self) -> bool {
        let named = self.model.split_whitespace().any(|word| word == "Move" || word == "Roam");
        self.flag(3, PORTABLE).unwrap_or(named)
    }

    pub fn can_pair(&self) -> bool {
        !self.is_sub() && !self.is_home_theater() && self.flag(3, STEREO_PAIR).unwrap_or(true)
    }

    pub fn can_surround(&self) -> bool {
        !self.is_sub() && !self.is_home_theater() && !self.is_portable()
    }

    pub fn can_tune_crossover(&self) -> bool {
        self.flag(3, TUNABLE_CROSSOVER).unwrap_or(true)
    }
}

/// What is already known about a player, without asking it.
pub(crate) fn known_info(c: &SonosController, player: &PlayerId) -> Arc<PlayerInfo> {
    locked(&c.cache.players).get(player).cloned().unwrap_or_default()
}

pub(crate) async fn player_info(c: &SonosController, player: &PlayerId) -> Result<Arc<PlayerInfo>> {
    if let Some(info) = locked(&c.cache.players).get(player) {
        return Ok(info.clone());
    }
    let (_, page) = c.household.get(player, "/xml/device_description.xml").await?;
    let info = Arc::new(PlayerInfo::parse(&String::from_utf8_lossy(&page))?);
    locked(&c.cache.players).insert(player.clone(), info.clone());
    Ok(info)
}

/// Descriptions of several players at once. A player that does not answer gets an empty one.
pub(crate) async fn player_infos(
    c: &SonosController,
    players: &[&ZonePlayer],
) -> Vec<Arc<PlayerInfo>> {
    let infos = join_all(players.iter().map(|p| player_info(c, &p.id)).collect()).await;
    infos.into_iter().map(Result::unwrap_or_default).collect()
}

/// Forgets everything, so that new speaker software is noticed.
pub(crate) fn forget(c: &SonosController) {
    locked(&c.cache.players).clear();
    locked(&c.cache.rooms).clear();
}

pub(crate) async fn capabilities(c: &SonosController, zone: &Zone) -> Result<Capabilities> {
    let made_of: Vec<_> = zone.players.iter().map(|p| (p.id.clone(), p.role)).collect();
    if let Some((known_of, known)) = locked(&c.cache.rooms).get(&zone.id)
        && *known_of == made_of
    {
        return Ok(*known);
    }
    let found = probe(c, zone).await?;
    locked(&c.cache.rooms).insert(zone.id.clone(), (made_of, found));
    Ok(found)
}

async fn probe(c: &SonosController, zone: &Zone) -> Result<Capabilities> {
    let info = player_info(c, &zone.primary().id).await?;
    let to = To::Room(&zone.id);
    let read = async |service: Service, action: &str, args: Args<'_>| {
        if !info.lists(service) {
            return Ok(None);
        }
        optional(c.household.call(to, service, action, args).await)
    };
    let eq = async |kind: &str| {
        read(Service::RenderingControl, "GetEQ", &[("EQType", kind)]).await.map(|a| a.is_some())
    };
    let channel = async |name: &str| {
        let args = [("Channel", name)];
        read(Service::RenderingControl, "GetVolume", &args).await.map(|a| a.is_some())
    };
    let flag = |answer: Option<SoapResponse>, name: &str| {
        answer.is_some_and(|a| a.flag(name).unwrap_or(false))
    };
    let has = |role: PlayerRole| zone.players.iter().any(|p| p.role == role);
    let battery = c.household.get(&zone.primary().id, "/status/batterystatus");

    let (repeater, feedback, line_level, battery, left, right) = tokio::join!(
        read(Service::HtControl, "GetIRRepeaterState", &[]),
        read(Service::HtControl, "GetLEDFeedbackState", &[]),
        read(Service::AudioIn, "GetLineInLevel", &[]),
        battery,
        channel("LF"),
        channel("RF"),
    );
    let (night, dialog, speech_switch, lip_sync, surrounds, sub, height, limit) = tokio::join!(
        eq("NightMode"),
        eq("DialogLevel"),
        eq("SpeechEnhanceEnabled"),
        eq("AudioDelay"),
        eq("SurroundEnable"),
        eq("SubEnable"),
        eq("HeightChannelLevel"),
        eq("VolumeScalingFactor"),
    );
    let (trueplay, fixed, light, lock) = tokio::join!(
        read(Service::RenderingControl, "GetRoomCalibrationStatus", &[]),
        read(Service::RenderingControl, "GetSupportsOutputFixed", &[]),
        read(Service::DeviceProperties, "GetLEDState", &[]),
        read(Service::DeviceProperties, "GetButtonLockState", &[]),
    );
    let (repeater, feedback) = (repeater?, feedback?);
    let tv = info.is_home_theater() && (repeater.is_some() || feedback.is_some());
    // A soundbar lists AudioIn for its own use, so without feature words only the Amp counts.
    let has_line_in_socket =
        info.flag(1, LINE_IN_BITS).unwrap_or(!tv || info.model.ends_with("Amp"));

    Ok(Capabilities {
        tv,
        line_in: has_line_in_socket && line_level?.is_some(),
        battery: optional(battery)?.is_some_and(|(_, page)| parse_battery(&page).is_some()),
        balance: left?
            && right?
            && (has(PlayerRole::PairRight) || info.flag(3, EQ_BALANCE).unwrap_or(true)),
        night_sound: tv && night?,
        speech_enhancement_levels: match (tv && dialog?, speech_switch?) {
            (false, _) => 0,
            (true, true) if ULTRA_SOUNDBARS.contains(&info.model_number.as_str()) => 4,
            (true, _) => 1,
        },
        lip_sync: tv && lip_sync?,
        surrounds: (has(PlayerRole::SurroundLeft) || has(PlayerRole::SurroundRight)) && surrounds?,
        sub: (has(PlayerRole::Sub) || info.flag(1, SUB_OUT) == Some(true)) && sub?,
        // A successful GetEQ proves nothing here: speakers without the part answer with a default.
        height: tv && info.flag(3, HEIGHT_TUNING) == Some(true) && height?,
        trueplay: flag(trueplay?, "RoomCalibrationAvailable"),
        volume_limit: limit?,
        fixed_output: flag(fixed?, "CurrentSupportsFixed"),
        ir_repeater: tv && repeater.is_some_and(|a| a.flag("CurrentIRRepeaterState").is_ok()),
        ir_feedback_light: tv && feedback.is_some(),
        status_light: light?.is_some(),
        touch_lock: lock?.is_some(),
    })
}

/// Reads `/status/batterystatus`. Speakers without a battery send an empty document.
pub(crate) fn parse_battery(page: &[u8]) -> Option<crate::types::Battery> {
    let text = String::from_utf8_lossy(page);
    let document = roxmltree::Document::parse(&text).ok()?;
    let data = |name: &str| {
        let mut all = document.descendants().filter(|n| n.has_tag_name("Data"));
        all.find(|n| n.attribute("name") == Some(name))?.text()
    };
    let percent: u8 = data("Level")?.trim().parse().ok()?;
    let charging = data("PowerSource").is_some_and(|source| source.trim() != "BATTERY");
    Some(crate::types::Battery { percent: percent.min(100), charging })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_gives_the_model_services_and_features() {
        let info = PlayerInfo::parse(
            "<root><device><modelNumber>S17</modelNumber><modelName>Sonos Move</modelName>\
             <feature3>0x00000082</feature3><serviceList><service>\
             <serviceType>urn:schemas-upnp-org:service:AudioIn:1</serviceType>\
             </service></serviceList></device></root>",
        )
        .unwrap();
        assert!(info.lists(Service::AudioIn) && !info.lists(Service::HtControl));
        assert!(info.is_portable() && info.can_pair() && !info.can_surround());
        assert_eq!(info.flag(1, LINE_IN_BITS), None);
    }

    #[test]
    fn a_battery_page_is_read_and_an_empty_one_means_no_battery() {
        let page = b"<ZPSupportInfo><LocalBatteryStatus><Data name=\"Level\">80</Data>\
            <Data name=\"PowerSource\">SONOS_CHARGING_RING</Data></LocalBatteryStatus></ZPSupportInfo>";
        let battery = parse_battery(page).unwrap();
        assert_eq!((battery.percent, battery.charging), (80, true));
        assert_eq!(parse_battery(b"<ZPSupportInfo></ZPSupportInfo>"), None);
    }
}
