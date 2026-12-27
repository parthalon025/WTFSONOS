//! What PC sound asks of a speaker, through the control core.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use async_trait::async_trait;
use wtfsonos_core::{
    Controller, Error, Result,
    types::{PlaybackSnapshot, PlaybackState, PlayerId, RoomId, System},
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

/// The few commands PC sound gives, out of the many a [`Controller`] has.
#[async_trait]
pub(crate) trait RoomCommands: Send + Sync {
    async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot>;
    async fn restore_playback(&self, playback: PlaybackSnapshot) -> Result<()>;
    /// Plays an address in the whole group of a room.
    async fn play_url(&self, room: RoomId, url: String) -> Result<()>;
    /// Where the room's main speaker is.
    async fn address(&self, room: &RoomId) -> Result<IpAddr>;
    async fn name(&self, room: &RoomId) -> Result<String>;
}

pub(crate) struct CoreCommands(pub Arc<dyn Controller>);

#[async_trait]
impl RoomCommands for CoreCommands {
    async fn capture_playback(&self, room: RoomId) -> Result<PlaybackSnapshot> {
        self.0.capture_playback(room).await
    }

    async fn restore_playback(&self, playback: PlaybackSnapshot) -> Result<()> {
        self.0.restore_playback(playback).await
    }

    async fn play_url(&self, room: RoomId, url: String) -> Result<()> {
        self.0.play_url(room, url, Some("PC sound".to_owned())).await
    }

    async fn address(&self, room: &RoomId) -> Result<IpAddr> {
        let players = self.0.get_device_details(room.clone()).await?;
        let main = PlayerId::from(room);
        let main = players.iter().find(|p| p.id == main).ok_or(Error::RoomNotFound)?;
        parse_address(&main.address)
    }

    /// From the last known rooms if possible.
    async fn name(&self, room: &RoomId) -> Result<String> {
        let name =
            |system: System| system.rooms.into_iter().find(|r| r.id == *room).map(|r| r.name);
        if let Ok(Some(known)) = self.0.get_cached_system().await
            && let Some(name) = name(known)
        {
            return Ok(name);
        }
        name(self.0.get_system().await?).ok_or(Error::RoomNotFound)
    }
}

/// With or without a port.
fn parse_address(address: &str) -> Result<IpAddr> {
    address
        .parse()
        .or_else(|_| address.parse().map(|a: SocketAddr| a.ip()))
        .map_err(|_| Error::BadResponse("the speaker's address".to_owned()))
}

#[derive(Clone)]
pub(crate) struct Speaker(pub Arc<dyn RoomCommands>);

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_come_with_and_without_a_port() {
        for address in ["127.0.0.1", "127.0.0.1:1400"] {
            assert!(parse_address(address).unwrap().is_loopback());
        }
        assert!(parse_address("speaker.example.com").is_err());
    }
}
