use tauri::{AppHandle, Runtime};
use wtfsonos_core::{
    Error, Result,
    types::{AudioOutput, PcAudioRoute, PcAudioStatus, RoomId},
};

pub async fn list_audio_outputs<R: Runtime>(_: &AppHandle<R>) -> Result<Vec<AudioOutput>> {
    Err(Error::NotImplemented("list_audio_outputs"))
}

pub async fn get_pc_audio<R: Runtime>(_: &AppHandle<R>) -> Result<PcAudioStatus> {
    Err(Error::NotImplemented("get_pc_audio"))
}

pub async fn set_pc_audio_route<R: Runtime>(
    _: &AppHandle<R>,
    _route: Option<PcAudioRoute>,
) -> Result<PcAudioStatus> {
    Err(Error::NotImplemented("set_pc_audio_route"))
}

pub async fn send_pc_sound<R: Runtime>(_: &AppHandle<R>, _room: RoomId) -> Result<PcAudioStatus> {
    Err(Error::NotImplemented("send_pc_sound"))
}

pub async fn stop_pc_sound<R: Runtime>(_: &AppHandle<R>) -> Result<PcAudioStatus> {
    Err(Error::NotImplemented("stop_pc_sound"))
}
