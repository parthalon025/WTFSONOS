//! Reads the speakers again and again and tells the windows, the tray and the media panel what
//! changed. Speakers do not report changes themselves, because that needs a firewall rule. The same
//! goes for the text size of Windows.

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::{
    sync::Notify,
    time::{sleep, timeout},
};
use wtfsonos_core::{
    Controller, Error, ErrorReport, Result, events,
    store::History,
    types::{ContentArea, ContentChange, RoomId, Settings, System},
};

use crate::{AppState, playing::NowPlaying, window};

/// How long to wait between two reads while a window is open, and otherwise.
const OPEN: Duration = Duration::from_secs(1);
const IN_TRAY: Duration = Duration::from_secs(5);
/// A failed read ends with a search of the network, so it is repeated less often.
const FAILED: Duration = Duration::from_secs(5);
const FAILED_IN_TRAY: Duration = Duration::from_secs(20);
/// Gives a speaker time to act, and joins the reads after a burst of commands.
const SETTLE: Duration = Duration::from_millis(100);
/// Reads in a row that may be dropped because a command ran meanwhile.
const MAX_DROPPED: u8 = 3;
/// How long to wait between two looks at the lists, while a window is open.
const LISTS: Duration = Duration::from_secs(5);
/// Playlists looked into for changed tracks. Each costs a request.
const LOOKED_INTO: usize = 50;

/// How commands and windows talk to the poller.
#[derive(Default)]
pub struct Poller {
    wake: Notify,
    /// Goes up when a command that changes speakers starts, and when it ends.
    commands: AtomicU64,
    /// A window was told that the speakers do not answer.
    window_failed: AtomicBool,
    latest: Mutex<Option<System>>,
}

impl Poller {
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Runs a command that changes speakers. A read that overlaps it may show the old state, which
    /// would make a button jump back, so such a read is dropped and a new one follows.
    pub async fn during<T>(&self, command: impl Future<Output = T>) -> T {
        self.commands.fetch_add(1, Ordering::SeqCst);
        let result = command.await;
        self.commands.fetch_add(1, Ordering::SeqCst);
        self.wake();
        result
    }

    /// Makes sure the window hears when the speakers answer again.
    pub fn window_saw_a_failure(&self) {
        self.window_failed.store(true, Ordering::SeqCst);
        self.wake();
    }

    pub fn latest(&self) -> Option<System> {
        self.latest.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn keep(&self, system: &System) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(system.clone());
    }
}

/// Runs until the app ends.
pub async fn run<R: Runtime>(app: AppHandle<R>) {
    let state = app.state::<AppState>();
    let mut told = Told::default();
    loop {
        let failed = told.poll(&app, &state).await;
        let wait = match (window::any_open(&app), failed) {
            (true, false) => OPEN,
            (false, false) => IN_TRAY,
            (true, true) => FAILED,
            (false, true) => FAILED_IN_TRAY,
        };
        if timeout(wait, state.poller.wake.notified()).await.is_ok() {
            sleep(SETTLE).await;
        }
    }
}

/// What the windows were last told.
#[derive(Default)]
struct Told {
    system: Option<System>,
    problem: Option<ErrorReport>,
    /// When the newest entry of the history was played.
    played: Option<u64>,
    dropped: u8,
    text_scale: TextScale,
    /// What each list held when it was last looked at.
    lists: Vec<List>,
    /// When that was. Forgotten while no window is open, so that the next one looks at once.
    looked: Option<Instant>,
}

#[derive(Default)]
struct TextScale(Option<f64>);

impl TextScale {
    /// True when it differs from the reading before. The first one is what the windows got.
    fn changed(&mut self, now: f64) -> bool {
        self.0.replace(now).is_some_and(|before| (before - now).abs() > f64::EPSILON)
    }
}

/// A list the windows show, and everything that would make them draw it differently.
struct List {
    area: ContentArea,
    /// Set for a queue: the coordinator of its group.
    room: Option<RoomId>,
    held: String,
}

impl List {
    fn of(
        area: ContentArea,
        room: Option<RoomId>,
        held: Result<impl serde::Serialize>,
    ) -> Option<Self> {
        // A list that could not be read is looked at again next time.
        let held = serde_json::to_string(&held.ok()?).ok()?;
        Some(Self { area, room, held })
    }
}

impl Told {
    /// Reads once. Returns whether the speakers failed to answer.
    async fn poll<R: Runtime>(&mut self, app: &AppHandle<R>, state: &AppState) -> bool {
        if self.text_scale.changed(state.desktop.text_scale()) {
            window::rescale(app);
        }
        let commands = state.poller.commands.load(Ordering::SeqCst);
        let read = state.controller.get_system().await;
        if commands != state.poller.commands.load(Ordering::SeqCst) && self.dropped < MAX_DROPPED {
            self.dropped += 1;
            state.poller.wake();
            return read.is_err();
        }
        self.dropped = 0;

        match &read {
            Ok(system) => {
                let window_failed = state.poller.window_failed.swap(false, Ordering::SeqCst);
                if self.problem.take().is_some() || window_failed {
                    emit(app, events::CONNECTION_CHANGED, None::<ErrorReport>);
                }
                if self.system.as_ref() != Some(system) {
                    state.poller.keep(system);
                    emit(app, events::SYSTEM_CHANGED, system);
                    self.system = Some(system.clone());
                }
                if let Err(error) = state.controller.maintain(system).await {
                    tracing::warn!("after reading the speakers: {error}");
                }
                self.tell_history(app, state);
                self.tell_lists(app, state, system).await;
            }
            Err(error) => {
                let report = error.report();
                if self.problem.as_ref() != Some(&report) {
                    emit(app, events::CONNECTION_CHANGED, Some(&report));
                    self.problem = Some(report);
                }
            }
        }
        show_on_desktop(state, &read);
        read.is_err()
    }

