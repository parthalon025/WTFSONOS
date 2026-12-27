use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{DeviceControlChange, DeviceControls, DeviceDetails, RoomId, SpeakerUpdate},
};

pub async fn rename_room(_: &SonosController, _room: RoomId, _name: String) -> Result<()> {
    Err(Error::NotImplemented("rename_room"))
}

pub async fn get_device_details(_: &SonosController, _room: RoomId) -> Result<Vec<DeviceDetails>> {
    Err(Error::NotImplemented("get_device_details"))
}

pub async fn get_device_controls(_: &SonosController, _room: RoomId) -> Result<DeviceControls> {
    Err(Error::NotImplemented("get_device_controls"))
}

pub async fn set_device_control(
    _: &SonosController,
    _room: RoomId,
    _change: DeviceControlChange,
) -> Result<()> {
    Err(Error::NotImplemented("set_device_control"))
}

pub async fn check_speaker_update(_: &SonosController) -> Result<SpeakerUpdate> {
    Err(Error::NotImplemented("check_speaker_update"))
}
