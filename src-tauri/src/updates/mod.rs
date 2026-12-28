//! Keeps the app up to date: looks once a day, waits until nobody uses the app, installs.
//!
//! | File | Does |
//! |---|---|
//! | `mod.rs` | When to look, download and install, and what the interface is told |
//! | `release.rs` | Asks GitHub for the newest release. The only file that causes update traffic |
//! | `trial.rs` | Replaces the program, and puts the old one back when the new one does not start |
//! | `this_pc.rs` | Who uses the app now, and whether the installer made this copy |

mod release;
mod this_pc;
pub mod trial;

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use tauri::{AppHandle, Manager, Runtime};
use tokio::{
    sync::Notify,
    time::{Instant, sleep, timeout},
};
use wtfsonos_core::{
    Result, events, loopback_only,
    types::{PcAudioState, Settings, UpdateState, UpdateStatus},
};

pub use release::Source;
use release::{Failure, Release};
use this_pc::ThisPc;
use trial::Objection;

use crate::{AppState, poller};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How long the interface may take to load, before the app looks for updates without it.
const INTERFACE_LOADS: Duration = Duration::from_secs(180);
/// Starting comes first.
const AFTER_START: Duration = Duration::from_secs(60);

/// What the updates need from the program and the PC. Tests put a pretend one here.
pub trait Host: Send + Sync {
    /// False for a copy that was not made by the installer. It is told about a new version, and
    /// never replaced.
    fn updates_itself(&self) -> bool;
    fn window_open(&self) -> bool;
    /// Whether an AI client runs the MCP server, which is this program in another process.
    fn assistant_connected(&self) -> bool;
    /// Hands over to the process that installs `package`, and ends the app.
    fn install(&self, version: &str, package: &[u8]) -> Result<()>;
}

/// How long to wait for what.
pub struct Pace {
    /// Between two looks at the switch and at who uses the app.
    pub look: Duration,
    /// Between two checks.
    pub check: Duration,
    /// After a check without an answer.
    pub retry: Duration,
    /// How long nobody must have used the app before it is replaced.
    pub idle: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            look: Duration::from_secs(30),
            check: Duration::from_secs(24 * 60 * 60),
            retry: Duration::from_secs(60 * 60),
            idle: Duration::from_secs(120),
        }
    }
}

/// How commands and the interface talk to the updates.
#[derive(Default)]
pub struct Updates {
    status: Mutex<UpdateStatus>,
    wake: Notify,
    interface: Notify,
}

impl Updates {
    pub fn status(&self) -> UpdateStatus {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The switch may have changed.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// A window sent a command: the program, its window and its page all work.
    pub fn interface_works(&self) {
        self.interface.notify_one();
    }
}

/// Runs in the real app until it ends.
pub async fn start<R: Runtime>(app: AppHandle<R>) {
    let host = match ThisPc::new(&app) {
        Ok(host) => host,
        Err(error) => return tracing::warn!("no automatic updates: {error}"),
    };
    let updates = &app.state::<AppState>().updates;
    if timeout(INTERFACE_LOADS, updates.interface.notified()).await.is_ok() {
        trial::confirm(host.folder(), VERSION);
    }
    sleep(AFTER_START).await;
    trial::clean_up(host.folder());
    // Tests and development builds may only reach 127.0.0.1.
    if !loopback_only() {
        let source = Source::published(&app);
        run(app.clone(), Arc::new(host), source, Pace::default()).await;
    }
}

/// Looks, waits and installs. Ends when an installation has begun.
pub async fn run<R: Runtime>(app: AppHandle<R>, host: Arc<dyn Host>, source: Source, pace: Pace) {
    let state = app.state::<AppState>();
    let mut worker = Worker {
        app: &app,
        state: &state,
        host: &*host,
        source,
        pace: &pace,
        next_check: Instant::now(),
        answered: false,
        found: None,
        package: None,
        idle_since: None,
        problem: None,
    };
    while !worker.step().await {
        let _ = timeout(pace.look, state.updates.wake.notified()).await;
    }
}

struct Worker<'a, R: Runtime> {
    app: &'a AppHandle<R>,
    state: &'a AppState,
    host: &'a dyn Host,
    source: Source,
    pace: &'a Pace,
    next_check: Instant,
    /// The last check was answered.
    answered: bool,
    found: Option<Release>,
    /// The installer of `found`, with a signature that was right.
    package: Option<Vec<u8>>,
    idle_since: Option<Instant>,
    problem: Option<String>,
}

