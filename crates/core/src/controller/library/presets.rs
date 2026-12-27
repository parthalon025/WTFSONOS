use super::{items, queue, snapshot};
use crate::{
    controller::{SonosController, control},
    error::{Error, Result},
    household::To,
    soap::Service,
    store::Presets,
    types::{
        ItemId, PlayMode, Preset, PresetContents, PresetId, PresetItem, PresetRoom, RoomId, Sound,
        SoundChange,
    },
};

pub async fn list_presets(c: &SonosController) -> Result<Vec<Preset>> {
    Ok(c.store.read::<Presets>()?.presets)
}

/// The listening settings. Limits, line-out and room correction are setup, and stay as they are.
fn changes(sound: &Sound) -> Vec<SoundChange> {
    use SoundChange as C;
    [
        sound.bass.map(C::Bass),
        sound.treble.map(C::Treble),
        sound.loudness.map(C::Loudness),
        sound.balance.map(C::Balance),
        sound.night_sound.map(C::NightSound),
        sound.speech_enhancement.map(C::SpeechEnhancement),
        sound.lip_sync.map(C::LipSync),
        sound.surrounds_enabled.map(C::SurroundsEnabled),
        sound.surround_tv_level.map(C::SurroundTvLevel),
        sound.surround_music_level.map(C::SurroundMusicLevel),
        sound.surround_music_mode.map(C::SurroundMusicMode),
        sound.sub_enabled.map(C::SubEnabled),
        sound.sub_level.map(C::SubLevel),
        sound.height_level.map(C::HeightLevel),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The favorite or station the group plays. A queue or an input has no lasting id to keep.
async fn playing(c: &SonosController, lead: &RoomId) -> Result<Option<PresetItem>> {
    let to = To::Coordinator(lead);
    let uri = queue::media(c, to).await?.uri;
    let mut saved = items::browse_all(c, "FV:2").await?;
    saved.extend(items::browse_all(c, "R:0/0").await?);
    let Some(object) =
        saved.into_iter().find(|o| o.resource.as_ref().is_some_and(|r| r.uri == uri))
    else {
        return Ok(None);
    };
    let action = "GetTransportSettings";
    let settings = c.household.call(to, Service::AvTransport, action, &[]).await?;
    let shuffle = settings.text("PlayMode")?.starts_with("SHUFFLE");
    Ok(Some(PresetItem { id: ItemId(object.id), title: object.title, shuffle }))
}

pub async fn capture_preset(
    c: &SonosController,
    room: RoomId,
    name: String,
) -> Result<PresetContents> {
    let topology = c.household.refresh().await?;
    let group = topology.group_of(&room)?;
    let mut rooms = Vec::new();
    for zone in &group.rooms {
        let volume = Some(snapshot::volume(c, &zone.id).await?);
        let sound = changes(&control::sound::get_sound(c, zone.id.clone()).await?);
        rooms.push(PresetRoom { room: zone.id.clone(), volume, sound });
    }
    let item = playing(c, &group.coordinator().id).await?;
    // A draft may have no name yet: `save_preset` asks for one.
    Ok(PresetContents { name: name.trim().to_owned(), rooms, item })
}

fn check(mut preset: PresetContents) -> Result<PresetContents> {
    preset.name = items::name(&preset.name)?.to_owned();
    let invalid = |message: &str| Err(Error::InvalidInput(message.to_owned()));
    if preset.rooms.is_empty() {
        return invalid("Choose at least one room.");
    }
    let mut seen: Vec<_> = preset.rooms.iter().map(|r| &r.room).collect();
    seen.sort_unstable();
    seen.dedup();
    if seen.len() != preset.rooms.len() {
        return invalid("Each room can be in a preset once.");
    }
    if preset.rooms.iter().any(|r| r.volume.is_some_and(|v| v > 100)) {
        return invalid("The volume must be 0 to 100.");
    }
    Ok(preset)
}

pub async fn save_preset(
    c: &SonosController,
    id: Option<PresetId>,
    preset: PresetContents,
) -> Result<Preset> {
    let contents = check(preset)?;
    let mut saved = None;
    c.store.update::<Presets>(|document| {
        let preset = match &id {
            Some(id) => {
                let existing = document.presets.iter_mut().find(|p| p.id == *id);
                let existing = existing.ok_or(Error::ItemNotFound)?;
                existing.contents = contents.clone();
                existing.clone()
            }
            None => {
                let used = document
                    .presets
                    .iter()
                    .filter_map(|p| p.id.as_str().strip_prefix("preset-")?.parse::<u32>().ok());
                let id = PresetId(format!("preset-{}", used.max().unwrap_or(0) + 1));
                let preset = Preset { id, contents: contents.clone() };
                document.presets.push(preset.clone());
                preset
            }
        };
        saved = Some(preset);
        Ok(())
    })?;
    saved.ok_or(Error::ItemNotFound)
}

pub async fn delete_preset(c: &SonosController, id: PresetId) -> Result<()> {
    c.store.update::<Presets>(|document| {
        let before = document.presets.len();
        document.presets.retain(|p| p.id != id);
        if document.presets.len() == before { Err(Error::ItemNotFound) } else { Ok(()) }
    })?;
    Ok(())
}

/// Groups the rooms, sets levels and sound, then starts the content, so nothing starts too loud.
/// Rooms that are gone are left out, and reported once the rest is done.
pub async fn apply_preset(c: &SonosController, id: PresetId) -> Result<()> {
    let presets = c.store.read::<Presets>()?.presets;
    let preset = presets.into_iter().find(|p| p.id == id).ok_or(Error::ItemNotFound)?.contents;
    let topology = c.household.refresh().await?;
    let present: Vec<_> = preset.rooms.iter().filter(|r| topology.room(&r.room).is_ok()).collect();
    let lead = present.first().ok_or(Error::RoomNotFound)?.room.clone();
    // Looked up first: an item that is gone must not leave the rooms half changed.
    let content = match &preset.item {
        Some(item) => Some((items::resolve(c, &item.id, Some(&lead)).await?, item.shuffle)),
        None => None,
    };
    let old_lead = &topology.group_of(&lead)?.coordinator().id;
    if !present.iter().any(|r| r.room == *old_lead) {
        // The lead follows a room outside the preset, whose music must go on without it.
        control::groups::detach(c, &lead).await?;
    }
    let others = present.iter().skip(1).map(|r| r.room.clone()).collect();
    control::groups::set_group_members(c, lead.clone(), others).await?;
    for room in &present {
        if let Some(level) = room.volume {
            control::volume::set_room_volume(c, room.room.clone(), level).await?;
        }
        for &change in &room.sound {
            control::sound::set_sound(c, room.room.clone(), change).await?;
        }
    }
    if let Some((what, shuffle)) = content {
        // Added while shuffle is on, the music would be scattered, and turning it off afterwards
        // does not put it back in order.
        if !what.is_stream() {
            queue::unshuffle(c, &lead).await?;
        }
        queue::play(c, &lead, &what, PlayMode::Replace).await?;
        // A stream has no order to shuffle.
        if !what.is_stream() {
            control::playback::set_shuffle(c, lead, shuffle).await?;
        }
    }
    if present.len() == preset.rooms.len() { Ok(()) } else { Err(Error::RoomNotFound) }
}
