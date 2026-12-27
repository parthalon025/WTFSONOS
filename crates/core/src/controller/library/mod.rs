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

use std::{fs::File, time::Duration};

use tokio::time::{Instant, sleep};

use crate::{
    controller::SonosController,
    error::{Error, Result},
};

/// Longer than an edit of a big queue takes.
const LONGEST_TURN: Duration = Duration::from_secs(60);

/// Waits for a turn to edit one list of the speakers. The window and each assistant are processes of
/// their own, so the turn is a lock on a file, and it ends when the file is dropped.
async fn turn(c: &SonosController, list: &str) -> Result<File> {
    let started = Instant::now();
    loop {
        if let Some(turn) = c.store.try_lock(list)? {
            return Ok(turn);
        }
        if started.elapsed() > LONGEST_TURN {
            return Err(Error::Busy);
        }
        sleep(Duration::from_millis(20)).await;
    }
}

/// How long to wait before looking again whether a speaker shows a change.
fn pause() -> Duration {
    // Development builds only reach the pretend household, which counts readings, not seconds.
    Duration::from_millis(if crate::loopback_only() { 10 } else { 500 })
}
