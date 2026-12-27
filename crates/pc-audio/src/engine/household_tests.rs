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
use wtfsonos_fake::{FakeHousehold, rooms::*};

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

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs lanes core-control and core-library: remove this line when they are merged"]
async fn a_room_plays_the_pc_and_then_its_queue_again() {
    let fake = FakeHousehold::start().await;
    fake.state().group(&[WORKSHOP, GREENHOUSE]);
    let (_folder, store) = store();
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
    let room = RoomId(fake.room(GREENHOUSE));
    controller.set_repeat(room.clone(), RepeatMode::All).await.unwrap();
    let before = fake.state().primary(WORKSHOP).transport.clone();
    fake.forget_requests();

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

    // The room is grouped, so the leader of its group plays for both.
    let route = PcAudioRoute { output: SPARE.into(), room: room.clone(), rename_output: true };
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
    drop(sound);
    running.await.unwrap();
}
