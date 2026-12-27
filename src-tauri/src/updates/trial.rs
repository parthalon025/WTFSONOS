//! Replaces the installed program, and puts the old one back when the new one does not start.
//!
//! The app saves its program and data in the updates folder and starts a copy of itself from there,
//! the guard. The guard waits until the app has ended, runs the installer without a window, starts
//! the new version and waits for its sign. Without one it puts the saved files back and starts the
//! old version, which then leaves that version alone.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW,
                TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::PWSTR,
};
use windows_registry::CURRENT_USER;
use wtfsonos_core::{
    APP_ID, Error, Result,
    store::{Document, History, LastSystem, PcAudioRestore, Presets, Store},
    types::Settings,
};

use super::VERSION;
use crate::{MINIMIZED, log};

/// Starts the guard. It finds its folder by its own path.
pub const ARGUMENT: &str = "--finish-update";
const GUARD: &str = "wtfsonos-update.exe";
const SETUP: &str = "setup.exe";
const PLAN: &str = "plan.json";
const PROGRAM_SAVED: &str = "program";
const DATA_SAVED: &str = "data";
/// The new version writes its number into this file in the updates folder. The version before it
/// waits for that, so the name and the content must stay the same in every version.
const STARTED: &str = "started";
/// What the installer puts beside the program. The files under `resources` in `tauri.conf.json`,
/// and the uninstaller.
const BESIDE: [&str; 3] = ["uninstall.exe", "LICENSE.txt", "THIRD-PARTY-LICENSES.txt"];

const APP_ENDS: Duration = Duration::from_secs(60);
const INSTALLER_ENDS: Duration = Duration::from_secs(5 * 60);
const FILES_ARE_FREE: Duration = Duration::from_secs(15);
/// An uninstall during the trial ends the new version first and the guard right after. The guard
/// must not bring the old version back in between.
const UNINSTALL_ENDS_US: Duration = Duration::from_secs(2);

/// Everything the guard has to know.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// The new version.
    pub version: String,
    /// The installed program.
    pub program: PathBuf,
    /// The folder of the settings.
    pub data: PathBuf,
    /// Where the installer registers the version, under `HKEY_CURRENT_USER`.
    pub registered_at: String,
    /// How long the new version may take to start.
    pub seconds_to_start: u64,
}

/// A version that did not work here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct UpdateHistory {
    failed_version: Option<String>,
}

impl Document for UpdateHistory {
    const FILE: &'static str = "updates.json";
    const VERSION: u32 = 1;
}

/// The version that is not to be tried again.
pub fn failed_version(store: &Store) -> Option<String> {
    store.read::<UpdateHistory>().unwrap_or_default().failed_version
}

/// The updates folder. It is not in the roaming data folder, because it holds programs.
pub fn folder(local_data: &Path) -> PathBuf {
    local_data.join(APP_ID).join("updates")
}

/// Tells the guard, if there is one, that this version has started.
pub fn confirm(folder: &Path, version: &str) {
    if folder.join(PLAN).exists()
        && let Err(error) = fs::write(folder.join(STARTED), version)
    {
        tracing::warn!("the update cannot be confirmed: {error}");
    }
}

/// Removes what the last update left. Not while its guard still works.
pub fn clean_up(folder: &Path) {
    if let Err(error) = absent(fs::remove_dir_all(folder)) {
        tracing::warn!("the updates folder: {error}");
    }
}

/// For the uninstall: also ends a guard that is at work, which would bring the program back.
pub fn abandon(folder: &Path) -> Result<()> {
    end_all(&folder.join(GUARD))?;
    let started = Instant::now();
    loop {
        match absent(fs::remove_dir_all(folder)) {
            Err(_) if started.elapsed() < FILES_ARE_FREE => sleep(Duration::from_millis(250)),
            result => return result.map_err(failed),
        }
    }
}

/// Saves what may have to come back and starts the guard. The app must end right after.
pub fn begin(folder: &Path, plan: &Plan, package: &[u8]) -> Result<()> {
    prepare(folder, plan, package).map_err(failed)?;
    start(&folder.join(GUARD), ARGUMENT).map_err(failed)?;
    Ok(())
}

