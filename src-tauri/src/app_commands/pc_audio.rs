use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime};
use wtfsonos_core::{
    Result,
    types::{AudioOutput, PcAudioRoute, PcAudioStatus, RoomId},
};
use wtfsonos_pc_audio::LocalPcAudio;

use crate::{AppState, speaker_commands::tell_settings};

fn sound<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<dyn LocalPcAudio>> {
    app.state::<AppState>().pc_audio.clone()
}

pub async fn list_audio_outputs<R: Runtime>(app: &AppHandle<R>) -> Result<Vec<AudioOutput>> {
    sound(app)?.outputs().await
}

pub async fn get_pc_audio<R: Runtime>(app: &AppHandle<R>) -> Result<PcAudioStatus> {
    sound(app)?.status().await
}

pub async fn set_pc_audio_route<R: Runtime>(
    app: &AppHandle<R>,
    route: Option<PcAudioRoute>,
) -> Result<PcAudioStatus> {
    let status = sound(app)?.set_route(route).await?;
    // The route is saved with the settings.
    tell_settings(app, &app.state::<AppState>().store);
    Ok(status)
}

pub async fn send_pc_sound<R: Runtime>(
    app: &AppHandle<R>,
    room: RoomId,
    only_this_room: bool,
) -> Result<PcAudioStatus> {
    let sound = sound(app)?;
    app.state::<AppState>().poller.during(sound.send_now(room, only_this_room)).await
}

pub async fn stop_pc_sound<R: Runtime>(app: &AppHandle<R>) -> Result<PcAudioStatus> {
    let sound = sound(app)?;
    app.state::<AppState>().poller.during(sound.stop()).await
}
