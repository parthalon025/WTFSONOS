//! The WTFSONOS program: tray app, MCP server and uninstall clean-up in one executable.

pub mod actions;
pub mod app;
mod app_commands;
pub mod art;
mod cleanup;
pub mod desktop;
mod log;
mod mcp;
mod media;
mod placement;
pub mod playing;
mod poller;
mod speaker_commands;
mod state;
mod tray;
pub mod updates;
mod window;

use std::process::ExitCode;

pub use state::AppState;

/// Starts the app without opening a window. Windows uses it at sign-in.
pub const MINIMIZED: &str = "--minimized";

/// What this process was started to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The tray app. It opens the flyout, unless it was started with [`MINIMIZED`].
    App { minimized: bool },
    /// `wtfsonos mcp`: serve MCP over standard input and output.
    Mcp,
    /// `wtfsonos --uninstall-cleanup`: undo every change to Windows. The uninstaller runs it.
    Cleanup,
    /// `wtfsonos --finish-update`: install a new version while the app is closed. The app starts it.
    FinishUpdate,
}

impl Mode {
    pub fn from_args(mut args: impl Iterator<Item = String>) -> Self {
        match args.next().as_deref() {
            Some("mcp") => Self::Mcp,
            Some("--uninstall-cleanup") => Self::Cleanup,
            Some(updates::trial::ARGUMENT) => Self::FinishUpdate,
            argument => Self::App { minimized: argument == Some(MINIMIZED) },
        }
    }
}

/// Decides the mode before any window or single-instance code runs.
pub fn run(args: impl Iterator<Item = String>) -> ExitCode {
    let result = match Mode::from_args(args) {
        Mode::App { minimized } => app::run(minimized),
        Mode::Mcp => mcp::run(),
        Mode::Cleanup => return cleanup::run(),
        Mode::FinishUpdate => return updates::trial::finish(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error} {}", error.next_step());
            ExitCode::FAILURE
        }
    }
}

/// The modes without a window bring their own runtime.
fn block_on<T>(work: impl Future<Output = wtfsonos_core::Result<T>>) -> wtfsonos_core::Result<T> {
    tokio::runtime::Runtime::new()
        .map_err(|e| wtfsonos_core::Error::System(e.to_string()))?
        .block_on(work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_argument_picks_the_mode() {
        let mode = |args: &[&str]| Mode::from_args(args.iter().map(|a| (*a).to_owned()));
        assert_eq!(mode(&[]), Mode::App { minimized: false });
        assert_eq!(mode(&["--unknown"]), Mode::App { minimized: false });
        assert_eq!(mode(&["mcp"]), Mode::Mcp);
        assert_eq!(mode(&["--uninstall-cleanup"]), Mode::Cleanup);
        assert_eq!(mode(&["--finish-update"]), Mode::FinishUpdate);
        assert_eq!(mode(&["--minimized", "mcp"]), Mode::App { minimized: true });
    }
}