/// Everything of [`begin`] but the start.
pub fn prepare(folder: &Path, plan: &Plan, package: &[u8]) -> io::Result<()> {
    absent(fs::remove_dir_all(folder))?;
    let (program, data) = (folder.join(PROGRAM_SAVED), folder.join(DATA_SAVED));
    fs::create_dir_all(&program)?;
    fs::create_dir_all(&data)?;
    for (installed, name) in plan.installed_files() {
        absent(fs::copy(installed, program.join(name)).map(drop))?;
    }
    for entry in fs::read_dir(&plan.data)? {
        let file = entry?.path();
        if file.extension().is_some_and(|extension| extension == "json")
            && let Some(name) = file.file_name()
        {
            fs::copy(&file, data.join(name))?;
        }
    }
    fs::copy(std::env::current_exe()?, folder.join(GUARD))?;
    fs::write(folder.join(SETUP), package)?;
    fs::write(folder.join(PLAN), serde_json::to_vec_pretty(plan)?)
}

/// `wtfsonos --finish-update`, started by [`begin`].
pub fn finish() -> ExitCode {
    let read = || -> io::Result<(PathBuf, Plan)> {
        let folder = std::env::current_exe()?.parent().map(Path::to_owned).unwrap_or_default();
        let plan = serde_json::from_slice(&fs::read(folder.join(PLAN))?)?;
        Ok((folder, plan))
    };
    match read() {
        Ok((folder, plan)) => {
            log::to_file(&plan.data);
            plan.carry_out(&folder);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("There is no update to finish: {error}");
            ExitCode::FAILURE
        }
    }
}

impl Plan {
    fn carry_out(&self, folder: &Path) {
        if !within(APP_ENDS, || !self.runs()) {
            // An assistant came back meanwhile. The app tries again when it is idle.
            tracing::warn!("version {} was put off: the app is in use", self.version);
        } else if !self.install(folder) || !self.starts(folder) {
            tracing::warn!("version {} did not work, going back to {VERSION}", self.version);
            sleep(UNINSTALL_ENDS_US);
            self.go_back(folder);
        } else {
            return;
        }
        if let Err(error) = start(&self.program, MINIMIZED) {
            tracing::error!("version {VERSION} cannot be started: {error}");
        }
    }

    /// Whether the installed program runs, as the app or for an assistant.
    fn runs(&self) -> bool {
        // When in doubt it does, and nothing is replaced.
        running(&self.program).map_or(true, |processes| !processes.is_empty())
    }

    fn install(&self, folder: &Path) -> bool {
        // Silent. `/UPDATE` leaves the shortcuts as they are.
        let installer = Command::new(folder.join(SETUP)).args(["/S", "/UPDATE"]).spawn();
        let mut installer = match installer {
            Ok(installer) => installer,
            Err(error) => {
                tracing::warn!("the installer cannot be started: {error}");
                return false;
            }
        };
        if !within(INSTALLER_ENDS, || !matches!(installer.try_wait(), Ok(None))) {
            tracing::warn!("the installer did not end");
            let _ = installer.kill();
        }
        match installer.wait() {
            Ok(status) if status.success() => true,
            other => {
                tracing::warn!("the installer failed: {other:?}");
                false
            }
        }
    }

    /// Starts the new version and waits for its sign.
    fn starts(&self, folder: &Path) -> bool {
        let sign = folder.join(STARTED);
        let mut program =
            match absent(fs::remove_file(&sign)).and_then(|()| start(&self.program, MINIMIZED)) {
                Ok(program) => program,
                Err(error) => {
                    tracing::warn!("version {} cannot be started: {error}", self.version);
                    return false;
                }
            };
        let confirmed = || fs::read_to_string(&sign).is_ok_and(|text| text.trim() == self.version);
        // Ours can end at once because a person was quicker and started one, which then counts.
        let gone = |ended: bool| ended && !self.runs();
        within(Duration::from_secs(self.seconds_to_start), || {
            confirmed() || gone(!matches!(program.try_wait(), Ok(None)))
        });
        confirmed()
    }

