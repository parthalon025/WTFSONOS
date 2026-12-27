//! What the interface shows at a glance, and how speakers are found.

use super::{
    capabilities,
    capabilities::{capabilities, known_info, parse_battery, player_infos},
    join_all, locked, playback,
};
use crate::{
    controller::SonosController,
    discovery,
    error::{Error, Result},
    household::To,
    soap::{Args, Service},
    store::LastSystem,
    topology::{Topology, Zone, ZoneGroup},
    types::{Group, Player, PlayerRole, Room, RoomId, Settings, System},
};

pub async fn get_cached_system(c: &SonosController) -> Result<Option<System>> {
    Ok(c.store.read::<LastSystem>()?.system.map(|system| System { stale: true, ..system }))
}

pub async fn get_system(c: &SonosController) -> Result<System> {
    let topology = c.household.refresh().await?;
    read_system(c, &topology).await
}

pub async fn discover(c: &SonosController) -> Result<System> {
    capabilities::forget(c);
    let topology = c.household.search().await?;
    read_system(c, &topology).await
}

pub async fn add_speaker(c: &SonosController, address: String) -> Result<System> {
    let address = address.trim().to_owned();
    let addresses = discovery::resolve(&address).await?;
    let topology = c.household.read_from(&addresses).await;
    // A speaker with UPnP switched off is still the right one to remember.
    if matches!(topology, Ok(_) | Err(Error::UpnpDisabled)) {
        c.store.update::<Settings>(|settings| {
            if !settings.manual_speakers.contains(&address) {
                settings.manual_speakers.push(address);
            }
            Ok(())
        })?;
    }
    read_system(c, &*topology?).await
}

pub async fn remove_speaker(c: &SonosController, address: String) -> Result<()> {
    c.store.update::<Settings>(|settings| {
        settings.manual_speakers.retain(|a| a != address.trim());
        Ok(())
    })?;
    Ok(())
}

/// Reads every room and group of `topology` at once.
async fn read_system(c: &SonosController, topology: &Topology) -> Result<System> {
    // Damaged settings must not hide the rooms. `get_settings` and the diagnostics report them.
    let settings = c.store.read::<Settings>().unwrap_or_default();
    let reads = topology.rooms().map(|zone| read_room(c, zone, &settings)).collect();
    let mut rooms = join_all(reads).await;
    // A fixed order, so that only real changes make one reading differ from the next.
    let order = |room: &Room| {
        let chosen = settings.room_order.iter().position(|id| *id == room.id);
        (chosen.unwrap_or(usize::MAX), room.name.to_lowercase(), room.id.clone())
    };
    rooms.sort_by_cached_key(order);
    let position = |id: &RoomId| rooms.iter().position(|r| r.id == *id);

    let reads = topology.groups.iter().map(|group| read_group(c, group, &rooms)).collect();
    let mut groups = join_all(reads).await;
    for group in &mut groups {
        group.members[1..].sort_by_cached_key(position);
    }
    groups.sort_by_cached_key(|g| position(&g.coordinator));

    let system = System { rooms, groups, stale: false };
    remember(c, topology, &system);
    Ok(system)
}

/// A room that does not answer is still listed, with what is already known about it.
async fn read_room(c: &SonosController, zone: &Zone, settings: &Settings) -> Room {
    let read = |action: &'static str, args: Args<'static>| {
        c.household.call(To::Room(&zone.id), Service::RenderingControl, action, args)
    };
    let master: Args<'static> = &[("Channel", "Master")];
    // Asked first: a room that does not answer is not asked anything else.
    let volume = read("GetVolume", master).await;
    let reachable = volume.is_ok();
    let speakers: Vec<_> = zone.players.iter().collect();
    let infos = if reachable {
        player_infos(c, &speakers).await
    } else {
        speakers.iter().map(|p| known_info(c, &p.id)).collect()
    };
    let mut players: Vec<Player> = zone
        .players
        .iter()
        .zip(&infos)
        .map(|(p, info)| Player { id: p.id.clone(), model: info.model.clone(), role: p.role })
        .collect();
    players.sort_by_cached_key(|p| (p.role != PlayerRole::Primary, p.id.clone()));
    let mut room = Room {
        id: zone.id.clone(),
        name: zone.name.clone(),
        model: infos.first().map(|i| i.model.clone()).unwrap_or_default(),
        players,
        capabilities: Default::default(),
        volume: volume.and_then(|a| a.number("CurrentVolume")).unwrap_or(0),
        muted: false,
        fixed_volume: false,
        locked_volume: settings.volume_locks.get(&zone.id).copied(),
        battery: None,
        reachable,
    };
    if !reachable {
        return room;
    }
    // Anything else that fails leaves its default, so one bad answer cannot hide the room.
    room.capabilities = capabilities(c, zone).await.unwrap_or_default();
    let battery = async {
        if !room.capabilities.battery {
            return None;
        }
        let page = c.household.get(&zone.primary().id, "/status/batterystatus").await.ok()?;
        parse_battery(&page.1)
    };
    let fixed = async {
        if !room.capabilities.fixed_output {
            return None;
        }
        read("GetOutputFixed", &[]).await.ok()?.flag("CurrentFixed").ok()
    };
    let (mute, battery, fixed) = tokio::join!(read("GetMute", master), battery, fixed);
    room.muted = mute.and_then(|a| a.flag("CurrentMute")).unwrap_or(false);
    room.battery = battery;
    room.fixed_volume = fixed.unwrap_or(false);
    room
}

async fn read_group(c: &SonosController, group: &ZoneGroup, rooms: &[Room]) -> Group {
    let coordinator = group.coordinator().id.clone();
    let mut read = Group {
        id: group.id.clone(),
        members: group.rooms.iter().map(|r| r.id.clone()).collect(),
        coordinator: coordinator.clone(),
        volume: 0,
        muted: false,
        playback: Default::default(),
    };
    if !rooms.iter().any(|r| r.id == coordinator && r.reachable) {
        return read;
    }
    let call = |action: &'static str| {
        let to = To::Coordinator(&coordinator);
        c.household.call(to, Service::GroupRenderingControl, action, &[])
    };
    let (volume, mute, playback) = tokio::join!(
        call("GetGroupVolume"),
        call("GetGroupMute"),
        playback::read_playback(c, &coordinator),
    );
    read.volume = volume.and_then(|a| a.number("CurrentVolume")).unwrap_or(0);
    read.muted = mute.and_then(|a| a.flag("CurrentMute")).unwrap_or(false);
    read.playback = playback.unwrap_or_default();
    read
}

/// Saves the system to show at the next start, and where its rooms answered. Positions and
/// countdowns change on every poll and are not worth writing for.
fn remember(c: &SonosController, topology: &Topology, system: &System) {
    let mut kept = system.clone();
    for group in &mut kept.groups {
        group.playback.position_seconds = None;
        group.playback.sleep_timer_seconds = None;
    }
    let mut saved = locked(&c.cache.saved);
    if saved.as_ref() == Some(&kept) {
        return;
    }
    let addresses: Vec<_> = topology.rooms().map(|r| r.primary().address).collect();
    let written = c.store.update::<LastSystem>(|last| {
        last.system = Some(system.clone());
        last.addresses = addresses;
        Ok(())
    });
    match written {
        Ok(_) => *saved = Some(kept),
        // The system was still read: only the next start is slower.
        Err(error) => tracing::warn!("the last known rooms were not saved: {error}"),
    }
}
