//! The icon beside the clock, its tooltip and its menu.

use tauri::{
    AppHandle, Runtime, async_runtime,
    image::Image,
    menu::{MenuBuilder, MenuEvent},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
};
use windows_registry::CURRENT_USER;
use wtfsonos_core::types::{AppPage, AppWindow, HotkeyAction};

use crate::{actions, app_commands, placement::Area, window};

const ID: &str = "main";
const FOR_DARK_TASKBAR: &[u8] = include_bytes!("../../assets/icon/tray-dark-taskbar.ico");
const FOR_LIGHT_TASKBAR: &[u8] = include_bytes!("../../assets/icon/tray-light-taskbar.ico");
/// The size of a tray icon at a scale of 100%.
const ICON: f64 = 16.0;

/// Which picture is right for the taskbar now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    light_taskbar: bool,
    pixels: u32,
}

impl Look {
    pub fn now<R: Runtime>(app: &AppHandle<R>) -> Self {
        let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
        // Windows can use one theme for apps and another for the taskbar. This is the taskbar's.
        let light_taskbar = CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_u32("SystemUsesLightTheme"))
            .is_ok_and(|light| light == 1);
        Self { light_taskbar, pixels: (ICON * scale).round() as u32 }
    }

    fn image(self) -> tauri::Result<Image<'static>> {
        let file = if self.light_taskbar { FOR_LIGHT_TASKBAR } else { FOR_DARK_TASKBAR };
        Image::from_bytes(picture(file, self.pixels).unwrap_or(file))
    }
}

/// The picture inside an `.ico` file that fits best: the smallest that is large enough, or else the
/// largest. Windows would otherwise shrink a large one, which blurs the letters.
fn picture(ico: &[u8], pixels: u32) -> Option<&[u8]> {
    let number = |at: usize, bytes: usize| -> Option<usize> {
        let field = ico.get(at..at + bytes)?;
        Some(field.iter().rev().fold(0, |sum, byte| (sum << 8) | usize::from(*byte)))
    };
    let mut best: Option<(u32, &[u8])> = None;
    for index in 0..number(4, 2)? {
        let entry = 6 + 16 * index;
        // A width of 256 is written as 0.
        let width = match number(entry, 1)? {
            0 => 256,
            width => u32::try_from(width).ok()?,
        };
        let (length, start) = (number(entry + 8, 4)?, number(entry + 12, 4)?);
        let bytes = ico.get(start..start.checked_add(length)?)?;
        let better = best.is_none_or(|(chosen, _)| {
            if chosen < pixels { width > chosen } else { (pixels..chosen).contains(&width) }
        });
        if better {
            best = Some((width, bytes));
        }
    }
    best.map(|(_, bytes)| bytes)
}

pub fn create<R: Runtime>(app: &AppHandle<R>, look: Look) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app)
        .text("play", "Play or pause")
        .text("next", "Next track")
        .text("previous", "Previous track")
        .separator()
        .text("open", "Open WTFSONOS")
        .text("mini", "Mini player")
        .separator()
        .text("rooms", "Rooms")
        .text("music", "Music")
        .text("alarms", "Alarms")
        .text("settings", "Settings")
        .separator()
        .text("quit", "Quit WTFSONOS")
        .build()?;
    TrayIconBuilder::with_id(ID)
        .icon(look.image()?)
        .tooltip("WTFSONOS\nLooking for speakers")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(chosen)
        .on_tray_icon_event(clicked)
        .build(app)?;
    Ok(())
}

pub fn set_look<R: Runtime>(app: &AppHandle<R>, look: Look) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id(ID) else { return Ok(()) };
    tray.set_icon(Some(look.image()?))
}

pub fn set_tooltip<R: Runtime>(app: &AppHandle<R>, text: &str) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id(ID) else { return Ok(()) };
    tray.set_tooltip(Some(text))
}

/// Where the icon is on the screen, in physical pixels.
pub fn icon_area<R: Runtime>(app: &AppHandle<R>) -> Option<Area> {
    let rect = app.tray_by_id(ID)?.rect().ok()??;
    let (at, size) = (rect.position.to_physical::<f64>(1.0), rect.size.to_physical::<f64>(1.0));
    Some(Area::new(at.x, at.y, size.width, size.height))
}

fn clicked<R: Runtime>(tray: &TrayIcon<R>, event: TrayIconEvent) {
    let TrayIconEvent::Click { button: MouseButton::Left, button_state, .. } = event else {
        return;
    };
    match button_state {
        MouseButtonState::Down => window::icon_pressed(tray.app_handle()),
        MouseButtonState::Up => window::icon_released(tray.app_handle()),
    }
}

fn chosen<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let (kind, page) = match event.id().as_ref() {
        "play" => return actions::start(app, HotkeyAction::PlayPause),
        "next" => return actions::start(app, HotkeyAction::Next),
        "previous" => return actions::start(app, HotkeyAction::Previous),
        "open" => (AppWindow::Main, None),
        "mini" => (AppWindow::Mini, None),
        "rooms" => (AppWindow::Main, Some(AppPage::Rooms)),
        "music" => (AppWindow::Main, Some(AppPage::Music)),
        "alarms" => (AppWindow::Main, Some(AppPage::Alarms)),
        "settings" => (AppWindow::Main, Some(AppPage::Settings)),
        "quit" => {
            let app = app.clone();
            async_runtime::spawn(async move { app_commands::quit(&app).await });
            return;
        }
        _ => return,
    };
    let app = app.clone();
    async_runtime::spawn(async move {
        if let Err(error) = window::show(&app, kind, page).await {
            tracing::warn!("{kind:?}: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scale_gets_a_picture_that_is_not_blurred() {
        for file in [FOR_DARK_TASKBAR, FOR_LIGHT_TASKBAR] {
            for (pixels, expected) in [(16, 16), (18, 20), (20, 20), (24, 24), (28, 32), (96, 48)] {
                let image = Image::from_bytes(picture(file, pixels).unwrap()).unwrap();
                assert_eq!((image.width(), image.height()), (expected, expected), "{pixels}");
            }
        }
        assert_eq!(picture(b"\0\0\x01\0\x01\0", 16), None, "a cut file");
    }

    #[test]
    fn the_picture_stands_out_from_the_taskbar() {
        let brightness = |light_taskbar| {
            let image = Look { light_taskbar, pixels: 32 }.image().unwrap();
            let solid: Vec<_> = image.rgba().chunks(4).filter(|p| p[3] > 200).collect();
            // The orange letter is the same in both, so the middle pixel decides.
            let mut levels: Vec<u8> = solid.iter().map(|p| p[2]).collect();
            levels.sort_unstable();
            levels[levels.len() / 2]
        };
        assert!(brightness(false) > 200, "light letters on a dark taskbar");
        assert!(brightness(true) < 60, "dark letters on a light taskbar");
    }
}
