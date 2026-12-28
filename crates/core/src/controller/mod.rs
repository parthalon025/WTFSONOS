//! The one interface to the speakers. The window, tray and MCP server call only [`Controller`].

pub(crate) mod control;
pub(crate) mod library;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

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

            /// The room a room or group name or id stands for, from the groups as they are now.
            /// See `Topology::named`.
            async fn find_room(&self, target: &str) -> Result<RoomId>;
            /// The rooms playing together with this one and itself, the leading one first. Only
            /// the groups are read, so it answers at once.
            async fn grouped_with(&self, room: RoomId) -> Result<Vec<RoomId>>;
            /// Work that follows every poll: hold locked volumes and record what was played.
            /// The poller passes the system it has just read.
            async fn maintain(&self, system: &System) -> Result<()>;
            /// Remember what a room is playing, before replacing it.
            async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot>;
            /// Put a room back as it was.
            async fn restore_playback(&self, snapshot: PlaybackSnapshot) -> Result<()>;
            /// Album art, fetched only from known speakers and only when it is an image.
            async fn load_art(&self, art: ArtId) -> Result<Art>;
        }

        #[async_trait]
        impl Controller for SonosController {
            $($(async fn $name(&self, $($arg: $ty),*) -> Result<$ret> {
                $area::$module::$name(self, $($arg),*).await
            })*)*

            async fn find_room(&self, target: &str) -> Result<RoomId> {
                self.household.refresh().await?.named(target)
            }
            async fn grouped_with(&self, room: RoomId) -> Result<Vec<RoomId>> {
                let topology = self.household.refresh().await?;
                Ok(topology.group_of(&room)?.rooms.iter().map(|r| r.id.clone()).collect())
            }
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
    /// Who edits which list, in this process. See `library::turn`.
    pub(crate) turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl SonosController {
    pub fn new(config: ControllerConfig) -> Result<Self> {
        let ControllerConfig { caller, store, discovery, clips, timeout } = config;
        let soap = SoapClient::new(timeout)?;
        let household = Household::new(soap, discovery, store.clone(), caller);
        let (cache, turns) = (control::Cache::default(), Mutex::default());
        Ok(Self { household, store, cache, clips, turns })
    }
}
