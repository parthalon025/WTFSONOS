//! The flyout, the full window and the mini player. All three stay alive while hidden, so that
//! they open at once and keep their place.

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Runtime, Url,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent, async_runtime,
    webview::{NewWindowResponse, PageLoadEvent},
};
use tokio::time::sleep;
use wtfsonos_core::{
    Error, Result, events,
    types::{AppPage, AppWindow, Settings, Theme},
};

use crate::{
    AppState,
    placement::{Area, beside},
    tray,
};

/// The space between the taskbar and the flyout, in logical pixels, as Windows' own flyouts have.
const GAP: f64 = 12.0;
/// A click on the tray icon takes the focus first, which hides the flyout. A click this soon after
/// it was therefore meant to close it.
const SAME_CLICK: Duration = Duration::from_millis(300);
/// Focus moves between the window and its page. This is how long such a move may take.
const FOCUS_SETTLES: Duration = Duration::from_millis(60);

/// What the tray needs to know to open and close the flyout with one icon.
#[derive(Default)]
pub struct Flyout {
    lost_focus: Mutex<Option<Instant>>,
    /// Set when the mouse button goes down on the icon while the flyout is open.
    closing: AtomicBool,
}

impl Flyout {
    fn just_closed(&self) -> bool {
        let lost = *self.lost_focus.lock().unwrap_or_else(PoisonError::into_inner);
        lost.is_some_and(|at| at.elapsed() < SAME_CLICK)
    }

    fn lost_focus(&self) {
        *self.lost_focus.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }
}

pub fn label(window: AppWindow) -> &'static str {
    match window {
        AppWindow::Flyout => "flyout",
        AppWindow::Main => "main",
        AppWindow::Mini => "mini",
    }
}

/// In logical pixels. The window grows with the text, so that as much fits in as before.
fn size(window: AppWindow, text_scale: f64) -> (f64, f64) {
    let (width, height) = match window {
        AppWindow::Flyout => (400.0, 640.0),
        AppWindow::Main => (1100.0, 760.0),
        AppWindow::Mini => (360.0, 156.0),
    };
    (width * text_scale, height * text_scale)
}

fn text_scale<R: Runtime>(app: &AppHandle<R>) -> f64 {
    app.state::<AppState>().desktop.text_scale()
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::System(error.to_string())
}

/// True while a person can see any window.
pub fn any_open<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.webview_windows()
        .values()
        .any(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}

/// Opens a window, or brings it to the front, and turns to `page`. Not for the main thread, where
/// making a window would wait for itself.
pub async fn show<R: Runtime>(
    app: &AppHandle<R>,
    window: AppWindow,
    page: Option<AppPage>,
) -> Result<()> {
    let state = app.state::<AppState>();
    let _one_at_a_time = state.opening.lock().await;
    let Some(existing) = app.get_webview_window(label(window)) else {
        // It shows itself when its page is there, so that no empty window is seen.
        let settings = state.store.read::<Settings>().unwrap_or_default();
        return create(app, window, page, settings.theme, true).map(drop);
    };
    if let Some(page) = page {
        app.emit_to(label(window), events::NAVIGATE, page).map_err(failed)?;
    }
    present(&existing, window)
}

pub async fn toggle_flyout<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let open = app.get_webview_window("flyout").is_some_and(|w| w.is_visible().unwrap_or(false));
    if open { hide(app, AppWindow::Flyout) } else { show(app, AppWindow::Flyout, None).await }
}

/// The mouse button went down on the tray icon.
pub fn icon_pressed<R: Runtime>(app: &AppHandle<R>) {
    let flyout = &app.state::<AppState>().flyout;
    let open = app.get_webview_window("flyout").is_some_and(|w| w.is_visible().unwrap_or(false));
    flyout.closing.store(open || flyout.just_closed(), Ordering::SeqCst);
}

/// The mouse button came up again.
pub fn icon_released<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    async_runtime::spawn(async move {
        let closing = app.state::<AppState>().flyout.closing.swap(false, Ordering::SeqCst);
        let done = if closing {
            hide(&app, AppWindow::Flyout)
        } else {
            show(&app, AppWindow::Flyout, None).await
        };
        if let Err(error) = done {
            tracing::warn!("the flyout: {error}");
        }
    });
}

