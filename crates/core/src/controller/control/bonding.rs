//! Stereo pairs, surrounds and subs. The household refuses all of it for assistants.

use super::capabilities::{PlayerInfo, player_infos};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::{Args, Service},
    topology::Zone,
    types::{BondingOptions, Player, PlayerId, PlayerRole, RoomId},
};

pub async fn get_bonding_options(c: &SonosController, room: RoomId) -> Result<BondingOptions> {
    let topology = c.household.refresh().await?;
    let zone = topology.room(&room)?;
    let rooms: Vec<&Zone> = topology.rooms().collect();
    let primaries: Vec<_> = rooms.iter().map(|r| r.primary()).collect();
    let primaries = player_infos(c, &primaries).await;
    let mine = rooms
        .iter()
        .zip(&primaries)
        .find_map(|(r, info)| (r.id == room).then_some(info.clone()))
        .ok_or(Error::RoomNotFound)?;
    // Only a speaker on its own can be bonded to another.
    let singles =
        || rooms.iter().zip(&primaries).filter(|(r, _)| r.id != room && r.players.len() == 1);
    let has = |role: PlayerRole| zone.players.iter().any(|p| p.role == role);
    let theater_surrounds = has(PlayerRole::SurroundLeft) || has(PlayerRole::SurroundRight);

    let mut options = BondingOptions {
        can_separate_pair: has(PlayerRole::PairRight),
        can_remove_surrounds: theater_surrounds,
        ..Default::default()
    };
    if zone.players.len() == 1 && mine.can_pair() {
        let matching = |info: &PlayerInfo| {
            info.can_pair() && info.model_number == mine.model_number && !info.model.is_empty()
        };
        options.pair_with =
            singles().filter(|(_, info)| matching(info)).map(|(r, _)| r.id.clone()).collect();
    }
    if mine.is_home_theater() && !theater_surrounds {
        let fit: Vec<_> =
            singles().filter(|(_, info)| info.can_surround() && !info.model.is_empty()).collect();
        // Surrounds come as two of one model.
        let twins = |number: &str| fit.iter().filter(|(_, i)| i.model_number == number).count();
        options.surrounds = fit
            .iter()
            .filter(|(_, info)| twins(&info.model_number) >= 2)
            .map(|(r, _)| r.id.clone())
            .collect();
    }

    let subs: Vec<_> = zone.players.iter().filter(|p| p.role == PlayerRole::Sub).collect();
    // A soundbar or the Amp takes two subs, other rooms one.
    let room_for_sub = subs.len() < if mine.is_home_theater() { 2 } else { 1 };
    if room_for_sub && !mine.is_portable() {
        let spare = player_infos(c, &topology.spare.iter().collect::<Vec<_>>()).await;
        options.subs = topology
            .spare
            .iter()
            .zip(spare)
            .filter(|(_, info)| info.is_sub())
            .map(|(p, info)| Player {
                id: p.id.clone(),
                model: info.model.clone(),
                role: PlayerRole::Sub,
            })
            .collect();
    }
    let bonded = player_infos(c, &subs).await;
    options.removable_subs = subs
        .iter()
        .zip(bonded)
        .map(|(p, info)| Player { id: p.id.clone(), model: info.model.clone(), role: p.role })
        .collect();
    Ok(options)
}

pub async fn create_stereo_pair(c: &SonosController, left: RoomId, right: RoomId) -> Result<()> {
    let options = get_bonding_options(c, left.clone()).await?;
    if !options.pair_with.contains(&right) {
        return Err(invalid("Choose two single speakers of the same model."));
    }
    let map = format!("{left}:LF,LF;{right}:RF,RF");
    change(c, &left, "AddBondedZones", &[("ChannelMapSet", &map)]).await
}

pub async fn separate_stereo_pair(c: &SonosController, room: RoomId) -> Result<()> {
    if !get_bonding_options(c, room.clone()).await?.can_separate_pair {
        return Err(invalid("That room is not a stereo pair."));
    }
    let args = [("ChannelMapSet", ""), ("KeepGrouped", "0")];
    change(c, &room, "RemoveBondedZones", &args).await
}

pub async fn add_surrounds(
    c: &SonosController,
    room: RoomId,
    left: RoomId,
    right: RoomId,
) -> Result<()> {
    let options = get_bonding_options(c, room.clone()).await?;
    let topology = c.household.topology().await?;
    let chosen = [topology.room(&left)?.primary(), topology.room(&right)?.primary()];
    let infos = player_infos(c, &chosen).await;
    let fit = [&left, &right].iter().all(|r| options.surrounds.contains(r));
    if !fit || left == right || infos[0].model_number != infos[1].model_number {
        return Err(invalid("Choose two single speakers of the same model for a soundbar."));
    }
    let map = format!("{room}:LF,RF;{left}:LR;{right}:RR");
    change(c, &room, "AddHTSatellite", &[("HTSatChanMapSet", &map)]).await
}

pub async fn remove_surrounds(c: &SonosController, room: RoomId) -> Result<()> {
    let topology = c.household.refresh().await?;
    let surrounds: Vec<PlayerId> = topology
        .room(&room)?
        .players
        .iter()
        .filter(|p| matches!(p.role, PlayerRole::SurroundLeft | PlayerRole::SurroundRight))
        .map(|p| p.id.clone())
        .collect();
    if surrounds.is_empty() {
        return Err(invalid("That room has no surrounds."));
    }
    let mut outcome = Ok(());
    for satellite in surrounds {
        let args = [("SatRoomUUID", satellite.as_str())];
        outcome = outcome.and(change(c, &room, "RemoveHTSatellite", &args).await);
    }
    outcome
}

pub async fn add_sub(c: &SonosController, room: RoomId, sub: PlayerId) -> Result<()> {
    if !get_bonding_options(c, room.clone()).await?.subs.iter().any(|p| p.id == sub) {
        return Err(invalid("That Sub cannot be added to this room."));
    }
    let map = format!("{room}:LF,RF;{sub}:SW");
    change(c, &room, "AddHTSatellite", &[("HTSatChanMapSet", &map)]).await
}

pub async fn remove_sub(c: &SonosController, room: RoomId, sub: PlayerId) -> Result<()> {
    if !get_bonding_options(c, room.clone()).await?.removable_subs.iter().any(|p| p.id == sub) {
        return Err(invalid("That Sub is not part of this room."));
    }
    change(c, &room, "RemoveHTSatellite", &[("SatRoomUUID", sub.as_str())]).await
}

/// Bonding requests go to the room's primary player. The rooms are read again afterwards.
async fn change(c: &SonosController, room: &RoomId, action: &str, args: Args<'_>) -> Result<()> {
    c.household.call(To::Room(room), Service::DeviceProperties, action, args).await?;
    c.household.refresh().await.map(drop)
}

fn invalid(message: &str) -> Error {
    Error::InvalidInput(message.to_owned())
}
