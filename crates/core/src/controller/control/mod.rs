//! Lane core-control: speakers, rooms, groups, playback, volume, sound and sources.
//! Every command in a module is a free function that `define_controller!` calls.

pub mod art;
pub mod bonding;
pub mod capabilities;
pub mod device;
pub mod groups;
pub mod playback;
pub mod sound;
pub mod sources;
pub mod system;
pub mod volume;

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::Poll,
};

use crate::{
    controller::SonosController,
    error::{Error, Result},
    topology::Zone,
    types::{Capabilities, PlayerId, PlayerRole, RoomId, System},
};

/// A room's capabilities, valid while it is made of the same speakers.
type Probed = (Vec<(PlayerId, PlayerRole)>, Capabilities);

/// What the controller remembers between commands, so that polling stays cheap.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    /// From each speaker's description, which changes only with its software.
    players: Mutex<HashMap<PlayerId, Arc<capabilities::PlayerInfo>>>,
    rooms: Mutex<HashMap<RoomId, Probed>>,
    /// The queue track each coordinator last played: switching back to the queue returns there.
    queue_tracks: Mutex<HashMap<RoomId, u32>>,
    /// The last system written to disk, without the values that only count time.
    saved: Mutex<Option<System>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A room, reading the topology again when the room is not in the known one.
pub(crate) async fn zone(c: &SonosController, room: &RoomId) -> Result<Zone> {
    if let Ok(zone) = c.household.topology().await?.room(room) {
        return Ok(zone.clone());
    }
    c.household.refresh().await?.room(room).cloned()
}

/// `None` when the speaker says it cannot. Failures that say nothing about what it can do, such as
/// not answering, stay errors.
pub(crate) fn optional<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(
            error @ (Error::Unreachable
            | Error::TimedOut(_)
            | Error::UpnpDisabled
            | Error::NoSpeakers
            | Error::RoomNotFound
            | Error::Storage(_)
            | Error::NewerData),
        ) => Err(error),
        Err(_) => Ok(None),
    }
}

/// Runs the futures at the same time and returns their results in the same order. It takes a list,
/// not an iterator: an iterator held across an await defeats the compiler's `Send` check.
pub(crate) async fn join_all<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut running: Vec<Option<Pin<Box<F>>>> =
        futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    let mut results: Vec<Option<F::Output>> = running.iter().map(|_| None).collect();
    std::future::poll_fn(|context| {
        for (slot, result) in running.iter_mut().zip(&mut results) {
            if let Some(future) = slot
                && let Poll::Ready(output) = future.as_mut().poll(context)
            {
                *result = Some(output);
                *slot = None;
            }
        }
        if running.iter().all(Option::is_none) { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    results.into_iter().flatten().collect()
}
