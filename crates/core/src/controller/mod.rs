//! The one interface to the speakers. The window, tray and MCP server call only [`Controller`].

pub(crate) mod control;
pub(crate) mod library;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;

use crate::{
    clips::ClipHost,
    discovery::Discovery,
    error::Result,
    household::{Caller, Household},
    soap::SoapClient,
    store::Store,
    types::*,
};

/// An image ready to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Art {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

macro_rules! define_controller {
    ($($area:ident :: $module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => {
        /// Every speaker command, from `with_speaker_commands!`, and a few calls that only the
        /// shell and PC sound make.
        #[async_trait]
        pub trait Controller: Send + Sync {
            $($($(#[$doc])* async fn $name(&self, $($arg: $ty),*) -> Result<$ret>;)*)*

            /// Work that follows every poll: hold locked volumes and record what was played.
            /// The poller passes the system it has just read.
            async fn maintain(&self, system: &System) -> Result<()>;
            /// Remember what a room is playing, before replacing it.
            async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot>;
            /// Put a room back as it was.
            async fn restore_playback(&self, snapshot: PlaybackSnapshot) -> Result<()>;
            /// Make the group play its queue again, at the track it last played there. It does
            /// not start playing.
            async fn return_to_queue(&self, room: RoomId) -> Result<()>;
            /// Album art, fetched only from known speakers and only when it is an image.
            async fn load_art(&self, art: ArtId) -> Result<Art>;
        }

        #[async_trait]
        impl Controller for SonosController {
            $($(async fn $name(&self, $($arg: $ty),*) -> Result<$ret> {
                $area::$module::$name(self, $($arg),*).await
            })*)*

            async fn maintain(&self, system: &System) -> Result<()> {
                // Neither may stop the other.
                let held = control::volume::hold_locked_volumes(self, system).await;
                let recorded = library::history::record_played(self, system).await;
                held.and(recorded)
            }
            async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot> {
                library::snapshot::capture_playback(self, room).await
            }
            async fn restore_playback(&self, snapshot: PlaybackSnapshot) -> Result<()> {
                library::snapshot::restore_playback(self, snapshot).await
            }
            async fn return_to_queue(&self, room: RoomId) -> Result<()> {
                library::queue::return_to_queue(self, room).await
            }
            async fn load_art(&self, art: ArtId) -> Result<Art> {
                control::art::load_art(self, art).await
            }
        }
    };
}
crate::with_speaker_commands!(define_controller);

pub struct ControllerConfig {
    pub caller: Caller,
    pub store: Store,
    pub discovery: Arc<dyn Discovery>,
    /// Without it, announcements are not supported.
    pub clips: Option<Arc<dyn ClipHost>>,
    /// How long one request to a speaker may take.
    pub timeout: Duration,
}

/// [`Controller`] over local UPnP.
pub struct SonosController {
    pub(crate) household: Household,
    pub(crate) store: Store,
    pub(crate) cache: control::Cache,
    pub(crate) clips: Option<Arc<dyn ClipHost>>,
}

impl SonosController {
    pub fn new(config: ControllerConfig) -> Result<Self> {
        let ControllerConfig { caller, store, discovery, clips, timeout } = config;
        let soap = SoapClient::new(timeout)?;
        let household = Household::new(soap, discovery, store.clone(), caller);
        Ok(Self { household, store, cache: control::Cache::default(), clips })
    }
}
