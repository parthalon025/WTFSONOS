//! The app with a pretend household, pretend PC sound and a pretend desktop. The permissions are
//! the real ones.

#![allow(clippy::unwrap_used, dead_code)]

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use serde_json::{Value, json};
use tauri::{
    AppHandle, Listener, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};
use wtfsonos_app::{AppState, app, desktop::Desktop, playing::NowPlaying};
use wtfsonos_core::{
    Caller, ControllerConfig, Error, Result as CoreResult, SonosController,
    discovery::StaticDiscovery, store::Store, types::Hotkey,
};
use wtfsonos_fake::FakeHousehold;
use wtfsonos_mcp::clients::{Clients, UserFolders};
use wtfsonos_pc_audio::FakePcAudio;

/// Remembers what it was asked and changes nothing on this PC.
#[derive(Default)]
pub struct FakeDesktop {
    pub calls: Mutex<Vec<String>>,
    pub tooltip: Mutex<String>,
    /// Keys that another program has.
    pub taken: Mutex<Vec<String>>,
}

impl FakeDesktop {
    fn called(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    pub fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl Desktop for FakeDesktop {
    fn starts_at_sign_in(&self) -> CoreResult<bool> {
        Ok(false)
    }
    fn set_start_at_sign_in(&self, on: bool) -> CoreResult<()> {
        self.called(format!("sign-in {on}"));
        Ok(())
    }
    fn set_hotkeys(&self, hotkeys: &[Hotkey]) -> CoreResult<()> {
        if let Some(keys) = self.refused_hotkeys(hotkeys).first() {
            return Err(Error::InvalidInput(format!("Another program already uses {keys}.")));
        }
        self.called(format!("hotkeys {}", hotkeys.len()));
        Ok(())
    }
    fn refused_hotkeys(&self, hotkeys: &[Hotkey]) -> Vec<String> {
        let taken = self.taken.lock().unwrap();
        hotkeys.iter().map(|h| h.keys.clone()).filter(|k| taken.contains(k)).collect()
    }
    fn set_media_keys(&self, on: bool) -> CoreResult<()> {
        self.called(format!("media keys {on}"));
        Ok(())
    }
    fn text_scale(&self) -> f64 {
        1.0
    }
    fn show(&self, _playing: Option<&NowPlaying>, tooltip: &str) {
        tooltip.clone_into(&mut self.tooltip.lock().unwrap());
    }
    fn open(&self, address: &'static str) -> CoreResult<()> {
        self.called(format!("open {address}"));
        Ok(())
    }
}

pub struct TestApp {
    pub main: WebviewWindow<MockRuntime>,
    pub mini: WebviewWindow<MockRuntime>,
    pub fake: FakeHousehold,
    pub desktop: Arc<FakeDesktop>,
    pub store: Store,
    app: tauri::App<MockRuntime>,
    _folder: tempfile::TempDir,
}

pub async fn start() -> TestApp {
    let fake = FakeHousehold::start().await;
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path().join("data"));
    let controller = SonosController::new(ControllerConfig {
        caller: Caller::Person,
        store: store.clone(),
        discovery: Arc::new(StaticDiscovery(fake.addresses())),
        clips: None,
        timeout: Duration::from_secs(2),
    })
    .unwrap();
    let desktop = Arc::new(FakeDesktop::default());
    let state = AppState::new(
        Arc::new(controller),
        Ok(Arc::new(FakePcAudio::default())),
        Clients::new(
            UserFolders {
                home: folder.path().join("home"),
                roaming: folder.path().join("roaming"),
                local: folder.path().join("local"),
            },
            PathBuf::from("wtfsonos.exe"),
        ),
        store.clone(),
        desktop.clone(),
    );
    let app = app::build(mock_builder()).manage(state).build(app::context()).unwrap();
    let window = |label: &str| {
        WebviewWindowBuilder::new(&app, label, Default::default())
            // Tauri makes this folder. By default it is the real one of this user.
            .data_directory(folder.path().join("webview"))
            .build()
            .unwrap()
    };
    // The flyout too: made by the app, it would use the real folder.
    let (main, mini, _) = (window("main"), window("mini"), window("flyout"));
    TestApp { main, mini, fake, desktop, store, app, _folder: folder }
}

impl TestApp {
    pub fn handle(&self) -> &AppHandle<MockRuntime> {
        self.app.handle()
    }

    /// Sends a command as the full window does.
    pub fn invoke(&self, command: &str, args: Value) -> Result<Value, Value> {
        invoke_from(&self.main, command, args)
    }

    /// Every payload of an event from now on.
    pub fn events(&self, name: &str) -> Events {
        let (sender, receiver) = mpsc::channel();
        self.handle().listen_any(name.to_owned(), move |event| {
            let _ = sender.send(serde_json::from_str(event.payload()).unwrap());
        });
        Events(receiver)
    }

    /// The setting to pass to `change_setting`.
    pub fn change(&self, setting: &str, value: Value) -> Result<Value, Value> {
        self.invoke("change_setting", json!({ "change": { "setting": setting, "value": value } }))
    }
}

pub fn invoke_from(
    window: &WebviewWindow<MockRuntime>,
    command: &str,
    args: Value,
) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: command.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
}

pub struct Events(mpsc::Receiver<Value>);

impl Events {
    /// The next payload for which `wanted` holds.
    pub fn next(&self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let event = self.0.recv_timeout(Duration::from_secs(10)).expect("no such event came");
            if wanted(&event) {
                return event;
            }
        }
    }

    pub fn all_so_far(&self) -> Vec<Value> {
        self.0.try_iter().collect()
    }
}
