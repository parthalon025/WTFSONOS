use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Preset, PresetContents, PresetId, RoomId},
};

pub async fn list_presets(_: &SonosController) -> Result<Vec<Preset>> {
    Err(Error::NotImplemented("list_presets"))
}

pub async fn capture_preset(
    _: &SonosController,
    _room: RoomId,
    _name: String,
) -> Result<PresetContents> {
    Err(Error::NotImplemented("capture_preset"))
}

pub async fn save_preset(
    _: &SonosController,
    _id: Option<PresetId>,
    _preset: PresetContents,
) -> Result<Preset> {
    Err(Error::NotImplemented("save_preset"))
}

pub async fn apply_preset(_: &SonosController, _id: PresetId) -> Result<()> {
    Err(Error::NotImplemented("apply_preset"))
}

pub async fn delete_preset(_: &SonosController, _id: PresetId) -> Result<()> {
    Err(Error::NotImplemented("delete_preset"))
}
