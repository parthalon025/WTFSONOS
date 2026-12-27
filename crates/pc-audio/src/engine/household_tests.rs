//! PC sound with the real control core, against the fake household. Real time, real sound path; only
//! the Windows outputs are pretended.

use std::{
    io::{Read, Write},
    net::TcpStream,
    time::Duration as StdDuration,
};

use tokio::time::{sleep, timeout};
use wtfsonos_core::{
    Caller, Controller, ControllerConfig, SonosController,
    discovery::StaticDiscovery,
    types::{RepeatMode, Source},
};
use wtfsonos_fake::{FakeHousehold, Fault, rooms::*};

use super::*;
use crate::{
    LocalPcAudio, PcAudio, ThisPc,
    speaker::CoreCommands,
    stream::LocalStreams,
    testing::{FakeDevices, SPARE, store},
};

/// Does what a speaker does with an address: asks for it and reads a little.
async fn fetch(url: String) -> Vec<u8> {
    let read = move || {
        let (address, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(StdDuration::from_secs(5))).unwrap();
        write!(stream, "GET /{path} HTTP/1.1\r\n\r\n").unwrap();
        let mut start = vec![0; 20_000];
        stream.read_exact(&mut start).unwrap();
        start
    };
    tokio::task::spawn_blocking(read).await.unwrap()
}

struct Home {
    fake: FakeHousehold,
    controller: Arc<dyn Controller>,
    devices: FakeDevices,
    store: Store,
    sound: ThisPc,
    running: tokio::task::JoinHandle<()>,
    _folder: tempfile::TempDir,
}

/// The fake household with the workshop and the greenhouse grouped, and PC sound running.
async fn home() -> Home {
    let fake = FakeHousehold::start().await;
    fake.state().group(&[WORKSHOP, GREENHOUSE]);
    let (folder, store) = store();
    let controller: Arc<dyn Controller> = Arc::new(
        SonosController::new(ControllerConfig {
            caller: Caller::Person,
            store: store.clone(),
            discovery: Arc::new(StaticDiscovery(fake.addresses())),
            clips: None,
            timeout: Duration::from_secs(2),
        })
        .unwrap(),
    );
    let devices = FakeDevices::default();
    let shared: Arc<dyn Devices> = Arc::new(devices.clone());
    let streams = Arc::new(LocalStreams(shared.clone()));
    let engine = Engine::new(
        Speaker(Arc::new(CoreCommands(controller.clone()))),
        shared.clone(),
        streams,
        store.clone(),
    )
    .unwrap();
    let (sound, commands) = ThisPc::new(&engine, shared);
    let running = tokio::spawn(engine.run(commands));
    Home { fake, controller, devices, store, sound, running, _folder: folder }
}

