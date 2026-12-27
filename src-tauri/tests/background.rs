//! What the app does without being asked: telling the windows and the tray what changed.

#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use serde_json::{Value, json};
use support::{TestApp, start};
use tauri::http::{Method, Request, StatusCode};
use wtfsonos_app::{app, art};
use wtfsonos_core::types::{Hotkey, HotkeyAction, Settings};
use wtfsonos_fake::{Fault, rooms::*};

fn playing(system: &Value, room: &str) -> bool {
    let groups = system["groups"].as_array().unwrap();
    groups.iter().any(|g| g["coordinator"] == room && g["playback"]["state"] == "playing")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_is_followed_by_the_new_state() {
    let app = start().await;
    let room = app.fake.room(WORKSHOP);
    app.change("defaultRoom", json!(room)).unwrap();
    let systems = app.events("system-changed");
    app::start_background(app.handle());
    let first = systems.next(|_| true);
    assert!(!playing(&first, &room));

    app.invoke("play", json!({ "room": room })).unwrap();
    systems.next(|system| playing(system, &room));
    let tooltip = app.desktop.tooltip.lock().unwrap().clone();
    assert!(tooltip.starts_with("Workshop\n"), "{tooltip}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_while_nothing_changes() {
    let app = start().await;
    let systems = app.events("system-changed");
    app::start_background(app.handle());
    systems.next(|_| true);
    let reads = app.fake.topology_reads();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(app.fake.topology_reads() > reads, "it went on reading");
    assert_eq!(systems.all_so_far(), Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_connection_and_its_return_are_each_told_once() {
    let app = start().await;
    let (systems, connection) = (app.events("system-changed"), app.events("connection-changed"));
    app::start_background(app.handle());
    systems.next(|_| true);

    app.fake.break_all(&Fault::UpnpOff).await;
    assert_eq!(connection.next(|_| true)["kind"], "upnpDisabled");
    // A window that asks meanwhile gets the reason itself.
    assert_eq!(app.invoke("get_system", json!({})).unwrap_err()["kind"], "upnpDisabled");
    assert!(app.desktop.tooltip.lock().unwrap().contains("UPnP"));

    for room in [CINEMA, OBSERVATORY, GREENHOUSE, WORKSHOP, BOATHOUSE, LIGHTHOUSE] {
        app.fake.heal(room).await;
    }
    assert_eq!(connection.next(|_| true), Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_list_is_announced_with_its_room() {
    let app = start().await;
    let lists = app.events("content-changed");
    let room = app.fake.room(WORKSHOP);
    app.invoke("clear_queue", json!({ "room": room })).unwrap();
    assert_eq!(lists.next(|_| true), json!({ "area": "queue", "room": room }));
    app.invoke("create_playlist", json!({ "title": "Mix" })).unwrap();
    assert_eq!(lists.next(|_| true), json!({ "area": "playlists", "room": null }));
    // A command that fails, or that only reads, changes no list.
    app.invoke("clear_queue", json!({ "room": "gone" })).unwrap_err();
    app.invoke("list_playlists", json!({})).unwrap();
    assert_eq!(lists.all_so_far(), Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_sound_changes_reach_every_window() {
    let app = start().await;
    let sound = app.events("pc-audio-changed");
    app::start_background(app.handle());
    // The listener starts in the background.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let room = app.fake.room(WORKSHOP);
    app.invoke("send_pc_sound", json!({ "room": room, "onlyThisRoom": false })).unwrap();
    assert_eq!(sound.next(|_| true)["state"], json!({ "kind": "streaming", "room": room }));
}

async fn act(app: &TestApp, action: HotkeyAction) {
    wtfsonos_app::actions::act(app.handle(), action).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn hotkeys_act_on_the_default_room_and_its_group() {
    let app = start().await;
    let room = app.fake.room(WORKSHOP);
    app.change("defaultRoom", json!(room)).unwrap();
    app.change("volumeStep", json!(4)).unwrap();
    let state = |app: &TestApp| app.fake.state().primary(WORKSHOP).transport.state;

    act(&app, HotkeyAction::PlayPause).await;
    assert_eq!(state(&app), "PLAYING");
    act(&app, HotkeyAction::PlayPause).await;
    assert_ne!(state(&app), "PLAYING");

    app.fake.forget_requests();
    act(&app, HotkeyAction::VolumeUp).await;
    act(&app, HotkeyAction::VolumeDown).await;
    act(&app, HotkeyAction::ToggleMute).await;
    let sent = app.fake.commands();
    assert!(!sent.is_empty() && sent.iter().all(|r| r.room == WORKSHOP), "{sent:?}");
    assert_eq!(
        app.invoke("get_system", json!({})).unwrap()["groups"].as_array().map(|groups| {
            groups.iter().filter(|g| g["muted"] == true && g["coordinator"] == room).count()
        }),
        Some(1)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_fails_says_so_in_the_flyout() {
    let app = start().await;
    app.fake.break_all(&Fault::UpnpOff).await;
    let failures = app.events("action-failed");
    wtfsonos_app::actions::start(app.handle(), HotkeyAction::PlayPause);
    let report = failures.next(|_| true);
    assert_eq!(report["kind"], "upnpDisabled");
    assert!(report["nextStep"].as_str().unwrap().contains("turn on UPnP"));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_taken_hotkey_does_not_stop_the_others_at_start() {
    let app = start().await;
    let hotkey = |keys: &str, action| Hotkey { keys: keys.to_owned(), action };
    let saved = vec![
        hotkey("Ctrl+1", HotkeyAction::Next),
        hotkey("Ctrl+2", HotkeyAction::Previous),
        hotkey("Ctrl+3", HotkeyAction::PlayPause),
    ];
    app.store
        .update::<Settings>(|settings| {
            settings.hotkeys.clone_from(&saved);
            settings.start_at_sign_in = true;
            settings.media_keys = true;
            Ok(())
        })
        .unwrap();
    app.desktop.taken.lock().unwrap().push("Ctrl+2".to_owned());
    app::restore_windows_settings(app.handle()).await;

    let calls = app.desktop.take_calls();
    assert_eq!(calls, ["hotkeys 1", "hotkeys 2", "media keys true"]);
    let settings = app.store.read::<Settings>().unwrap();
    assert_eq!(settings.hotkeys, saved, "the taken one stays, for when it is free again");
    assert!(!settings.start_at_sign_in, "switched off in Task Manager");
    let found = app.invoke("get_diagnostics", json!({})).unwrap();
    let checks = found["checks"].as_array().unwrap();
    let hotkeys = checks.iter().find(|c| c["name"] == "Hotkeys").unwrap();
    assert_eq!(hotkeys["detail"], "Used by another program: Ctrl+2");
}

async fn fetch_art(app: &TestApp, method: Method, id: &str) -> (StatusCode, Option<String>) {
    let encoded: String = id.bytes().map(|b| format!("%{b:02X}")).collect();
    let request = Request::builder().method(method).uri(format!("http://art.localhost/{encoded}"));
    let answer = art::answer(app.handle(), &request.body(Vec::new()).unwrap()).await;
    let kind = answer.headers().get("content-type").map(|v| v.to_str().unwrap().to_owned());
    assert_eq!(answer.body().is_empty(), kind.is_none());
    (answer.status(), kind)
}

#[tokio::test(flavor = "multi_thread")]
async fn art_comes_from_known_speakers_and_nowhere_else() {
    let app = start().await;
    let known = "/getaa?s=1&u=x-file-cifs%3a%2f%2fnas%2fa.flac";
    let (status, kind) = fetch_art(&app, Method::GET, known).await;
    assert_eq!(status, StatusCode::OK);
    assert!(kind.unwrap().starts_with("image/"));

    let refused = (StatusCode::NOT_FOUND, None);
    for other in [
        "http://192.0.2.9:1400/getaa?s=1&u=a",
        "https://example.com/cover.jpg",
        "/xml/device_description.xml",
        "/status/batterystatus",
        "",
    ] {
        assert_eq!(fetch_art(&app, Method::GET, other).await, refused, "{other}");
    }
    let (status, _) = fetch_art(&app, Method::POST, known).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_coming_back_start_at_sign_in_is_set_again() {
    let app = start().await;
    app.store
        .update::<Settings>(|settings| {
            (settings.start_at_sign_in, settings.came_back) = (true, true);
            Ok(())
        })
        .unwrap();
    app::restore_windows_settings(app.handle()).await;

    assert!(app.desktop.take_calls().contains(&"sign-in true".to_owned()));
    assert!(app.store.read::<Settings>().unwrap().start_at_sign_in);
    // The screen clears it, and then Windows is right again.
    let settings = app.change("cameBack", json!(false)).unwrap();
    assert_eq!(settings["cameBack"], false);
    app::restore_windows_settings(app.handle()).await;
    assert!(!app.store.read::<Settings>().unwrap().start_at_sign_in);
}