impl<R: Runtime> Worker<'_, R> {
    /// Does what is due. Returns whether an installation has begun.
    async fn step(&mut self) -> bool {
        if self.allowed() && Instant::now() >= self.next_check {
            self.check().await;
        }
        if !self.allowed() {
            self.forget();
            return false;
        }
        let Some(version) = self.found.as_ref().map(|found| found.version().to_owned()) else {
            self.tell(if self.answered { UpdateState::Current } else { UpdateState::Unknown });
            return false;
        };
        let objection = trial::objection(&self.state.store, &version, self.pace.check);
        self.problem = objection.map(|objection| match objection {
            Objection::DidNotStart => {
                format!("Version {version} did not work on this PC, so version {VERSION} is back.")
            }
            Objection::NeverInstalled => {
                format!("Version {version} could not be installed on this PC after several tries.")
            }
            Objection::TryLater => format!(
                "The installer of version {version} failed. WTFSONOS tries again within a day."
            ),
        });
        match objection {
            Some(Objection::DidNotStart | Objection::NeverInstalled) => {
                self.tell(UpdateState::Available { version });
                return false;
            }
            Some(Objection::TryLater) if self.host.updates_itself() => {
                self.tell(UpdateState::Waiting { version });
                return false;
            }
            _ => {}
        }
        if !self.host.updates_itself() {
            self.tell(UpdateState::Available { version });
            return false;
        }
        self.tell(UpdateState::Waiting { version: version.clone() });
        if !self.idle_long_enough().await || !self.have_package().await {
            return false;
        }
        // The download took a while.
        if !self.idle_long_enough().await || !self.allowed() {
            return false;
        }
        self.install(version)
    }

    /// When the settings cannot be read, nobody can say that the switch is on.
    fn allowed(&self) -> bool {
        self.state.store.read::<Settings>().is_ok_and(|settings| settings.automatic_updates)
    }

    /// Ends a request that is under way.
    async fn switched_off(&self) {
        while self.allowed() {
            self.state.updates.wake.notified().await;
        }
    }

    fn forget(&mut self) {
        (self.found, self.package, self.problem) = (None, None, None);
        (self.answered, self.idle_since) = (false, None);
        self.next_check = Instant::now();
        self.tell(UpdateState::Off);
    }

    async fn check(&mut self) {
        let answer = tokio::select! {
            answer = self.source.newest(self.app) => answer,
            () = self.switched_off() => return,
        };
        match answer {
            Ok(found) => {
                let version = |release: &Option<Release>| {
                    release.as_ref().map(|release| release.version().to_owned())
                };
                if version(&found) != version(&self.found) {
                    self.package = None;
                }
                (self.found, self.problem, self.answered) = (found, None, true);
                self.next_check = Instant::now() + self.pace.check;
            }
            Err(failure) => self.give_up(&failure),
        }
    }

    /// The next check starts over.
    fn give_up(&mut self, failure: &Failure) {
        let wait = match failure {
            Failure::NoAnswer => self.pace.retry,
            Failure::Refused(_) => self.pace.check,
        };
        if let Failure::Refused(reason) = failure {
            tracing::warn!("{reason}");
        }
        (self.found, self.package, self.answered) = (None, None, false);
        self.problem = Some(failure.to_string());
        self.next_check = Instant::now() + wait;
    }

    async fn have_package(&mut self) -> bool {
        let (None, Some(found)) = (&self.package, &self.found) else { return true };
        let answer = tokio::select! {
            answer = found.download() => answer,
            () = self.switched_off() => return false,
        };
        match answer {
            Ok(package) => self.package = Some(package),
            Err(failure) => {
                self.give_up(&failure);
                self.tell(UpdateState::Unknown);
            }
        }
        self.package.is_some()
    }

    async fn idle_long_enough(&mut self) -> bool {
        let used = self.host.window_open()
            || self.pc_sound_plays().await
            || self.host.assistant_connected();
        if used {
            self.idle_since = None;
            return false;
        }
        self.idle_since.get_or_insert_with(Instant::now).elapsed() >= self.pace.idle
    }

    async fn pc_sound_plays(&self) -> bool {
        let Ok(sound) = &self.state.pc_audio else { return false };
        // The speaker is given back in the last of these.
        matches!(
            sound.status().await.map(|status| status.state),
            Ok(PcAudioState::Starting { .. }
                | PcAudioState::Streaming { .. }
                | PcAudioState::Releasing { .. })
        )
    }

    fn install(&mut self, version: String) -> bool {
        let Some(package) = self.package.take() else { return false };
        self.tell(UpdateState::Installing { version: version.clone() });
        match self.host.install(&version, &package) {
            Ok(()) => true,
            Err(error) => {
                let reason = format!("Version {version} could not be installed. {error}");
                self.give_up(&Failure::Refused(reason));
                self.tell(UpdateState::Unknown);
                false
            }
        }
    }

    fn tell(&self, state: UpdateState) {
        let status = UpdateStatus { state, problem: self.problem.clone() };
        let mut current = self.state.updates.status.lock().unwrap_or_else(PoisonError::into_inner);
        if *current != status {
            current.clone_from(&status);
            drop(current);
            poller::emit(self.app, events::UPDATE_CHANGED, status);
        }
    }
}
