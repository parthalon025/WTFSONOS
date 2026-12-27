//! What PC sound asks of a speaker, through the control core.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use wtfsonos_core::{
    Controller, Error, Result,
    types::{PlaybackSnapshot, PlaybackState, PlayerId, PlayerRole, RoomId},
};

use crate::stream::PC_SOUND_PATH;

/// What a room plays, as far as PC sound cares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Playing {
    /// A stream from this app.
    Ours { stopped: bool },
    /// Nothing is even chosen, as after a restart of the speaker.
    Nothing,
    /// Someone chose something else, playing or not.
    Other,
}

impl From<&PlaybackSnapshot> for Playing {
    fn from(snapshot: &PlaybackSnapshot) -> Self {
        if snapshot.uri.contains(PC_SOUND_PATH) {
            let stopped = matches!(snapshot.state, PlaybackState::Stopped | PlaybackState::Paused);
            Self::Ours { stopped }
        } else if snapshot.uri.is_empty() {
            Self::Nothing
        } else {
            Self::Other
        }
    }
}

#[derive(Clone)]
pub(crate) struct Speaker(pub Arc<dyn Controller>);

impl Speaker {
    /// What the room's group plays. Its `room` is the room that leads the group, because that is
    /// the speaker which fetches the sound for all of them.
    pub async fn now(&self, room: &RoomId) -> Result<PlaybackSnapshot> {
        let snapshot = self.0.capture_playback(room.clone()).await?;
        if snapshot.coordinator == snapshot.room {
            return Ok(snapshot);
        }
        self.0.capture_playback(snapshot.coordinator).await
    }

    /// Puts back what a room was playing before PC sound, unless a person has chosen something else
    /// since. `quietly` keeps music from starting by itself.
    pub async fn give_back(&self, mut saved: PlaybackSnapshot, quietly: bool) -> Result<()> {
        let now = self.0.capture_playback(saved.room.clone()).await?;
        if !matches!(Playing::from(&now), Playing::Ours { .. }) {
            return Ok(());
        }
        // The volume may be hours old, and people change it while the PC plays.
        (saved.volume, saved.muted) = (now.volume, now.muted);
        if quietly && saved.state != PlaybackState::Stopped {
            saved.state = PlaybackState::Paused;
        }
        self.0.restore_playback(saved).await
    }

    /// Where the room's main speaker is.
    pub async fn address(&self, room: &RoomId) -> Result<IpAddr> {
        let players = self.0.get_device_details(room.clone()).await?;
        let main = PlayerId::from(room);
        let address = players
            .iter()
            .find(|p| p.id == main || p.role == PlayerRole::Primary)
            .map(|p| p.address.as_str())
            .ok_or(Error::RoomNotFound)?;
        let parsed = address.parse().or_else(|_| address.parse().map(|a: SocketAddr| a.ip()));
        parsed.map_err(|_| Error::BadResponse("the speaker's address".to_owned()))
    }

    /// The room's name, from the last known rooms if possible.
    pub async fn name(&self, room: &RoomId) -> Result<String> {
        let name = |system: wtfsonos_core::types::System| {
            system.rooms.into_iter().find(|r| r.id == *room).map(|r| r.name)
        };
        if let Ok(Some(known)) = self.0.get_cached_system().await
            && let Some(name) = name(known)
        {
            return Ok(name);
        }
        name(self.0.get_system().await?).ok_or(Error::RoomNotFound)
    }
}