pub fn hide<R: Runtime>(app: &AppHandle<R>, window: AppWindow) -> Result<()> {
    match app.get_webview_window(label(window)) {
        Some(window) => window.hide().map_err(failed),
        None => Ok(()),
    }
}

/// Makes a window, hidden. With `show`, it appears once its page has loaded.
pub fn create<R: Runtime>(
    app: &AppHandle<R>,
    window: AppWindow,
    page: Option<AppPage>,
    theme: Theme,
    show: bool,
) -> Result<WebviewWindow<R>> {
    let name = label(window);
    let mut address = format!("index.html?window={name}");
    // The page cannot hear an event before it has loaded.
    if let Some(page) = page.and_then(|p| serde_json::to_value(p).ok()) {
        address.push_str(&format!("&page={}", page.as_str().unwrap_or_default()));
    }
    let text_scale = text_scale(app);
    let (width, height) = size(window, text_scale);
    let waiting = AtomicBool::new(show);
    let builder = WebviewWindowBuilder::new(app, name, WebviewUrl::App(address.into()))
        .title("WTFSONOS")
        .visible(false)
        .inner_size(width, height)
        .theme(window_theme(theme))
        .on_navigation(is_ours)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_page_load(move |loaded, load| {
            if load.event() == PageLoadEvent::Finished && waiting.swap(false, Ordering::SeqCst) {
                // This is the main thread, which must stay free.
                async_runtime::spawn(async move {
                    if let Err(error) = present(&loaded, window) {
                        tracing::warn!("the {} window: {error}", loaded.label());
                    }
                });
            }
        });
    let builder = match window {
        // On a small or strongly scaled screen it would otherwise be larger than the screen, with
        // its title bar out of reach.
        AppWindow::Main => builder.min_inner_size(420.0, 480.0).prevent_overflow().center(),
        AppWindow::Flyout | AppWindow::Mini => builder
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .skip_taskbar(true)
            .always_on_top(true),
    };
    let made = builder.build().map_err(failed)?;
    made.set_zoom(text_scale).map_err(failed)?;
    if window == AppWindow::Mini {
        // Once only: afterwards it stays where the person put it.
        place(&made, window)?;
    }
    Ok(made)
}

/// Matches what a window shows, and the size of the two small ones, to the text size of Windows.
/// The full window keeps the size the person gave it.
fn fit<R: Runtime>(window: &WebviewWindow<R>, kind: AppWindow) -> Result<()> {
    let text_scale = text_scale(window.app_handle());
    window.set_zoom(text_scale).map_err(failed)?;
    match kind {
        AppWindow::Flyout => place(window, kind),
        AppWindow::Mini => {
            let (width, height) = size(kind, text_scale);
            window.set_size(LogicalSize::new(width, height)).map_err(failed)
        }
        AppWindow::Main => Ok(()),
    }
}

/// The text size changed: the windows that are there follow, open or hidden.
pub fn rescale<R: Runtime>(app: &AppHandle<R>) {
    for kind in [AppWindow::Flyout, AppWindow::Main, AppWindow::Mini] {
        if let Some(window) = app.get_webview_window(label(kind))
            && let Err(error) = fit(&window, kind)
        {
            tracing::warn!("the text size of the {} window: {error}", label(kind));
        }
    }
}

fn present<R: Runtime>(window: &WebviewWindow<R>, kind: AppWindow) -> Result<()> {
    // The person may have changed the text size since it was open.
    fit(window, kind)?;
    if window.is_minimized().map_err(failed)? {
        window.unminimize().map_err(failed)?;
    }
    window.show().and_then(|()| window.set_focus()).map_err(failed)?;
    window.state::<AppState>().poller.wake();
    Ok(())
}

