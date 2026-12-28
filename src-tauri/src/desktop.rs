//! Everything the app does to Windows outside its own windows. Tests put a pretend desktop here,
//! so that they never touch this PC's startup list, keys or tray.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use auto_launch::{AutoLaunch, WindowsEnableMode};
use tauri::{AppHandle, Manager, Runtime, async_runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use windows::{
    UI::ViewManagement::UISettings,
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, w},
};
use wtfsonos_core::{
    Error, Result,
    types::{Hotkey, HotkeyAction},
};

use crate::{
    AppState, MINIMIZED, actions,
    media::{self, MediaPanel},
    playing::NowPlaying,
    tray::{self, Look},
};

pub trait Desktop: Send + Sync {
    /// Whether Windows starts the app at sign-in. A person can also change it in Task Manager.
    fn starts_at_sign_in(&self) -> Result<bool>;
    fn set_start_at_sign_in(&self, on: bool) -> Result<()>;
    /// Listens to these hotkeys and no others. If Windows refuses one, nothing changes.
    fn set_hotkeys(&self, hotkeys: &[Hotkey]) -> Result<()>;
    /// The keys that do not work now, because another program has them.
    fn refused_hotkeys(&self, hotkeys: &[Hotkey]) -> Vec<String>;
    fn set_media_keys(&self, on: bool) -> Result<()>;
    /// Updates the tray and the media panel. Called after every read of the speakers.
    fn show(&self, playing: Option<&NowPlaying>, tooltip: &str);
    /// The Windows setting "Text size", from 1 to 2.25.
    fn text_scale(&self) -> f64;
    /// Opens an address of ours in the browser.
    fn open(&self, address: &'static str) -> Result<()>;
}

/// The real one.
pub struct WindowsDesktop<R: Runtime> {
    app: AppHandle<R>,
    hotkeys: Mutex<Vec<(Shortcut, HotkeyAction)>>,
    panel: Arc<Mutex<Option<MediaPanel>>>,
    shown: Arc<Mutex<Shown>>,
}

/// What Windows shows now, so that it is told only about changes.
struct Shown {
    look: Look,
    tooltip: String,
    playing: Option<NowPlaying>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::System(error.to_string())
}

impl<R: Runtime> WindowsDesktop<R> {
    /// Also puts the icon beside the clock.
    pub fn new(app: &AppHandle<R>) -> Result<Self> {
        let look = Look::now(app);
        tray::create(app, look).map_err(failed)?;
        Ok(Self {
            app: app.clone(),
            hotkeys: Mutex::default(),
            panel: Arc::default(),
            shown: Arc::new(Mutex::new(Shown { look, tooltip: String::new(), playing: None })),
        })
    }

    fn listen(&self, shortcut: Shortcut, action: HotkeyAction) -> Result<()> {
        self.app
            .global_shortcut()
            .on_shortcut(shortcut, move |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    actions::start(app, action);
                }
            })
            .map_err(failed)
    }

    /// Fetches the art of the track in the panel. The track may have changed by the time it is
    /// here, and then it is thrown away.
    fn load_art(&self, playing: &NowPlaying) {
        let Some(art) = playing.art.clone() else { return };
        let (app, panel, shown) = (self.app.clone(), self.panel.clone(), self.shown.clone());
        async_runtime::spawn(async move {
            let controller = &app.state::<AppState>().controller;
            let Ok(loaded) = controller.load_art(art.clone()).await else { return };
            let made = async_runtime::spawn_blocking(move || media::picture(&loaded.bytes)).await;
            let Ok(Ok(picture)) = made else { return };
            let panel = lock(&panel);
            let still = lock(&shown).playing.as_ref().is_some_and(|p| p.art.as_ref() == Some(&art));
            if let (true, Some(panel)) = (still, panel.as_ref()) {
                let _ = panel.show_art(Some(&picture));
            }
        });
    }
}

/// Always this user's list. With administrator rights, Tauri's plugin for this would start the app for
/// everyone who uses the PC, and the uninstall could not take that back.
fn startup_entry() -> Result<AutoLaunch> {
    let program = std::env::current_exe().map_err(failed)?;
    let program = program.to_string_lossy();
    // The installer's template removes the startup entry by this name.
    Ok(AutoLaunch::new("WTFSONOS", &program, WindowsEnableMode::CurrentUser, &[MINIMIZED]))
}

impl<R: Runtime> Desktop for WindowsDesktop<R> {
    fn starts_at_sign_in(&self) -> Result<bool> {
        startup_entry()?.is_enabled().map_err(failed)
    }

    fn set_start_at_sign_in(&self, on: bool) -> Result<()> {
        let startup = startup_entry()?;
        if on { startup.enable() } else { startup.disable() }.map_err(failed)
    }

    fn set_hotkeys(&self, hotkeys: &[Hotkey]) -> Result<()> {
        let wanted = parse(hotkeys)?;
        let mut current = lock(&self.hotkeys);
        let forget = || self.app.global_shortcut().unregister_all().map_err(failed);
        forget()?;
        for (index, (shortcut, action)) in wanted.iter().enumerate() {
            if let Err(error) = self.listen(*shortcut, *action) {
                tracing::warn!("a hotkey was refused: {error}");
                forget()?;
                current.retain(|(shortcut, action)| self.listen(*shortcut, *action).is_ok());
                let keys = &hotkeys[index].keys;
                return Err(Error::InvalidInput(format!("Another program already uses {keys}.")));
            }
        }
        *current = wanted;
        Ok(())
    }

