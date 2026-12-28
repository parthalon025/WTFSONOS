//! Who uses the app now, and whether the installer made this copy.

use std::{
    fs,
    path::{Path, PathBuf},
};

use tauri::{
    AppHandle, Manager, Runtime, async_runtime,
    utils::{config::BundleType, platform::bundle_type},
};
use windows_registry::CURRENT_USER;
use wtfsonos_core::{Error, Result};
use wtfsonos_mcp::clients::UserFolders;

use super::{
    Host,
    release::public_key,
    trial::{self, Plan},
};
use crate::{AppState, app_commands};

/// Where Tauri's installer registers the program, under `HKEY_CURRENT_USER`.
const REGISTERED_AT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WTFSONOS";
const SECONDS_TO_START: u64 = 90;

pub struct ThisPc<R: Runtime> {
    app: AppHandle<R>,
    program: PathBuf,
    folder: PathBuf,
}

impl<R: Runtime> ThisPc<R> {
    pub fn new(app: &AppHandle<R>) -> Result<Self> {
        Ok(Self {
            app: app.clone(),
            program: std::env::current_exe().map_err(|e| Error::System(e.to_string()))?,
            folder: trial::folder(&UserFolders::of_this_user()?.local),
        })
    }

    /// Where updates are prepared.
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

impl<R: Runtime> Host for ThisPc<R> {
    fn updates_itself(&self) -> bool {
        // Tauri marks the program that it packs into an installer.
        matches!(bundle_type(), Some(BundleType::Nsis))
            && !public_key(&self.app).is_empty()
            && registered_folder().is_some_and(|folder| is_in(&self.program, &folder))
    }

    fn window_open(&self) -> bool {
        // One in the taskbar counts too: the person has not closed it.
        self.app.webview_windows().values().any(|window| window.is_visible().unwrap_or(true))
    }

    fn assistant_connected(&self) -> bool {
        // Each assistant runs its own `wtfsonos mcp`. When in doubt, one does.
        trial::running(&self.program).map_or(true, |processes| !processes.is_empty())
    }

    fn install(&self, version: &str, package: &[u8]) -> Result<()> {
        let plan = Plan {
            version: version.to_owned(),
            program: self.program.clone(),
            data: self.app.state::<AppState>().store.folder().to_owned(),
            registered_at: REGISTERED_AT.to_owned(),
            seconds_to_start: SECONDS_TO_START,
        };
        trial::begin(&self.folder, &plan, package)?;
        let app = self.app.clone();
        async_runtime::spawn(async move { app_commands::quit(&app).await });
        Ok(())
    }
}

fn registered_folder() -> Option<PathBuf> {
    let folder = CURRENT_USER.open(REGISTERED_AT).ok()?.get_string("InstallLocation").ok()?;
    // The installer writes it in quotes.
    Some(PathBuf::from(folder.trim_matches('"')))
}

fn is_in(program: &Path, folder: &Path) -> bool {
    let real = |path: &Path| fs::canonicalize(path).ok();
    let Some(own) = program.parent().and_then(real) else { return false };
    real(folder) == Some(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_elsewhere_is_not_the_installed_one() {
        let (installed, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let program = installed.path().join("wtfsonos.exe");
        assert!(is_in(&program, installed.path()));
        assert!(!is_in(&program, elsewhere.path()));
        assert!(!is_in(&program, &installed.path().join("gone")));
        // The program that runs this test was not packed into an installer.
        assert!(bundle_type().is_none());
    }
}
