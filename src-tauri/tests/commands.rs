//! Commands as the interface sends them: through Tauri's IPC, with camelCase arguments.

#![allow(clippy::unwrap_used)]

mod support;

use serde_json::{Value, json};
use support::{invoke_from, start};
use wtfsonos_core::types::Settings;
use wtfsonos_fake::{Fault, rooms::*};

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

#[tokio::test(flavor = "multi_thread")]
async fn a_setting_reaches_windows_before_it_is_saved() {
    let app = start().await;
    app.change("startAtSignIn", json!(true)).unwrap();
    app.change("mediaKeys", json!(true)).unwrap();
    let keys = json!([{ "action": "next", "keys": "Ctrl+Alt+Right" }]);
    app.change("hotkeys", keys.clone()).unwrap();
    app.change("theme", json!("dark")).unwrap();
    assert_eq!(app.desktop.take_calls(), ["sign-in true", "media keys true", "hotkeys 1"]);

    app.desktop.taken.lock().unwrap().push("Ctrl+K".to_owned());
    let error = app.change("hotkeys", json!([{ "action": "next", "keys": "Ctrl+K" }])).unwrap_err();
    assert_eq!(error["message"], "Another program already uses Ctrl+K.");
    assert_eq!(app.invoke("get_settings", json!({})).unwrap()["hotkeys"], keys);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setting_that_cannot_be_saved_is_undone_in_windows() {
    let app = start().await;
    app.change("volumeStep", json!(3)).unwrap();
    // The file cannot be replaced while a folder has the name of the temporary one.
    std::fs::create_dir(app.store.folder().join("settings.json.new")).unwrap();
    let error = app.change("startAtSignIn", json!(true)).unwrap_err();
    assert_eq!(error["kind"], "storage");
    assert_eq!(app.desktop.take_calls(), ["sign-in true", "sign-in false"]);
    assert!(!app.store.read::<Settings>().unwrap().start_at_sign_in);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_window_may_only_do_its_own_work() {
    let app = start().await;
    let room = app.fake.room(WORKSHOP);
    let bond = json!({ "left": room, "right": app.fake.room(BOATHOUSE) });
    for (command, args) in [
        ("create_stereo_pair", bond),
        ("change_setting", json!({ "change": { "setting": "mediaKeys", "value": true } })),
        ("quit_app", json!({})),
        ("list_mcp_clients", json!({})),
    ] {
        let refused = invoke_from(&app.mini, command, args).unwrap_err();
        assert!(refused.as_str().unwrap().contains("not allowed"), "{command}: {refused}");
    }
    assert_eq!(app.desktop.take_calls(), [""; 0]);
    assert_eq!(app.fake.commands(), []);

    let volume = json!({ "room": room, "level": 7 });
    assert_eq!(invoke_from(&app.mini, "set_room_volume", volume), Ok(json!(7)));
    // No window may use Tauri's own commands for windows, files or paths.
    for command in ["plugin:window|create", "plugin:webview|create_webview_window"] {
        assert!(app.invoke(command, json!({})).is_err(), "{command}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_sound_answers_the_interface() {
    let app = start().await;
    let events = app.events("settings-changed");
    assert_eq!(app.invoke("list_audio_outputs", json!({})).unwrap()[1]["id"], "fake-2");
    let room = app.fake.room(WORKSHOP);
    let route =
        json!({ "output": "fake-2", "room": room, "renameOutput": false, "onlyThisRoom": true });
    let status = app.invoke("set_pc_audio_route", json!({ "route": route })).unwrap();
    assert_eq!(status, json!({ "route": route, "state": { "kind": "waiting" } }));
    events.next(|_| true);
    let status =
        app.invoke("send_pc_sound", json!({ "room": room, "onlyThisRoom": true })).unwrap();
    assert_eq!(status["state"], json!({ "kind": "streaming", "room": room }));
    let status = app.invoke("stop_pc_sound", json!({})).unwrap();
    assert_eq!(app.invoke("get_pc_audio", json!({})).unwrap(), status);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_our_own_pages_open_in_the_browser() {
    let app = start().await;
    for page in [
        "connectionSecurityHelp",
        "sonosWebApp",
        "projectPage",
        "reportProblem",
        "claudeConnectors",
    ] {
        assert_eq!(app.invoke("open_external_page", json!({ "page": page })), Ok(Value::Null));
    }
    let opened = app.desktop.take_calls();
    assert!(opened.iter().all(|call| call.starts_with("open https://")), "{opened:?}");
    assert!(app.invoke("open_external_page", json!({ "page": "https://example.com" })).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_report_can_be_shared() {
    let app = start().await;
    app.fake.break_room(GREENHOUSE, Fault::Offline).await;
    let found = app.invoke("get_diagnostics", json!({})).unwrap();
    let check = |name: &str| {
        let checks = found["checks"].as_array().unwrap();
        checks.iter().find(|c| c["name"] == name).unwrap().clone()
    };
    assert_eq!(check("Speakers found")["detail"], "6 rooms");
    assert_eq!(check("Every room answers")["passed"], false);
    assert_eq!(check("Every room answers")["detail"], "No answer from Greenhouse");
    assert_eq!(check("Saved data")["passed"], true);

    let report = found["report"].as_str().unwrap();
    assert!(report.contains("No answer from 1 room"), "{report}");
    let state = app.fake.state();
    for player in &state.players {
        for private in [&player.name, &player.id, &player.address.to_string()] {
            assert!(!report.contains(private.as_str()), "{private} in {report}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_settings_can_be_repaired_and_the_rooms_stay_visible() {
    let app = start().await;
    app.change("volumeStep", json!(7)).unwrap();
    std::fs::write(app.store.folder().join("settings.json"), "{\"version\":1,").unwrap();
    assert_eq!(app.invoke("get_settings", json!({})).unwrap_err()["kind"], "storage");
    assert_eq!(app.invoke("get_system", json!({})).unwrap()["rooms"].as_array().unwrap().len(), 6);
    let found = app.invoke("get_diagnostics", json!({})).unwrap();
    assert_eq!(found["repairable"], true);

    app.invoke("repair_saved_data", json!({})).unwrap();
    assert_eq!(app.invoke("get_settings", json!({})).unwrap()["volumeStep"], 2);
    assert!(app.store.folder().join("settings.json.damaged").exists());
    assert_eq!(app.invoke("get_diagnostics", json!({})).unwrap()["repairable"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn switched_off_upnp_is_a_check_of_its_own() {
    let app = start().await;
    app.fake.break_all(&Fault::UpnpOff).await;
    let found = app.invoke("get_diagnostics", json!({})).unwrap();
    let upnp = &found["checks"][1];
    assert_eq!((&upnp["name"], &upnp["passed"]), (&json!("UPnP"), &json!(false)));
}
