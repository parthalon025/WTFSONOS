//! What PC sound asks of a speaker, through the control core.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use async_trait::async_trait;
use wtfsonos_core::{
    Controller, Error, ErrorKind, Result,
    store::TakenRoom,
    types::{PlaybackSnapshot, PlaybackState, PlayerId, RoomId, System},
};

use crate::{clips::CLIP_PATH, stream::PC_SOUND_PATH};

/// What a room plays, as far as PC sound cares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Playing {
    /// A stream from this app.
    Ours { stopped: bool },
    /// An announcement, for a few seconds. Whoever makes it then puts back what it interrupted.
    Clip,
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
        } else if snapshot.uri.contains(CLIP_PATH) {
            Self::Clip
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
    /// The rooms playing together with this one and itself, the leading one first.
    async fn group(&self, room: &RoomId) -> Result<Vec<RoomId>>;
    /// Takes a room out of its group. The others go on.
    async fn leave_group(&self, room: RoomId) -> Result<()>;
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

    async fn group(&self, room: &RoomId) -> Result<Vec<RoomId>> {
        self.0.grouped_with(room.clone()).await
    }

    async fn leave_group(&self, room: RoomId) -> Result<()> {
        self.0.leave_group(room).await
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

    /// How to put a room back into the group it is in now. None when it is on its own.
    pub async fn way_back(&self, room: &RoomId) -> Result<Option<PlaybackSnapshot>> {
        let group = self.0.group(room).await?;
        let Some(other) = group.into_iter().find(|r| r != room) else { return Ok(None) };
        let mut before = self.0.capture_playback(room.clone()).await?;
        if before.coordinator == *room {
            // The next room takes over its music, so it comes back by joining that one.
            before.coordinator = other;
        }
        Ok(Some(before))
    }

    /// Puts back what a room was playing before PC sound, unless a person has chosen something else
    /// since. No room that heard it keeps our address: its next Play would fail without a word.
    pub async fn give_back(&self, taken: &TakenRoom) -> Result<()> {
        let mut saved = taken.before.clone();
        let now = self.0.capture_playback(saved.room.clone()).await?;
        match Playing::from(&now) {
            Playing::Clip => return Err(Error::Announcing),
            Playing::Ours { .. } => {
                // The volume may be hours old, and people change it while the PC plays.
                (saved.volume, saved.muted) = (now.volume, now.muted);
                if taken.quietly && saved.state != PlaybackState::Stopped {
                    saved.state = PlaybackState::Paused;
                }
                if let Err(error) = self.0.restore_playback(saved).await {
                    if may_pass(&error) {
                        return Err(error);
                    }
                    // Some sources, such as AirPlay, cannot be chosen from here.
                    tracing::warn!("the room did not take its music back: {error}");
                    self.clear(&taken.before.room).await?;
                }
            }
            Playing::Nothing | Playing::Other => {}
        }
        // The group may have got another leader, which took our sound along.
        for room in taken.heard_in.iter().filter(|r| **r != taken.before.room) {
            match self.clear(room).await {
                Ok(()) | Err(Error::RoomNotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// If a room's group still has our address, loads its queue instead, without playing.
    async fn clear(&self, room: &RoomId) -> Result<()> {
        let now = self.now(room).await?;
        match Playing::from(&now) {
            Playing::Clip => Err(Error::Announcing),
            Playing::Ours { .. } => self.0.restore_playback(queue_of(now)).await,
            Playing::Nothing | Playing::Other => Ok(()),
        }
    }
}

/// The room with its own queue loaded and nothing playing.
pub(crate) fn queue_of(now: PlaybackSnapshot) -> PlaybackSnapshot {
    PlaybackSnapshot {
        state: PlaybackState::Stopped,
        uri: String::new(),
        uri_metadata: String::new(),
        track: None,
        position_seconds: None,
        ..now
    }
}

/// Whether trying again later can help.
pub(crate) fn may_pass(error: &Error) -> bool {
    matches!(error, Error::RoomNotFound | Error::Announcing)
        || matches!(error.kind(), ErrorKind::Unreachable | ErrorKind::UpnpDisabled)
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