/// What the group led by a room was told to play.
fn uri(fake: &FakeHousehold, room: &str) -> String {
    fake.state().primary(room).transport.uri.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_leader_of_the_group_does_not_keep_our_address() {
    // Whoever the person chose, and whoever led the group.
    for chosen in [GREENHOUSE, WORKSHOP] {
        let h = home().await;
        let (workshop, chosen) = (RoomId(h.fake.room(WORKSHOP)), RoomId(h.fake.room(chosen)));
        h.sound.send_now(chosen, false).await.unwrap();
        assert!(uri(&h.fake, WORKSHOP).contains("/pc-sound/"));
        h.controller.leave_group(workshop).await.unwrap();
        assert!(uri(&h.fake, GREENHOUSE).contains("/pc-sound/"), "it took the sound along");

        h.sound.stop().await.unwrap();
        let state = h.fake.state();
        for room in [WORKSHOP, GREENHOUSE] {
            let transport = &state.primary(room).transport;
            assert!(!transport.uri.contains("/pc-sound/"), "{room}: {}", transport.uri);
        }
        assert_ne!(state.primary(GREENHOUSE).transport.state, "PLAYING");
        drop(state);
        assert_eq!(h.store.read::<PcAudioRestore>().unwrap().rooms, []);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_is_offline_when_the_sound_moves_on_is_given_back_later() {
    let h = home().await;
    let (greenhouse, boathouse) = (h.fake.room(GREENHOUSE), h.fake.room(BOATHOUSE));
    h.sound.send_now(RoomId(boathouse), false).await.unwrap();
    h.fake.break_room(BOATHOUSE, Fault::Offline).await;
    h.sound.send_now(RoomId(greenhouse), false).await.unwrap();
    let saved = h.store.read::<PcAudioRestore>().unwrap().rooms;
    assert_eq!(saved.len(), 2, "each room keeps what it goes back to: {saved:?}");

    h.fake.heal(BOATHOUSE).await;
    h.sound.stop().await.unwrap();
    assert!(!uri(&h.fake, BOATHOUSE).contains("/pc-sound/"));
    assert_eq!(h.store.read::<PcAudioRestore>().unwrap().rooms, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_can_play_the_pc_alone_and_then_joins_its_group_again() {
    for alone in [GREENHOUSE, WORKSHOP] {
        let h = home().await;
        let room = RoomId(h.fake.room(alone));
        let other = if alone == GREENHOUSE { WORKSHOP } else { GREENHOUSE };
        h.controller.play(room.clone()).await.unwrap();
        h.sound.send_now(room, true).await.unwrap();
        assert_eq!(h.fake.state().grouped_with(alone), [alone]);
        assert!(uri(&h.fake, alone).contains("/pc-sound/"));
        assert_eq!(h.fake.state().primary(other).transport.state, "PLAYING", "the music goes on");
        assert!(!uri(&h.fake, other).contains("/pc-sound/"));

        h.sound.stop().await.unwrap();
        assert_eq!(h.fake.state().grouped_with(alone), [other, alone]);
        assert_eq!(h.fake.state().primary(other).transport.state, "PLAYING");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_plays_the_pc_and_then_its_queue_again() {
    let Home { fake, controller, devices, sound, running, .. } = &home().await;
    let room = RoomId(fake.room(GREENHOUSE));
    controller.set_repeat(room.clone(), RepeatMode::All).await.unwrap();
    let before = fake.state().primary(WORKSHOP).transport.clone();
    fake.forget_requests();

    // The room is grouped, so the leader of its group plays for both.
    let route = PcAudioRoute {
        output: SPARE.into(),
        room: room.clone(),
        rename_output: true,
        only_this_room: false,
    };
    sound.set_route(Some(route)).await.unwrap();
    assert_eq!(devices.name_of(SPARE), GREENHOUSE);
    let mut changes = sound.changes();
    devices.select(SPARE);
    let starting = changes.wait_for(|s| matches!(s.state, PcAudioState::Starting { .. }));
    timeout(Duration::from_secs(5), starting).await.unwrap().unwrap();
    let url = loop {
        let transport = fake.state().primary(WORKSHOP).transport.clone();
        if transport.state == "PLAYING" {
            break transport.uri;
        }
        sleep(Duration::from_millis(20)).await;
    };
    let answer = fetch(url).await;
    assert!(answer.starts_with(b"HTTP/1.1 200") && answer.windows(4).any(|w| w == b"RIFF"));
    let streaming = changes.wait_for(|s| s.state == PcAudioState::Streaming { room: room.clone() });
    timeout(Duration::from_secs(5), streaming).await.unwrap().unwrap();
    assert_eq!(controller.get_playback(room.clone()).await.unwrap().source, Source::PcAudio);

    assert_eq!(sound.stop().await.unwrap().state, PcAudioState::Waiting);
    let after = fake.state().primary(WORKSHOP).transport.clone();
    assert_eq!(
        (after.uri, after.track, after.seconds, after.state == "PLAYING"),
        (before.uri, before.track, before.seconds, false)
    );
    assert_eq!(fake.state().grouped_with(WORKSHOP), [WORKSHOP, GREENHOUSE]);
    assert!(!running.is_finished());
}
