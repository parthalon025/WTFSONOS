//! Room and group volume, mute, levelling and locks.
//!
//! The household caps any level an assistant names. What it cannot see is handled here: relative
//! changes, group changes that move rooms in proportion, unmuting a loud room and stored locks.

use super::{join_all, optional, zone};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::{Args, Service, SoapResponse},
    types::{RoomId, Settings, System},
};

const MASTER: (&str, &str) = ("Channel", "Master");

pub async fn set_room_volume(c: &SonosController, room: RoomId, level: u8) -> Result<u8> {
    let level = checked(level)?.min(cap(c)?);
    write(c, &room, level).await?;
    move_lock(c, &room, level)?;
    Ok(level)
}

pub async fn adjust_room_volume(c: &SonosController, room: RoomId, delta: i8) -> Result<u8> {
    let level = if c.household.assistant_limits()?.is_some() {
        // A relative change names no level that could be capped.
        let level = stepped(read(c, &room).await?, delta, cap(c)?);
        write(c, &room, level).await?;
        level
    } else {
        let delta = delta.to_string();
        let args = [MASTER, ("Adjustment", &delta)];
        rendering(c, &room, "SetRelativeVolume", &args).await?.number("NewVolume")?
    };
    move_lock(c, &room, level)?;
    Ok(level)
}

pub async fn set_room_mute(c: &SonosController, room: RoomId, muted: bool) -> Result<()> {
    if !muted {
        lower_to_cap(c, &room).await?;
    }
    let args = [MASTER, ("DesiredMute", bit(muted))];
    rendering(c, &room, "SetMute", &args).await.map(drop)
}

pub async fn begin_group_volume(c: &SonosController, room: RoomId) -> Result<()> {
    group_rendering(c, &room, "SnapshotGroupVolume", &[]).await.map(drop)
}

pub async fn set_group_volume(c: &SonosController, room: RoomId, level: u8) -> Result<u8> {
    let level = checked(level)?;
    if c.household.assistant_limits()?.is_some() {
        let members = members(c, &room).await?;
        return move_group(c, &members, level.min(cap(c)?)).await;
    }
    let desired = level.to_string();
    group_rendering(c, &room, "SetGroupVolume", &[("DesiredVolume", &desired)]).await?;
    keep_locks(c, &room, level).await?;
    Ok(level)
}

pub async fn adjust_group_volume(c: &SonosController, room: RoomId, delta: i8) -> Result<u8> {
    if c.household.assistant_limits()?.is_some() {
        let members = members(c, &room).await?;
        let level = stepped(average(members.iter().map(|m| m.volume)), delta, cap(c)?);
        return move_group(c, &members, level).await;
    }
    let delta = delta.to_string();
    let args = [("Adjustment", delta.as_str())];
    let answer = group_rendering(c, &room, "SetRelativeGroupVolume", &args).await?;
    let level = answer.number("NewVolume")?;
    keep_locks(c, &room, level).await?;
    Ok(level)
}

pub async fn set_group_mute(c: &SonosController, room: RoomId, muted: bool) -> Result<()> {
    if !muted && c.household.assistant_limits()?.is_some() {
        for member in members(c, &room).await? {
            lower_to_cap(c, &member.room).await?;
        }
    }
    let args = [("DesiredMute", bit(muted))];
    group_rendering(c, &room, "SetGroupMute", &args).await.map(drop)
}

pub async fn level_group(c: &SonosController, room: RoomId, level: u8) -> Result<()> {
    let level = checked(level)?.min(cap(c)?);
    let members = members(c, &room).await?;
    let movable = members.iter().filter(|m| m.held.is_none());
    let written = join_all(movable.map(|m| write(c, &m.room, level)).collect()).await;
    written.into_iter().collect::<Result<()>>()?;
    move_single_lock(c, &members, level)
}

pub async fn lock_room_volume(c: &SonosController, room: RoomId, level: Option<u8>) -> Result<()> {
    zone(c, &room).await?;
    // Capped before it is stored: the app holds locks later with a person's rights.
    let level = match level {
        Some(level) => Some(checked(level)?.min(cap(c)?)),
        None => None,
    };
    c.store.update::<Settings>(|settings| {
        match level {
            Some(level) => settings.volume_locks.insert(room.clone(), level),
            None => settings.volume_locks.remove(&room),
        };
        Ok(())
    })?;
    match level {
        Some(level) => write(c, &room, level).await,
        None => Ok(()),
    }
}

/// Puts rooms in `system` that drifted from their locked volume back to it.
pub async fn hold_locked_volumes(c: &SonosController, system: &System) -> Result<()> {
    let locks = c.store.read::<Settings>()?.volume_locks;
    let grouped = system.groups.iter().filter(|g| g.members.len() > 1).flat_map(|g| &g.members);
    let drifted = grouped.filter_map(|id| {
        let level = *locks.get(id)?;
        let room = system.rooms.iter().find(|r| r.id == *id)?;
        (room.reachable && !room.fixed_volume && room.volume != level).then_some((id, level))
    });
    let written = join_all(drifted.map(|(room, level)| write(c, room, level)).collect()).await;
    written.into_iter().collect()
}

/// A room of a group, as a group change sees it.
struct Member {
    room: RoomId,
    volume: u8,
    /// Set when the room must not move: its output is fixed, or its volume is locked.
    held: Option<u8>,
}

