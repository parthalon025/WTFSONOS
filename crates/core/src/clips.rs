use std::{net::SocketAddr, time::Duration};

use async_trait::async_trait;

use crate::{error::Result, types::Announcement};

/// Makes an announcement available to speakers over HTTP. Implemented by `wtfsonos-pc-audio`, which
/// owns the local web server and the Windows voices.
#[async_trait]
pub trait ClipHost: Send + Sync {
    /// Serves the sound to `speakers` only, until the returned clip is dropped.
    async fn host(
        &self,
        announcement: &Announcement,
        speakers: &[SocketAddr],
    ) -> Result<HostedClip>;
}

pub struct HostedClip {
    pub url: String,
    pub duration: Duration,
    /// Stops serving when dropped.
    pub guard: Box<dyn Send + Sync>,
}