    /// Another app, a phone or an assistant can change a list without any command of ours.
    async fn tell_lists<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        state: &AppState,
        system: &System,
    ) {
        if !window::any_open(app) {
            self.looked = None;
            return;
        }
        if self.looked.is_some_and(|at| at.elapsed() < LISTS) {
            return;
        }
        self.looked = Some(Instant::now());
        for now in read_lists(&*state.controller, system).await {
            let known = self.lists.iter_mut().find(|l| l.area == now.area && l.room == now.room);
            match known {
                Some(before) if before.held != now.held => {
                    content_changed(app, now.area, now.room);
                    before.held = now.held;
                }
                Some(_) => {}
                None => self.lists.push(now),
            }
        }
    }

    fn tell_history<R: Runtime>(&mut self, app: &AppHandle<R>, state: &AppState) {
        let Ok(history) = state.store.read::<History>() else { return };
        let newest = history.played.first().map(|entry| entry.played_at);
        if self.played != newest {
            self.played = newest;
            content_changed(app, ContentArea::History, None);
        }
    }
}

/// Every list the windows can show, apart from the history, which is a file of ours.
async fn read_lists(c: &dyn Controller, system: &System) -> Vec<List> {
    use ContentArea as A;
    let playlists = async {
        let lists = c.list_playlists().await?;
        // A track added or moved inside a playlist leaves the list of playlists as it was.
        let mut inside = Vec::new();
        for list in lists.iter().take(LOOKED_INTO) {
            let page = c.get_playlist(list.id.clone(), 0, 1).await?;
            inside.push((page.total, page.update_id));
        }
        Ok((lists, inside))
    };
    let (favorites, playlists, radio, library, alarms, presets) = tokio::join!(
        c.list_favorites(),
        playlists,
        c.list_radio_stations(),
        c.get_library_status(),
        c.list_alarms(),
        c.list_presets(),
    );
    let mut lists: Vec<_> = [
        List::of(A::Favorites, None, favorites),
        List::of(A::Playlists, None, playlists),
        List::of(A::Radio, None, radio),
        List::of(A::Library, None, library),
        List::of(A::Alarms, None, alarms),
        List::of(A::Presets, None, presets),
    ]
    .into_iter()
    .flatten()
    .collect();
    for group in &system.groups {
        let room = group.coordinator.clone();
        // Waiting for a room that does not answer would hold up every other reading.
        if system.rooms.iter().any(|r| r.id == room && !r.reachable) {
            continue;
        }
        let queue = c.get_queue(room.clone(), 0, 1).await;
        let queue = queue.map(|page| (page.total, page.update_id));
        lists.extend(List::of(A::Queue, Some(room), queue));
    }
    lists
}

fn show_on_desktop(state: &AppState, read: &Result<System>) {
    let settings = state.store.read::<Settings>().unwrap_or_default();
    match read {
        Ok(system) => {
            let playing = NowPlaying::of(system, &settings);
            let tooltip = playing.as_ref().map_or_else(no_speakers, NowPlaying::tooltip);
            state.desktop.show(playing.as_ref(), &tooltip);
        }
        Err(Error::NoSpeakers) => state.desktop.show(None, &no_speakers()),
        Err(Error::UpnpDisabled) => {
            state.desktop.show(None, "WTFSONOS\nUPnP is switched off in the Sonos app");
        }
        Err(_) => state.desktop.show(None, "WTFSONOS\nThe speakers are not answering"),
    }
}

fn no_speakers() -> String {
    "WTFSONOS\nNo speakers found".to_owned()
}

pub fn content_changed<R: Runtime>(
    app: &AppHandle<R>,
    area: ContentArea,
    room: Option<wtfsonos_core::types::RoomId>,
) {
    emit(app, events::CONTENT_CHANGED, ContentChange { area, room });
}

/// Sends an event to every window. There is nobody to tell when that fails.
pub fn emit<R: Runtime>(app: &AppHandle<R>, event: &str, payload: impl serde::Serialize + Clone) {
    if let Err(error) = app.emit(event, payload) {
        tracing::warn!("{event} was not sent: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_text_size_is_noticed_once() {
        let mut scale = TextScale::default();
        let changes = [1.0, 1.0, 1.5, 1.5, 1.0].map(|now| scale.changed(now));
        assert_eq!(changes, [false, false, true, false, true]);
    }
}
