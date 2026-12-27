//! Commands as the interface sends them: through Tauri's IPC, with camelCase arguments.

#![allow(clippy::unwrap_used)]

use std::{path::PathBuf, sync::Arc, time::Duration};

use serde_json::{Value, json};
use tauri::{
    WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets},
    webview::InvokeRequest,
};
use wtfsonos_app::{AppState, app};
use wtfsonos_core::{
    Caller, ControllerConfig, SonosController, discovery::StaticDiscovery, store::Store,
};
use wtfsonos_fake::{FakeHousehold, rooms::*};
use wtfsonos_mcp::clients::{Clients, UserFolders};
use wtfsonos_pc_audio::FakePcAudio;

struct TestApp {
    window: WebviewWindow<MockRuntime>,
    fake: FakeHousehold,
    _app: tauri::App<MockRuntime>,
    _folder: tempfile::TempDir,
}

async fn start() -> TestApp {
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
    let state = AppState {
        controller: Arc::new(controller),
        pc_audio: Ok(Arc::new(FakePcAudio::default())),
        clients: Clients::new(
            UserFolders {
                home: folder.path().join("home"),
                roaming: folder.path().join("roaming"),
                local: folder.path().join("local"),
            },
            PathBuf::from("wtfsonos.exe"),
        ),
        store,
    };
    let app = app::build(mock_builder(), state).build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    TestApp { window, fake, _app: app, _folder: folder }
}

impl TestApp {
    fn invoke(&self, command: &str, args: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: command.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(&self.window, request).map(|body| body.deserialize().unwrap())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_speaker_command_reaches_the_speaker() {
    let app = start().await;
    let room = app.fake.room(WORKSHOP);
    assert_eq!(app.invoke("play", json!({ "room": room })), Ok(Value::Null));
    assert_eq!(app.fake.state().primary(WORKSHOP).transport.state, "PLAYING");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_says_what_happened_and_what_to_do() {
    let app = start().await;
    let error = app.invoke("play", json!({ "room": "gone" })).unwrap_err();
    assert_eq!(
        error,
        json!({
            "kind": "notFound",
            "message": "That room is no longer in your Sonos system.",
            "nextStep": "Refresh and try again."
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setting_is_saved() {
    let app = start().await;
    let change = json!({ "change": { "setting": "volumeStep", "value": 50 } });
    assert_eq!(app.invoke("change_setting", change).unwrap()["volumeStep"], 10);
    assert_eq!(app.invoke("get_settings", json!({})).unwrap()["volumeStep"], 10);
}
