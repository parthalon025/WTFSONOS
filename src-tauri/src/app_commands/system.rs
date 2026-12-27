use std::collections::BTreeMap;

use tauri::{AppHandle, Manager, Runtime};
use windows_registry::LOCAL_MACHINE;
use wtfsonos_core::{
    Error, Result, events,
    store::{Document, History, LastSystem, PcAudioRestore, Presets, Store},
    types::{
        AppInfo, ContentArea, DiagnosticCheck, Diagnostics, ExternalPage, PcAudioState, Settings,
        System, UpdateStatus,
    },
};

use super::settings::restore_windows_settings;
use crate::{AppState, log, poller};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How much of the log the page shows.
const LOG_LINES: usize = 50;

pub async fn get_app_info<R: Runtime>(app: &AppHandle<R>) -> Result<AppInfo> {
    let folder = app.state::<AppState>().store.folder().display().to_string();
    Ok(AppInfo { version: VERSION.to_owned(), data_folder: folder })
}

/// Room names are in the checks, which stay on this PC, but not in the report, which may be shared.
pub async fn get_diagnostics<R: Runtime>(app: &AppHandle<R>) -> Result<Diagnostics> {
    let state = app.state::<AppState>();
    let mut checks = Checks::default();
    checks.report.push(format!("WTFSONOS {VERSION}"));
    checks.report.push(format!("Windows build {}", windows_build()));

    let system = state.controller.get_system().await;
    speakers(&mut checks, &system);

    let store = &state.store;
    let settings = store.read::<Settings>();
    let hotkeys = settings.as_ref().map(|s| s.hotkeys.clone()).unwrap_or_default();
    let problems = data_problems(store);
    match problems.first() {
        None => checks.add("Saved data", true, "Readable"),
        Some(error) => checks.add("Saved data", false, &error.to_string()),
    }
    let repairable = problems.iter().any(|error| matches!(error, Error::DamagedData(_)));

    let sound = match &state.pc_audio {
        Ok(sound) => sound.status().await,
        Err(error) => Err(error.clone()),
    };
    match sound.map(|status| status.state) {
        // Its message can name an output, and an output can have the name of a room.
        Ok(PcAudioState::Failed { message }) => {
            checks.add_private("PC sound", false, &message, "Failed");
        }
        Ok(PcAudioState::Off) => checks.add("PC sound", true, "Off"),
        Ok(PcAudioState::Waiting) => checks.add("PC sound", true, "Ready"),
        Ok(_) => checks.add("PC sound", true, "In use"),
        Err(error) => checks.add("PC sound", false, &error.to_string()),
    }

    let refused = state.desktop.refused_hotkeys(&hotkeys);
    if hotkeys.is_empty() {
        checks.add("Hotkeys", true, "None set");
    } else if refused.is_empty() {
        checks.add("Hotkeys", true, &format!("{} working", hotkeys.len()));
    } else {
        let detail = format!("Used by another program: {}", refused.join(", "));
        checks.add("Hotkeys", false, &detail);
    }
    let log = log::newest(store.folder(), LOG_LINES);
    Ok(Diagnostics { checks: checks.list, report: checks.report.join("\n"), log, repairable })
}

fn data_problems(store: &Store) -> Vec<Error> {
    fn problem<T: Document>(store: &Store) -> Option<Error> {
        store.read::<T>().err()
    }
    [
        problem::<Settings>(store),
        problem::<Presets>(store),
        problem::<History>(store),
        problem::<LastSystem>(store),
        problem::<PcAudioRestore>(store),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Only what is damaged starts again. The old file stays beside it as `<file>.damaged`.
pub async fn repair_saved_data<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let state = app.state::<AppState>();
    let store = &state.store;
    let settings = store.repair::<Settings>();
    let others = [
        store.repair::<Presets>(),
        store.repair::<History>(),
        store.repair::<LastSystem>(),
        store.repair::<PcAudioRestore>(),
    ];
    if settings.is_ok() {
        // Hotkeys and media keys of settings that are gone must not go on working.
        restore_windows_settings(app).await;
        poller::emit(app, events::SETTINGS_CHANGED, store.read::<Settings>()?);
    }
    for area in [ContentArea::Presets, ContentArea::History] {
        poller::content_changed(app, area, None);
    }
    state.poller.wake();
    state.updates.wake();
    others.into_iter().fold(settings, Result::and)
}

#[derive(Default)]
struct Checks {
    list: Vec<DiagnosticCheck>,
    report: Vec<String>,
}

impl Checks {
    fn add(&mut self, name: &str, passed: bool, detail: &str) {
        self.add_private(name, passed, detail, detail);
    }

    /// `shared` replaces `detail` in the report.
    fn add_private(&mut self, name: &str, passed: bool, detail: &str, shared: &str) {
        let mark = if passed { "ok" } else { "PROBLEM" };
        self.report.push(format!("[{mark}] {name}: {shared}"));
        self.list.push(DiagnosticCheck {
            name: name.to_owned(),
            passed,
            detail: detail.to_owned(),
        });
    }
}

fn speakers(checks: &mut Checks, system: &Result<System>) {
    let system = match system {
        Ok(system) => system,
        Err(Error::UpnpDisabled) => {
            checks.add("Speakers found", true, "Yes");
            return checks.add("UPnP", false, "Switched off in the Sonos app");
        }
        Err(error) => return checks.add("Speakers found", false, &error.to_string()),
    };
    let rooms = system.rooms.len();
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    checks.add("Speakers found", rooms > 0, &count(rooms, "room"));
    checks.add("UPnP", true, "On");

    let silent: Vec<_> =
        system.rooms.iter().filter(|r| !r.reachable).map(|r| r.name.as_str()).collect();
    if silent.is_empty() {
        checks.add("Every room answers", true, "Yes");
    } else {
        let detail = format!("No answer from {}", silent.join(", "));
        let shared = format!("No answer from {}", count(silent.len(), "room"));
        checks.add_private("Every room answers", false, &detail, &shared);
    }

    let mut models = BTreeMap::<&str, usize>::new();
    for player in system.rooms.iter().flat_map(|r| &r.players) {
        let model = if player.model.is_empty() { "Unknown model" } else { &player.model };
        *models.entry(model).or_default() += 1;
    }
    let models: Vec<_> = models.iter().map(|(model, n)| format!("{n} x {model}")).collect();
    checks.report.push(format!("Speakers: {}", models.join(", ")));
    checks.report.push(format!("Groups: {}", system.groups.len()));
}

fn windows_build() -> String {
    LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|key| key.get_string("CurrentBuildNumber"))
        .unwrap_or_else(|_| "unknown".to_owned())
}

pub async fn open_external_page<R: Runtime>(app: &AppHandle<R>, page: ExternalPage) -> Result<()> {
    app.state::<AppState>().desktop.open(match page {
        ExternalPage::ConnectionSecurityHelp => {
            "https://support.sonos.com/en-us/article/adjust-connection-security-settings"
        }
        ExternalPage::ClaudeConnectors => "https://claude.ai/settings/connectors",
        ExternalPage::SonosWebApp => "https://play.sonos.com",
        ExternalPage::ProjectPage => env!("CARGO_PKG_REPOSITORY"),
        ExternalPage::ReportProblem => concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new"),
        ExternalPage::NewestRelease => concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest"),
    })
}

pub async fn get_update_status<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateStatus> {
    Ok(app.state::<AppState>().updates.status())
}