/// The rooms of the group `room` is in, read now.
async fn members(c: &SonosController, room: &RoomId) -> Result<Vec<Member>> {
    let topology = c.household.refresh().await?;
    let group = topology.group_of(room)?;
    let locks = c.store.read::<Settings>()?.volume_locks;
    let grouped = group.rooms.len() > 1;
    let reads = group
        .rooms
        .iter()
        .map(|zone| member(c, &zone.id, grouped && locks.contains_key(&zone.id)))
        .collect();
    join_all(reads).await.into_iter().collect()
}

async fn member(c: &SonosController, room: &RoomId, locked: bool) -> Result<Member> {
    let volume = read(c, room).await?;
    let held = (locked || is_fixed(c, room).await?).then_some(volume);
    Ok(Member { room: room.clone(), volume, held })
}

/// Moves a group to `level` for an assistant, keeping the rooms in proportion. Each room is set on
/// its own, so no room is ever above the cap, not even for a moment. Returns the group's new level.
async fn move_group(c: &SonosController, members: &[Member], level: u8) -> Result<u8> {
    let cap = cap(c)?;
    let movable = || members.iter().filter(|m| m.held.is_none());
    let count = u32::try_from(movable().count()).unwrap_or(1).max(1);
    let sum: u32 = movable().map(|m| u32::from(m.volume)).sum();
    let scaled = |volume: u8| {
        // A silent group has no proportions to keep.
        let new = (u32::from(volume) * u32::from(level) * count + sum / 2).checked_div(sum);
        new.map_or(level, |new| u8::try_from(new).unwrap_or(100)).min(cap)
    };
    let new: Vec<u8> = members.iter().map(|m| m.held.unwrap_or_else(|| scaled(m.volume))).collect();
    let changes = members.iter().zip(&new).filter(|(m, _)| m.held.is_none());
    let written = join_all(changes.map(|(m, level)| write(c, &m.room, *level)).collect()).await;
    written.into_iter().collect::<Result<()>>()?;
    move_single_lock(c, members, level)?;
    Ok(average(new))
}

/// After a person changed a group: locked rooms go back to their level. A room on its own takes
/// its lock along.
async fn keep_locks(c: &SonosController, room: &RoomId, level: u8) -> Result<()> {
    let locks = c.store.read::<Settings>()?.volume_locks;
    if locks.is_empty() {
        return Ok(());
    }
    let topology = c.household.topology().await?;
    let group = topology.group_of(room)?;
    if group.rooms.len() == 1 {
        return move_lock(c, room, level);
    }
    let held = group.rooms.iter().filter_map(|r| Some((&r.id, *locks.get(&r.id)?)));
    let written = join_all(held.map(|(room, level)| write(c, room, level)).collect()).await;
    written.into_iter().collect()
}

fn move_single_lock(c: &SonosController, members: &[Member], level: u8) -> Result<()> {
    match members {
        [only] => move_lock(c, &only.room, level),
        _ => Ok(()),
    }
}

/// A change of one room by name moves its lock, or the poll would undo it.
fn move_lock(c: &SonosController, room: &RoomId, level: u8) -> Result<()> {
    if c.store.read::<Settings>()?.volume_locks.contains_key(room) {
        c.store.update::<Settings>(|settings| {
            settings.volume_locks.insert(room.clone(), level);
            Ok(())
        })?;
    }
    Ok(())
}

/// Before an assistant makes a room audible again.
async fn lower_to_cap(c: &SonosController, room: &RoomId) -> Result<()> {
    let cap = cap(c)?;
    if c.household.assistant_limits()?.is_some()
        && read(c, room).await? > cap
        && !is_fixed(c, room).await?
    {
        write(c, room, cap).await?;
    }
    Ok(())
}

/// The loudest level the caller may set.
fn cap(c: &SonosController) -> Result<u8> {
    Ok(c.household.assistant_limits()?.map_or(100, |limits| limits.volume_cap.min(100)))
}

fn checked(level: u8) -> Result<u8> {
    if level > 100 {
        return Err(Error::InvalidInput("The volume must be 0 to 100.".to_owned()));
    }
    Ok(level)
}

fn stepped(level: u8, delta: i8, cap: u8) -> u8 {
    let new = (i16::from(level) + i16::from(delta)).clamp(0, i16::from(cap));
    u8::try_from(new).unwrap_or(0)
}

fn average(levels: impl IntoIterator<Item = u8>) -> u8 {
    let (sum, count) =
        levels.into_iter().fold((0_u32, 0_u32), |(sum, n), v| (sum + u32::from(v), n + 1));
    u8::try_from(sum / count.max(1)).unwrap_or(100)
}

fn bit(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

async fn rendering(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: Args<'_>,
) -> Result<SoapResponse> {
    c.household.call(To::Room(room), Service::RenderingControl, action, args).await
}

async fn group_rendering(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: Args<'_>,
) -> Result<SoapResponse> {
    c.household.call(To::Coordinator(room), Service::GroupRenderingControl, action, args).await
}

async fn read(c: &SonosController, room: &RoomId) -> Result<u8> {
    rendering(c, room, "GetVolume", &[MASTER]).await?.number("CurrentVolume")
}

async fn write(c: &SonosController, room: &RoomId, level: u8) -> Result<()> {
    let level = level.to_string();
    rendering(c, room, "SetVolume", &[MASTER, ("DesiredVolume", &level)]).await.map(drop)
}

async fn is_fixed(c: &SonosController, room: &RoomId) -> Result<bool> {
    let answer = optional(rendering(c, room, "GetOutputFixed", &[]).await)?;
    Ok(answer.is_some_and(|a| a.flag("CurrentFixed").unwrap_or(false)))
}