    fn go_back(&self, folder: &Path) {
        if let Err(error) = end_all(&self.program) {
            tracing::warn!("version {} does not end: {error}", self.version);
        }
        for (installed, name) in self.installed_files() {
            let saved = folder.join(PROGRAM_SAVED).join(name);
            if saved.exists() && !within(FILES_ARE_FREE, || replace(&saved, &installed).is_ok()) {
                tracing::error!("{name} of version {VERSION} could not be put back");
            }
        }
        if let Err(error) = self.register_this_version() {
            tracing::warn!("Windows still lists version {}: {error}", self.version);
        }
        let store = Store::new(&self.data);
        let saved = folder.join(DATA_SAVED);
        put_back_unreadable::<Settings>(&store, &saved);
        put_back_unreadable::<Presets>(&store, &saved);
        put_back_unreadable::<History>(&store, &saved);
        put_back_unreadable::<LastSystem>(&store, &saved);
        put_back_unreadable::<PcAudioRestore>(&store, &saved);
        put_back_unreadable::<UpdateHistory>(&store, &saved);
        let note = |history: &mut UpdateHistory| {
            history.failed_version = Some(self.version.clone());
            Ok(())
        };
        // Without the note, the same version would be tried again and again.
        let noted = store
            .update(note)
            .or_else(|_| store.reset::<UpdateHistory>().and_then(|_| store.update(note)));
        if let Err(error) = noted {
            tracing::error!("the failed update cannot be noted: {error}");
        }
    }

    /// The program and the files beside it, each with its name in the saved folder.
    fn installed_files(&self) -> impl Iterator<Item = (PathBuf, &str)> {
        let name = self.program.file_name().and_then(|name| name.to_str());
        name.into_iter().chain(BESIDE).map(|name| (self.program.with_file_name(name), name))
    }

    /// The installer refuses versions older than the registered one.
    fn register_this_version(&self) -> windows_registry::Result<()> {
        let key = CURRENT_USER.options().read().write().open(&self.registered_at)?;
        key.set_string("DisplayVersion", VERSION)
    }
}

/// The new version may have changed a file so that this one cannot read it. What this one can read
/// stays, because it is newer than the saved one.
fn put_back_unreadable<T: Document>(store: &Store, saved: &Path) {
    if store.read::<T>().is_ok() {
        return;
    }
    let (file, saved) = (store.folder().join(T::FILE), saved.join(T::FILE));
    let done = if saved.exists() { replace(&saved, &file) } else { fs::remove_file(&file) };
    if let Err(error) = done {
        tracing::error!("{} could not be put back: {error}", T::FILE);
    }
}

/// Copies beside the target first, so that a failure in between leaves the target whole.
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let beside = to.with_extension("restoring");
    fs::copy(from, &beside)?;
    fs::rename(&beside, to)
}

fn start(program: &Path, argument: &str) -> io::Result<std::process::Child> {
    let mut command = Command::new(program);
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command.arg(argument).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

/// Asks again and again. Returns whether it became true in time.
fn within(limit: Duration, mut holds: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if holds() {
            return true;
        }
        if started.elapsed() >= limit {
            return false;
        }
        sleep(Duration::from_millis(200));
    }
}

/// Something that is not there is as good as removed.
fn absent(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::System(error.to_string().trim_end_matches('.').to_owned())
}

/// Closes a handle of Windows.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The other processes that run exactly this program file.
pub fn running(program: &Path) -> io::Result<Vec<u32>> {
    let Ok(program) = fs::canonicalize(program) else { return Ok(Vec::new()) };
    let name = program.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // SAFETY: the snapshot is closed by its owner, and `entry` has the size it states.
    let snapshot = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut entry =
        PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: as above.
    let mut more = unsafe { Process32FirstW(snapshot.0, &raw mut entry) };
    while more.is_ok() {
        let end = entry.szExeFile.iter().position(|unit| *unit == 0);
        let own_name = String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or_default()]);
        let id = entry.th32ProcessID;
        if own_name.to_lowercase() == name
            && id != std::process::id()
            && image(id).is_some_and(|image| image == program)
        {
            found.push(id);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.0, &raw mut entry) };
    }
    Ok(found)
}

/// The program file of a process. `None` when it has ended or belongs to somebody else.
fn image(process: u32) -> Option<PathBuf> {
    let mut path = vec![0_u16; 32_768];
    let mut length = path.len() as u32;
    // SAFETY: `path` has room for `length` units, and the process is closed by its owner.
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        let buffer = PWSTR(path.as_mut_ptr());
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, buffer, &raw mut length).ok()?;
    }
    fs::canonicalize(String::from_utf16_lossy(&path[..length as usize])).ok()
}

/// Ends every process of this program file.
fn end_all(program: &Path) -> Result<()> {
    for process in running(program).map_err(failed)? {
        // SAFETY: the process is closed by its owner.
        unsafe {
            // It may have ended by itself.
            let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, process)
            else {
                continue;
            };
            let process = Owned(process);
            TerminateProcess(process.0, 1).map_err(failed)?;
            WaitForSingleObject(process.0, 5_000);
        }
    }
    Ok(())
}
