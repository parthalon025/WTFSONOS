//! Lane core-library: queue, saved music, alarms, presets, history and announcements.
//! Every command in a module is a free function that `define_controller!` calls.

pub mod alarms;
pub mod announcements;
pub mod browse;
pub mod favorites;
pub mod history;
mod items;
mod order;
pub mod playlists;
pub mod presets;
pub mod queue;
pub mod radio;
pub mod share_links;
pub mod snapshot;

use std::{fs::File, sync::PoisonError, time::Duration};

use tokio::{
    sync::OwnedMutexGuard,
    time::{sleep, timeout},
};

use crate::{
    controller::SonosController,
    error::{Error, Result},
};

/// How long somebody waits for an edit that was asked for earlier. A big one can take longer.
const LONGEST_TURN: u64 = 12;

/// The right to edit one list of the speakers, until it is dropped or the process ends.
struct Turn {
    _here: OwnedMutexGuard<()>,
    _everywhere: Option<File>,
}

/// Waits for a turn, up to `longest`. Within this process turns go in the order they were asked for,
/// so the last press wins. The window and each assistant are processes of their own: between them a
/// lock on a file decides, which knows no order.
async fn turn(c: &SonosController, list: &str, longest: Duration) -> Result<Turn> {
    let here = {
        let mut turns = c.turns.lock().unwrap_or_else(PoisonError::into_inner);
        turns.entry(list.to_owned()).or_default().clone()
    };
    let take = async {
        let here = here.lock_owned().await;
        loop {
            match c.store.try_lock(list) {
                Ok(Some(file)) => return Turn { _here: here, _everywhere: Some(file) },
                Ok(None) => sleep(Duration::from_millis(20)).await,
                // Music must play on a PC with a full or protected disk too.
                failed => {
                    or_warn("other processes may edit the same list", failed);
                    return Turn { _here: here, _everywhere: None };
                }
            }
        }
    };
    timeout(longest, take).await.map_err(|_| Error::Busy)
}

/// For what is only kept on this PC, and must not stop the speakers.
fn or_warn<T>(consequence: &str, result: Result<T>) -> Option<T> {
    result.map_err(|error| tracing::warn!("{consequence}: {error}")).ok()
}

/// How long to wait before looking again whether a speaker shows a change.
fn pause() -> Duration {
    // Development builds only reach the pretend household, which counts readings, not seconds.
    Duration::from_millis(if crate::loopback_only() { 10 } else { 500 })
}

/// A limit in seconds, which is a quarter of that in development builds.
fn limit(seconds: u64) -> Duration {
    Duration::from_millis(seconds * if crate::loopback_only() { 250 } else { 1000 })
}
