//! Joining, leaving and moving music. Every command reads the groups first, because another app may
//! have changed them.

use super::join_all;
use crate::{
    controller::SonosController, error::Result, household::To, soap::Service, types::RoomId,
};

pub async fn join_room(c: &SonosController, room: RoomId, with: RoomId) -> Result<()> {
    let topology = c.household.refresh().await?;
    topology.room(&room)?;
    let group = topology.group_of(&with)?;
    if group.rooms.iter().any(|r| r.id == room) {
        return Ok(());
    }
    attach(c, &room, &group.coordinator().id).await?;
    regrouped(c).await
}

pub async fn leave_group(c: &SonosController, room: RoomId) -> Result<()> {
    let topology = c.household.refresh().await?;
    let group = topology.group_of(&room)?;
    match &group.rooms[..] {
        [_] => return Ok(()),
        // The next room takes over, so the others keep playing.
        [lead, next, ..] if lead.id == room => delegate(c, &room, &next.id, false).await?,
        _ => detach(c, &room).await?,
    }
    regrouped(c).await
}

pub async fn set_group_members(
    c: &SonosController,
    coordinator: RoomId,
    members: Vec<RoomId>,
) -> Result<()> {
    let topology = c.household.refresh().await?;
    for room in &members {
        topology.room(room)?;
    }
    let group = topology.group_of(&coordinator)?;
    let wanted = |room: &RoomId| *room == coordinator || members.contains(room);
    let in_group = |room: &RoomId| group.rooms.iter().any(|r| r.id == *room);
    let old_lead = &group.coordinator().id;
    let mut lead = old_lead;
    if !wanted(lead) {
        // The music stays with the rooms that stay.
        delegate(c, old_lead, &coordinator, false).await?;
        lead = &coordinator;
    }
    // One speaker that fails must not keep the others from moving.
    let mut outcome = Ok(());
    for zone in group.rooms.iter().filter(|r| !wanted(&r.id) && r.id != *old_lead) {
        outcome = outcome.and(detach(c, &zone.id).await);
    }
    for zone in topology.rooms().filter(|r| wanted(&r.id) && !in_group(&r.id)) {
        outcome = outcome.and(attach(c, &zone.id, lead).await);
    }
    regrouped(c).await?;
    outcome
}

pub async fn group_all(c: &SonosController, coordinator: RoomId) -> Result<()> {
    let topology = c.household.refresh().await?;
    let everyone = topology.rooms().map(|r| r.id.clone()).collect();
    set_group_members(c, coordinator, everyone).await
}

pub async fn ungroup_all(c: &SonosController) -> Result<()> {
    let topology = c.household.refresh().await?;
    let followers = topology.groups.iter().flat_map(|g| &g.rooms[1..]);
    let left = join_all(followers.map(|zone| detach(c, &zone.id)).collect()).await;
    regrouped(c).await?;
    left.into_iter().collect()
}

pub async fn move_playback(
    c: &SonosController,
    from: RoomId,
    to: RoomId,
    keep_source_joined: bool,
) -> Result<()> {
    let topology = c.household.refresh().await?;
    topology.room(&to)?;
    let group = topology.group_of(&from)?;
    if from == to {
        return Ok(());
    }
    let lead = &group.coordinator().id;
    if !group.rooms.iter().any(|r| r.id == to) {
        attach(c, &to, lead).await?;
        regrouped(c).await?;
    }
    if from == *lead {
        delegate(c, &from, &to, keep_source_joined).await?;
    } else if !keep_source_joined {
        // Another room leads and keeps the music going: only `from` has to go.
        detach(c, &from).await?;
    }
    regrouped(c).await
}

/// Makes `room` follow the group led by `lead`.
async fn attach(c: &SonosController, room: &RoomId, lead: &RoomId) -> Result<()> {
    let uri = format!("x-rincon:{lead}");
    let args = [("CurrentURI", uri.as_str()), ("CurrentURIMetaData", "")];
    let to = To::Room(room);
    c.household.call(to, Service::AvTransport, "SetAVTransportURI", &args).await.map(drop)
}

/// Puts `room` on its own.
pub(crate) async fn detach(c: &SonosController, room: &RoomId) -> Result<()> {
    let action = "BecomeCoordinatorOfStandaloneGroup";
    c.household.call(To::Room(room), Service::AvTransport, action, &[]).await.map(drop)
}

/// Hands the group's music and lead from `lead` to `new`, which is already in the group.
async fn delegate(c: &SonosController, lead: &RoomId, new: &RoomId, rejoin: bool) -> Result<()> {
    let args = [
        ("NewCoordinator", new.as_str()),
        ("RejoinGroup", if rejoin { "1" } else { "0" }),
        ("ClearSource", "0"),
    ];
    let to = To::Coordinator(lead);
    c.household.call(to, Service::AvTransport, "DelegateGroupCoordinationTo", &args).await.map(drop)
}

async fn regrouped(c: &SonosController) -> Result<()> {
    c.household.refresh().await.map(drop)
}