/// Puts a window beside the tray icon, on the monitor that has it, at the scale of that monitor.
fn place<R: Runtime>(window: &WebviewWindow<R>, kind: AppWindow) -> Result<()> {
    let icon = tray::icon_area(window.app_handle());
    let monitors = window.available_monitors().map_err(failed)?;
    let whole = |m: &tauri::Monitor| {
        let (at, size) = (m.position(), m.size());
        Area::new(at.x.into(), at.y.into(), size.width.into(), size.height.into())
    };
    let with_icon = icon.and_then(|i| monitors.iter().find(|m| whole(m).contains(i.center())));
    let monitor = match with_icon {
        Some(monitor) => monitor.clone(),
        None => match window.primary_monitor().map_err(failed)? {
            Some(monitor) => monitor,
            None => return Ok(()),
        },
    };
    let screen = whole(&monitor);
    let work = monitor.work_area();
    let work = Area::new(
        work.position.x.into(),
        work.position.y.into(),
        work.size.width.into(),
        work.size.height.into(),
    );
    // Without an icon: the corner where the clock usually is.
    let icon = icon.filter(|_| with_icon.is_some());
    let icon = icon.unwrap_or(Area::new(screen.right - 1.0, screen.bottom - 1.0, 1.0, 1.0));
    let scale = monitor.scale_factor();
    let (width, height) = size(kind, text_scale(window.app_handle()));
    let area = beside(&icon, &screen, &work, (width * scale, height * scale), GAP * scale);

    let position = PhysicalPosition::new(area.left, area.top);
    let size = PhysicalSize::new(area.right - area.left, area.bottom - area.top);
    // Windows resizes a window that comes to a monitor with another scale, so the size is set
    // after the move.
    window.set_position(position).and_then(|()| window.set_size(size)).map_err(failed)?;
    // The window has an unseen frame around it. What a person sees goes to the position.
    let (outer, inner) = (window.outer_position(), window.inner_position());
    let (outer, inner) = (outer.map_err(failed)?, inner.map_err(failed)?);
    let position = PhysicalPosition::new(
        area.left - f64::from(inner.x - outer.x),
        area.top - f64::from(inner.y - outer.y),
    );
    window.set_position(position).map_err(failed)
}

pub fn set_theme<R: Runtime>(app: &AppHandle<R>, theme: Theme) {
    for window in app.webview_windows().values() {
        if let Err(error) = window.set_theme(window_theme(theme)) {
            tracing::warn!("the theme of {}: {error}", window.label());
        }
    }
}

fn window_theme(theme: Theme) -> Option<tauri::Theme> {
    match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

/// Our own page only: a window can never turn into a browser.
fn is_ours(url: &Url) -> bool {
    let development = cfg!(dev) && url.host_str() == Some("127.0.0.1") && url.port() == Some(1430);
    let host =
        url.host_str() == Some("tauri.localhost") && matches!(url.scheme(), "http" | "https");
    host || development || url.scheme() == "tauri"
}

pub fn on_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    match event {
        // Closing only hides, because the app lives in the tray.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if let Err(error) = window.hide() {
                tracing::warn!("closing {}: {error}", window.label());
            }
        }
        WindowEvent::Focused(false) if window.label() == "flyout" => {
            let window = window.clone();
            async_runtime::spawn(async move {
                sleep(FOCUS_SETTLES).await;
                if !in_front(&window) && window.is_visible().unwrap_or(false) {
                    window.state::<AppState>().flyout.lost_focus();
                    let _ = window.hide();
                }
            });
        }
        WindowEvent::ThemeChanged(_) => window.state::<AppState>().poller.wake(),
        _ => {}
    }
}

/// Whether the person is still working in this window. Its focus can be in the page or in a list
/// that the page has opened.
fn in_front<R: Runtime>(window: &Window<R>) -> bool {
    // SAFETY: it takes no arguments and only reads.
    let front = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    window.hwnd().is_ok_and(|own| own == front)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_grow_with_the_text() {
        assert_eq!(size(AppWindow::Flyout, 1.0), (400.0, 640.0));
        assert_eq!(size(AppWindow::Flyout, 2.25), (900.0, 1440.0));
        assert_eq!(size(AppWindow::Mini, 1.5), (540.0, 234.0));
    }

    #[test]
    fn a_window_stays_on_the_apps_own_page() {
        let ours = |url: &str| is_ours(&url.parse().unwrap());
        assert!(ours("http://tauri.localhost/index.html?window=main"));
        for other in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "http://art.localhost/x",
            "file:///C:/Windows/win.ini",
            "http://127.0.0.1:1400/",
            "data:text/html,x",
        ] {
            assert!(!ours(other), "{other}");
        }
    }

    #[test]
    fn a_click_on_the_icon_right_after_the_flyout_closed_belongs_to_the_closing() {
        let flyout = Flyout::default();
        assert!(!flyout.just_closed());
        flyout.lost_focus();
        assert!(flyout.just_closed());
        *flyout.lost_focus.lock().unwrap() = Instant::now().checked_sub(SAME_CLICK * 2);
        assert!(!flyout.just_closed());
    }
}