    fn refused_hotkeys(&self, hotkeys: &[Hotkey]) -> Vec<String> {
        let working = lock(&self.hotkeys);
        let works = |hotkey: &Hotkey| {
            let parsed = hotkey.keys.parse::<Shortcut>();
            parsed.is_ok_and(|p| working.iter().any(|(shortcut, _)| *shortcut == p))
        };
        hotkeys.iter().filter(|h| !works(h)).map(|h| h.keys.clone()).collect()
    }

    fn set_media_keys(&self, on: bool) -> Result<()> {
        let mut panel = lock(&self.panel);
        if !on {
            *panel = None;
        } else if panel.is_none() {
            // Any window of ours will do, and the flyout always exists.
            let window = self.app.get_webview_window("flyout");
            let window = window.ok_or_else(|| failed("there is no window"))?.hwnd();
            let app = self.app.clone();
            let made = MediaPanel::new(window.map_err(failed)?, move |a| actions::start(&app, a));
            let made = made.map_err(failed)?;
            let playing = lock(&self.shown).playing.clone();
            made.show(playing.as_ref()).map_err(failed)?;
            *panel = Some(made);
            if let Some(playing) = &playing {
                self.load_art(playing);
            }
        }
        Ok(())
    }

    fn show(&self, playing: Option<&NowPlaying>, tooltip: &str) {
        let look = Look::now(&self.app);
        let panel = lock(&self.panel);
        let mut shown = lock(&self.shown);
        if shown.look != look {
            shown.look = look;
            if let Err(error) = tray::set_look(&self.app, look) {
                tracing::warn!("the tray icon: {error}");
            }
        }
        if shown.tooltip != tooltip {
            tooltip.clone_into(&mut shown.tooltip);
            if let Err(error) = tray::set_tooltip(&self.app, tooltip) {
                tracing::warn!("the tray tooltip: {error}");
            }
        }
        if shown.playing.as_ref() != playing {
            let art = |p: Option<&NowPlaying>| p.and_then(|p| p.art.clone());
            let new_art = art(shown.playing.as_ref()) != art(playing);
            shown.playing = playing.cloned();
            let Some(panel) = panel.as_ref() else { return };
            if new_art {
                let _ = panel.show_art(None);
            }
            if let Err(error) = panel.show(playing) {
                tracing::warn!("the media panel: {error}");
            }
            if let (true, Some(playing)) = (new_art, playing) {
                self.load_art(playing);
            }
        }
    }

    fn text_scale(&self) -> f64 {
        let scale = UISettings::new().and_then(|settings| settings.TextScaleFactor());
        scale.unwrap_or(1.0).clamp(1.0, 2.25)
    }

    fn open(&self, address: &'static str) -> Result<()> {
        // SAFETY: both strings live until the call returns.
        let answer = unsafe {
            ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL)
        };
        // Windows returns a number above 32 for success, as a handle, for historic reasons.
        if answer.0 as usize > 32 { Ok(()) } else { Err(failed("no browser could be opened")) }
    }
}

/// Every hotkey as Windows needs it.
fn parse(hotkeys: &[Hotkey]) -> Result<Vec<(Shortcut, HotkeyAction)>> {
    let mut parsed: Vec<(Shortcut, HotkeyAction)> = Vec::new();
    for Hotkey { keys, action } in hotkeys {
        let shortcut: Shortcut =
            keys.parse().map_err(|_| Error::InvalidInput(format!("{keys} cannot be a hotkey.")))?;
        if parsed.iter().any(|(other, _)| *other == shortcut) {
            return Err(Error::InvalidInput(format!("{keys} is used for two actions.")));
        }
        parsed.push((shortcut, *action));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotkey(keys: &str, action: HotkeyAction) -> Hotkey {
        Hotkey { keys: keys.to_owned(), action }
    }

    /// The forms that `accelerator` in ui/src/views/hotkeys.tsx makes.
    #[test]
    fn every_key_the_interface_can_record_is_understood() {
        for key in [
            "A",
            "Z",
            "0",
            "9",
            "Up",
            "Down",
            "Left",
            "Right",
            "F1",
            "F24",
            "Numpad0",
            "Numpad9",
            "Space",
            "Enter",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "Insert",
            "Delete",
            "Backspace",
            "Minus",
            "Equal",
            "Comma",
            "Period",
            "Slash",
            "Semicolon",
            "Quote",
            "BracketLeft",
            "BracketRight",
            "Backslash",
            "Backquote",
        ] {
            let keys = format!("Ctrl+Alt+Shift+Super+{key}");
            assert!(parse(&[hotkey(&keys, HotkeyAction::Next)]).is_ok(), "{keys}");
        }
        assert!(parse(&[hotkey("F9", HotkeyAction::Next)]).is_ok());
    }

    #[test]
    fn keys_that_cannot_work_are_refused_with_a_reason() {
        let error = parse(&[hotkey("Ctrl+Nonsense", HotkeyAction::Next)]).unwrap_err();
        assert_eq!(error.to_string(), "Ctrl+Nonsense cannot be a hotkey.");
        let twice = [
            hotkey("Ctrl+1", HotkeyAction::Next),
            hotkey("Control+Digit1", HotkeyAction::Previous),
        ];
        let error = parse(&twice).unwrap_err();
        assert_eq!(error.to_string(), "Control+Digit1 is used for two actions.");
    }
}
