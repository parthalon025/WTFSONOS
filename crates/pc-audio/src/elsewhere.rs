//! Stands in for the Windows parts on other systems, so that the crates built on this one can be
//! built and tested there. Nothing here does anything.

pub(crate) mod windows {
    use wtfsonos_core::{
        Error, Result,
        types::{AudioOutput, OutputId},
    };

    use crate::devices::{Capture, Devices, Usage};

    pub(crate) struct WindowsDevices;

    impl Devices for WindowsDevices {
        fn outputs(&self) -> Result<Vec<AudioOutput>> {
            Ok(Vec::new())
        }
        fn default_output(&self) -> Result<Option<OutputId>> {
            Ok(None)
        }
        fn usage(&self, _: &OutputId) -> Result<Usage> {
            Err(Error::ItemNotFound)
        }
        fn name(&self, _: &OutputId) -> Result<String> {
            Err(Error::ItemNotFound)
        }
        fn set_name(&self, _: &OutputId, _: &str) -> Result<()> {
            Err(Error::ItemNotFound)
        }
        fn set_default_output(&self, _: &OutputId) -> Result<()> {
            Err(Error::ItemNotFound)
        }
        fn capture(&self, _: &OutputId) -> Result<Box<dyn Capture>> {
            Err(Error::ItemNotFound)
        }
    }
}

pub(crate) mod speech {
    use wtfsonos_core::{Error, Result};

    pub(crate) fn speak(_: &str) -> Result<Vec<u8>> {
        Err(Error::NotSupported("spoken announcements".to_owned()))
    }
}

pub(crate) mod assistants {
    use std::sync::Arc;

    use async_trait::async_trait;
    use wtfsonos_core::{
        Error, Result,
        types::{AudioOutput, PcAudioRoute, PcAudioStatus, RoomId},
    };

    use crate::PcAudio;

    pub(crate) fn pipe_name() -> String {
        String::new()
    }

    pub(crate) async fn serve(_: Arc<dyn PcAudio>, _: &str) -> Result<()> {
        Err(Error::NotSupported("PC sound".to_owned()))
    }

    /// There is no app to reach.
    pub(crate) struct AppPcAudio(#[allow(dead_code)] pub String);

    #[async_trait]
    impl PcAudio for AppPcAudio {
        async fn outputs(&self) -> Result<Vec<AudioOutput>> {
            Err(Error::AppNotRunning)
        }
        async fn status(&self) -> Result<PcAudioStatus> {
            Err(Error::AppNotRunning)
        }
        async fn set_route(&self, _: Option<PcAudioRoute>) -> Result<PcAudioStatus> {
            Err(Error::AppNotRunning)
        }
        async fn send_now(&self, _: RoomId, _: bool) -> Result<PcAudioStatus> {
            Err(Error::AppNotRunning)
        }
        async fn stop(&self) -> Result<PcAudioStatus> {
            Err(Error::AppNotRunning)
        }
    }
}
