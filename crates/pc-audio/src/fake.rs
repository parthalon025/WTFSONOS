use async_trait::async_trait;
use tokio::sync::watch;
use wtfsonos_core::{
    Result,
    types::{AudioOutput, PcAudioRoute, PcAudioState, PcAudioStatus, RoomId},
};

use crate::{LocalPcAudio, PcAudio};

/// Keeps the status in memory and never touches Windows or a speaker.
pub struct FakePcAudio {
    status: watch::Sender<PcAudioStatus>,
}

impl Default for FakePcAudio {
    fn default() -> Self {
        Self { status: watch::Sender::new(PcAudioStatus::default()) }
    }
}

impl FakePcAudio {
    fn change(&self, change: impl FnOnce(&mut PcAudioStatus)) -> PcAudioStatus {
        self.status.send_modify(change);
        self.status.borrow().clone()
    }
}

fn idle(route: Option<&PcAudioRoute>) -> PcAudioState {
    if route.is_some() { PcAudioState::Waiting } else { PcAudioState::Off }
}

#[async_trait]
impl PcAudio for FakePcAudio {
    async fn outputs(&self) -> Result<Vec<AudioOutput>> {
        let output = |id: &str, name: &str, is_default| AudioOutput {
            id: id.into(),
            name: name.to_owned(),
            is_default,
            active: true,
        };
        Ok(vec![output("fake-1", "Speakers", true), output("fake-2", "Digital Output", false)])
    }

    async fn status(&self) -> Result<PcAudioStatus> {
        Ok(self.status.borrow().clone())
    }

    async fn set_route(&self, route: Option<PcAudioRoute>) -> Result<PcAudioStatus> {
        Ok(self.change(|s| {
            s.state = idle(route.as_ref());
            s.route = route;
        }))
    }

    async fn send_now(&self, room: RoomId, _: bool) -> Result<PcAudioStatus> {
        Ok(self.change(|s| s.state = PcAudioState::Streaming { room }))
    }

    async fn stop(&self) -> Result<PcAudioStatus> {
        Ok(self.change(|s| s.state = idle(s.route.as_ref())))
    }
}

impl LocalPcAudio for FakePcAudio {
    fn changes(&self) -> watch::Receiver<PcAudioStatus> {
        self.status.subscribe()
    }
}
