//! Time is simulated: `sleep` returns at once and moves the clock.

use std::{
    net::IpAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use async_trait::async_trait;
use tokio::{task::JoinHandle, time::sleep};
use wtfsonos_core::types::PlaybackState;

use super::*;
use crate::{
    LocalPcAudio, PcAudio, ThisPc,
    testing::{CLIP, FakeDevices, FakeRoom, MUSIC, OUR_OLD_STREAM, SPARE, SPEAKERS, store, taken},
};

const TV: &str = "x-sonos-htastream:boathouse:spdif";

/// Hands out addresses. No sound is moved.
#[derive(Clone, Default)]
struct FakeStreams(Arc<StreamState>);

#[derive(Default)]
struct StreamState {
    /// The speaker cannot connect to this PC.
    blocked: AtomicBool,
    opened: Mutex<u32>,
    open: Mutex<u32>,
    follows: Mutex<Option<OutputId>>,
}

struct FakeStream {
    url: String,
    streams: FakeStreams,
}

#[async_trait]
impl Streams for FakeStreams {
    async fn open(&self, output: &OutputId, speaker: IpAddr) -> Result<Box<dyn Stream>> {
        assert!(speaker.is_loopback());
        *self.0.opened.lock().unwrap() += 1;
        *self.0.open.lock().unwrap() += 1;
        *self.0.follows.lock().unwrap() = Some(output.clone());
        let url = format!("http://127.0.0.1:1/wtfsonos/pc-sound/{}.wav", self.opened());
        Ok(Box::new(FakeStream { url, streams: self.clone() }))
    }
}

impl FakeStreams {
    fn opened(&self) -> u32 {
        *self.0.opened.lock().unwrap()
    }
    fn open_now(&self) -> u32 {
        *self.0.open.lock().unwrap()
    }
}

impl Stream for FakeStream {
    fn url(&self) -> &str {
        &self.url
    }
    fn fetched(&self) -> bool {
        !self.streams.0.blocked.load(Ordering::Relaxed)
    }
    fn follow(&self, output: &OutputId) {
        *self.streams.0.follows.lock().unwrap() = Some(output.clone());
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        *self.streams.0.open.lock().unwrap() -= 1;
    }
}

struct Pc {
    devices: FakeDevices,
    room: FakeRoom,
    streams: FakeStreams,
    store: Store,
    sound: ThisPc,
    engine: JoinHandle<()>,
    _folder: tempfile::TempDir,
}

/// The app starts, with the spare output tied to a room that plays music.
async fn routed() -> Pc {
    let (folder, store) = store();
    let room = FakeRoom::playing(MUSIC);
    let route = PcAudioRoute {
        output: SPARE.into(),
        room: room.id(),
        rename_output: false,
        only_this_room: false,
    };
    set_saved_route(&store, Some(route));
    run(folder, store, room).await
}

async fn without_route() -> Pc {
    let (folder, store) = store();
    run(folder, store, FakeRoom::playing(MUSIC)).await
}

fn set_saved_route(store: &Store, route: Option<PcAudioRoute>) {
    store
        .update::<Settings>(|s| {
            s.pc_audio_route = route;
            Ok(())
        })
        .unwrap();
}

async fn run(folder: tempfile::TempDir, store: Store, room: FakeRoom) -> Pc {
    let (devices, streams) = (FakeDevices::default(), FakeStreams::default());
    start(folder, store, room, devices, streams).await
}

async fn start(
    folder: tempfile::TempDir,
    store: Store,
    room: FakeRoom,
    devices: FakeDevices,
    streams: FakeStreams,
) -> Pc {
    let shared: Arc<dyn Devices> = Arc::new(devices.clone());
    let engine = Engine::new(
        Speaker(room.commands()),
        shared.clone(),
        Arc::new(streams.clone()),
        store.clone(),
    )
    .unwrap();
    let (sound, commands) = ThisPc::new(&engine, shared);
    let engine = tokio::spawn(engine.run(commands));
    // Half a second off the engine's ticks, so that the order is always the same.
    sleep(Duration::from_millis(500)).await;
    Pc { devices, room, streams, store, sound, engine, _folder: folder }
}

impl Pc {
    fn state(&self) -> PcAudioState {
        self.sound.changes().borrow().state.clone()
    }
    fn saved(&self) -> PcAudioRestore {
        self.store.read().unwrap()
    }
    /// What the one room that was taken goes back to.
    fn saved_uri(&self) -> Option<String> {
        let rooms = self.saved().rooms;
        assert!(rooms.len() < 2, "{rooms:?}");
        rooms.into_iter().next().map(|taken| taken.before.uri)
    }
    fn is_streaming(&self) -> bool {
        self.state() == PcAudioState::Streaming { room: self.room.id() }
    }
    fn is_failed(&self) -> bool {
        matches!(self.state(), PcAudioState::Failed { .. })
    }
    /// A person starts something in the room, with any app.
    fn person_plays(&self, uri: &str) {
        self.room.change(|r| {
            uri.clone_into(&mut r.uri);
            r.state = PlaybackState::Playing;
        });
    }
    /// The speaker gives up the stream, or a person pauses it.
    fn room_stops(&self) {
        self.room.change(|r| r.state = PlaybackState::Stopped);
    }
    /// The clock jumps, and nothing runs meanwhile.
    async fn pc_sleeps(&self, time: Duration) {
        tokio::time::advance(time).await;
        sleep(Duration::from_millis(1_500)).await;
    }
}

async fn seconds(seconds: u64) {
    sleep(Duration::from_secs(seconds)).await;
}

#[tokio::test(start_paused = true)]
async fn an_unused_output_leaves_the_room_alone() {
    let pc = routed().await;
    seconds(300).await;
    assert_eq!(pc.state(), PcAudioState::Waiting);
    assert!(pc.room.log().is_empty());
}

#[tokio::test(start_paused = true)]
async fn selecting_the_output_starts_and_leaving_it_releases_after_a_minute() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(3).await;
    assert!(pc.is_streaming());
    assert!(pc.room.uri().contains("/wtfsonos/pc-sound/"));
    assert_eq!(pc.saved_uri().unwrap(), MUSIC);

    seconds(600).await;
    assert!(pc.is_streaming(), "a selected output that is silent keeps the room");
    assert_eq!(pc.streams.opened(), 1);

    pc.room.change(|r| r.volume = 11);
    pc.devices.select(SPEAKERS);
    seconds(30).await;
    let PcAudioState::Releasing { seconds: left, .. } = pc.state() else { panic!() };
    assert!((28..=31).contains(&left), "{left}");
    assert_eq!(pc.room.log(), ["play"]);
    seconds(29).await;
    assert_eq!(pc.room.log(), ["play"], "not before the minute is over");
    seconds(3).await;
    assert_eq!(pc.room.log(), ["play", "restore"]);
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Playing));
    assert_eq!(pc.room.volume(), 11, "the volume set meanwhile stays");
    assert_eq!(pc.state(), PcAudioState::Waiting);
    assert_eq!((pc.saved_uri(), pc.streams.open_now()), (None, 0));
}

#[tokio::test(start_paused = true)]
async fn sound_on_the_output_is_enough_and_a_short_pause_keeps_the_room() {
    let pc = routed().await;
    pc.devices.play_on(Some(SPARE));
    seconds(3).await;
    assert!(pc.is_streaming());
    for _ in 0..5 {
        pc.devices.play_on(None);
        seconds(50).await;
        assert!(matches!(pc.state(), PcAudioState::Releasing { .. }));
        pc.devices.play_on(Some(SPARE));
        seconds(5).await;
        assert!(pc.is_streaming());
    }
    assert_eq!(pc.room.log(), ["play"]);
}

#[tokio::test(start_paused = true)]
async fn a_person_who_starts_something_else_keeps_the_room() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    pc.devices.play_on(Some(SPARE));
    seconds(30).await;
    pc.person_plays(TV);
    seconds(600).await;
    assert_eq!(pc.room.log(), ["play"], "neither taken back nor restored");
    assert_eq!(pc.room.uri(), TV);
    assert_eq!(pc.state(), PcAudioState::Waiting);
    assert_eq!((pc.saved_uri(), pc.streams.open_now()), (None, 0));

    // Choosing the output again is a new wish.
    pc.devices.select(SPEAKERS);
    seconds(2).await;
    pc.devices.select(SPARE);
    seconds(2).await;
    assert!(pc.is_streaming());
    assert_eq!(pc.saved_uri().unwrap(), TV);
}

#[tokio::test(start_paused = true)]
async fn a_person_who_starts_something_during_the_last_minute_keeps_it() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(11).await;
    pc.devices.select(SPEAKERS);
    seconds(59).await;
    pc.person_plays(TV);
    seconds(10).await;
    assert_eq!((pc.room.uri().as_str(), pc.room.log().len()), (TV, 1));
}

#[tokio::test(start_paused = true)]
async fn a_dropped_stream_starts_again_only_while_the_pc_makes_sound() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(60).await;
    pc.room_stops();
    seconds(120).await;
    assert_eq!(pc.streams.opened(), 1);
    pc.devices.play_on(Some(SPARE));
    seconds(2).await;
    assert_eq!((pc.streams.opened(), pc.streams.open_now()), (2, 1));
    assert_eq!(pc.room.state(), PlaybackState::Playing);
    assert_eq!(pc.saved_uri().unwrap(), MUSIC, "our own stream is never saved");
}

#[tokio::test(start_paused = true)]
async fn a_restart_that_has_to_wait_does_not_take_the_room_from_a_person() {
    for person in [false, true] {
        let pc = routed().await;
        pc.devices.play_on(Some(SPARE));
        seconds(60).await;
        pc.room_stops();
        pc.room.change(|r| r.play_error = Some(Error::Unreachable));
        seconds(12).await;
        assert!(pc.is_failed());
        pc.room.change(|r| r.play_error = None);
        if person {
            pc.person_plays(TV);
        }
        seconds(30).await;
        assert_eq!(pc.room.uri() == TV, person);
        assert_eq!(pc.is_streaming(), !person);
        assert_eq!(pc.saved_uri(), (!person).then(|| MUSIC.to_owned()));
    }
}

#[tokio::test(start_paused = true)]
async fn a_room_stopped_twice_stays_silent() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    pc.devices.play_on(Some(SPARE));
    seconds(60).await;
    pc.room_stops();
    seconds(12).await;
    assert_eq!(pc.streams.opened(), 2);
    pc.room_stops();
    seconds(300).await;
    assert_eq!(pc.streams.opened(), 2);
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Paused));
    assert_eq!(pc.state(), PcAudioState::Waiting);
}

#[tokio::test(start_paused = true)]
async fn streaming_goes_on_after_the_pc_slept() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(60).await;
    pc.room.change(|r| r.offline = true);
    pc.room_stops();
    pc.pc_sleeps(Duration::from_secs(8 * 3600)).await;
    seconds(5).await;
    assert_eq!(pc.streams.opened(), 1, "the network is not back yet");
    pc.room.change(|r| r.offline = false);
    seconds(3).await;
    assert!(pc.is_streaming());
    assert_eq!((pc.streams.opened(), pc.streams.open_now()), (2, 1));
    assert_eq!(pc.saved_uri().unwrap(), MUSIC);
}

#[tokio::test(start_paused = true)]
async fn a_room_used_by_a_person_while_the_pc_slept_is_left_alone() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(60).await;
    pc.person_plays(TV);
    pc.pc_sleeps(Duration::from_secs(3600)).await;
    seconds(60).await;
    assert_eq!((pc.room.uri().as_str(), pc.streams.opened()), (TV, 1));
}

#[tokio::test(start_paused = true)]
async fn waking_up_unused_puts_the_source_back_without_music() {
    let pc = routed().await;
    pc.devices.play_on(Some(SPARE));
    seconds(60).await;
    pc.devices.play_on(None);
    pc.pc_sleeps(Duration::from_secs(8 * 3600)).await;
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Paused));
    assert_eq!(pc.state(), PcAudioState::Waiting);
}

#[tokio::test(start_paused = true)]
async fn a_speaker_that_is_off_is_tried_again() {
    let pc = routed().await;
    pc.room.change(|r| r.offline = true);
    pc.devices.select(SPARE);
    seconds(5).await;
    assert!(pc.is_failed());
    pc.room.change(|r| r.offline = false);
    seconds(20).await;
    assert!(pc.is_streaming());
}

#[tokio::test(start_paused = true)]
async fn a_speaker_that_cannot_reach_this_pc_gets_its_music_back_and_is_not_disturbed_again() {
    let pc = routed().await;
    pc.streams.0.blocked.store(true, Ordering::Relaxed);
    pc.devices.select(SPARE);
    seconds(5).await;
    assert_eq!(pc.state(), PcAudioState::Starting { room: pc.room.id() });
    pc.room_stops();
    seconds(300).await;
    let PcAudioState::Failed { message } = pc.state() else { panic!("{:?}", pc.state()) };
    assert!(message.contains("Firewall"));
    assert_eq!(pc.room.log(), ["play", "restore"]);
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Playing));
}

#[tokio::test(start_paused = true)]
async fn a_speaker_that_refuses_the_sound_is_asked_once() {
    let pc = routed().await;
    pc.room.change(|r| r.play_error = Some(Error::UnsupportedFormat));
    pc.devices.select(SPARE);
    seconds(300).await;
    assert!(pc.is_failed());
    assert_eq!(pc.streams.opened(), 1);
    assert_eq!((pc.room.uri().as_str(), pc.saved_uri()), (MUSIC, None));
}

#[tokio::test(start_paused = true)]
async fn a_speaker_that_was_off_at_release_gets_its_source_back_later() {
    let pc = routed().await;
    pc.devices.play_on(Some(SPARE));
    seconds(30).await;
    pc.devices.play_on(None);
    pc.room.change(|r| r.offline = true);
    seconds(120).await;
    assert!(pc.saved_uri().is_some());
    pc.room.change(|r| r.offline = false);
    seconds(20).await;
    assert_eq!((pc.room.uri().as_str(), pc.saved_uri()), (MUSIC, None));
}

#[tokio::test(start_paused = true)]
async fn a_grouped_room_plays_through_the_leader_of_its_group() {
    let pc = routed().await;
    pc.room.change(|r| r.leader = Some("workshop".into()));
    pc.devices.select(SPARE);
    seconds(3).await;
    assert!(pc.is_streaming());
    assert_eq!(pc.room.played_in(), ["workshop".into()]);
    assert_eq!(pc.saved().rooms[0].before.room, "workshop".into());
}

#[tokio::test(start_paused = true)]
async fn a_crash_is_cleaned_up_at_the_next_start() {
    let (folder, store) = store();
    let room = FakeRoom::playing(MUSIC);
    let before = Speaker(room.commands()).now(&room.id()).await.unwrap();
    restore::forget(&store, |saved| saved.rooms = vec![taken(before)]).unwrap();
    room.change(|r| r.uri = OUR_OLD_STREAM.to_owned());
    let pc = run(folder, store, room).await;
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Paused));
    assert_eq!((pc.state(), pc.saved_uri()), (PcAudioState::Off, None));
}

#[tokio::test(start_paused = true)]
async fn after_a_crash_a_used_output_streams_on_and_the_first_source_is_kept() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(5).await;
    pc.engine.abort();
    let Pc { devices, room, streams, store, _folder, .. } = pc;
    let pc = start(_folder, store, room, devices, streams).await;
    seconds(3).await;
    assert!(pc.is_streaming());
    assert_eq!(pc.room.log(), ["play", "play"]);
    assert_eq!(pc.saved_uri().unwrap(), MUSIC);
}

#[tokio::test(start_paused = true)]
async fn closing_the_app_releases_the_room() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(5).await;
    drop(pc.sound);
    pc.engine.await.unwrap();
    assert_eq!((pc.room.uri().as_str(), pc.streams.open_now()), (MUSIC, 0));
}

#[tokio::test(start_paused = true)]
async fn sending_now_follows_the_default_output_until_it_is_stopped() {
    let pc = without_route().await;
    let status = pc.sound.send_now(pc.room.id(), false).await.unwrap();
    assert_eq!(status.state, PcAudioState::Starting { room: pc.room.id() });
    seconds(600).await;
    assert!(pc.is_streaming(), "it needs neither a route nor sound");
    pc.devices.select(SPARE);
    seconds(2).await;
    assert_eq!(*pc.streams.0.follows.lock().unwrap(), Some(SPARE.into()));
    assert_eq!(pc.streams.opened(), 1, "without a break for the speaker");

    let status = pc.sound.stop().await.unwrap();
    assert_eq!(status.state, PcAudioState::Off);
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Playing));
}

#[tokio::test(start_paused = true)]
async fn sending_now_reports_a_failure_to_the_caller() {
    let pc = without_route().await;
    pc.room.change(|r| r.offline = true);
    assert_eq!(pc.sound.send_now(pc.room.id(), false).await, Err(Error::Unreachable));
    pc.room.change(|r| r.offline = false);
    seconds(60).await;
    assert_eq!((pc.state(), pc.streams.opened()), (PcAudioState::Off, 0));
}

#[tokio::test(start_paused = true)]
async fn sending_now_ends_when_a_person_takes_the_room() {
    let pc = without_route().await;
    pc.sound.send_now(pc.room.id(), false).await.unwrap();
    seconds(30).await;
    pc.person_plays(TV);
    seconds(30).await;
    assert_eq!((pc.state(), pc.room.uri().as_str()), (PcAudioState::Off, TV));
}

#[tokio::test(start_paused = true)]
async fn stop_lasts_until_the_output_is_chosen_again() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(5).await;
    assert_eq!(pc.sound.stop().await.unwrap().state, PcAudioState::Waiting);
    seconds(300).await;
    assert_eq!(pc.room.log(), ["play", "restore"]);
    pc.devices.select(SPEAKERS);
    seconds(2).await;
    pc.devices.select(SPARE);
    seconds(2).await;
    assert!(pc.is_streaming());
}

#[tokio::test(start_paused = true)]
async fn a_route_is_saved_renames_the_output_and_can_be_undone() {
    let pc = without_route().await;
    let route = PcAudioRoute {
        output: SPARE.into(),
        room: pc.room.id(),
        rename_output: true,
        only_this_room: false,
    };
    let status = pc.sound.set_route(Some(route.clone())).await.unwrap();
    assert_eq!((status.route, status.state), (Some(route.clone()), PcAudioState::Waiting));
    assert_eq!(pc.devices.name_of(SPARE), "Boathouse");
    assert_eq!(pc.store.read::<Settings>().unwrap().pc_audio_route, Some(route.clone()));

    pc.devices.select(SPARE);
    seconds(3).await;
    assert!(pc.is_streaming());
    // Only the name changes, so the music goes on.
    let unnamed = PcAudioRoute { rename_output: false, ..route };
    pc.sound.set_route(Some(unnamed)).await.unwrap();
    assert_eq!(pc.devices.name_of(SPARE), "Digital Output");
    assert_eq!(pc.streams.open_now(), 1);

    assert_eq!(pc.sound.set_route(None).await.unwrap(), PcAudioStatus::default());
    assert_eq!((pc.room.uri().as_str(), pc.streams.open_now()), (MUSIC, 0));
    assert_eq!(pc.store.read::<Settings>().unwrap().pc_audio_route, None);
    assert_eq!(pc.saved(), PcAudioRestore::default());
}

/// Seen on a real PC: the sound driver does it whenever the default output changes.
#[tokio::test(start_paused = true)]
async fn a_name_that_a_driver_takes_away_comes_back_and_a_persons_own_stays() {
    let pc = without_route().await;
    let route = PcAudioRoute {
        output: SPARE.into(),
        room: pc.room.id(),
        rename_output: true,
        only_this_room: false,
    };
    pc.sound.set_route(Some(route)).await.unwrap();
    for _ in 0..2 {
        pc.devices.set_name(&SPARE.into(), "Digital Output").unwrap();
        seconds(7).await;
        assert_eq!(pc.devices.name_of(SPARE), "Boathouse");
    }
    pc.devices.set_name(&SPARE.into(), "My speaker").unwrap();
    seconds(20).await;
    assert_eq!(pc.devices.name_of(SPARE), "My speaker");
    pc.sound.set_route(None).await.unwrap();
    assert_eq!(pc.devices.name_of(SPARE), "Digital Output");
}

/// After an uninstall that kept the settings: it gave the output its own name back.
#[tokio::test(start_paused = true)]
async fn an_output_that_lost_the_name_of_its_room_gets_it_again() {
    let route = PcAudioRoute {
        output: SPARE.into(),
        room: FakeRoom::playing(MUSIC).id(),
        rename_output: true,
        only_this_room: false,
    };
    let (folder, store) = store();
    set_saved_route(&store, Some(route.clone()));
    let pc = run(folder, store, FakeRoom::playing(MUSIC)).await;
    seconds(2).await;
    assert_eq!(pc.devices.name_of(SPARE), "Boathouse");
    let renamed = pc.saved().renamed_output.unwrap();
    assert_eq!(renamed.original_name, "Digital Output", "saved, so that it can be undone");
    pc.sound.set_route(None).await.unwrap();
    assert_eq!(pc.devices.name_of(SPARE), "Digital Output");

    // The room cannot be asked for its name yet.
    let (folder, store) = self::store();
    set_saved_route(&store, Some(route.clone()));
    let room = FakeRoom::playing(MUSIC);
    room.change(|r| r.offline = true);
    let pc = run(folder, store, room).await;
    seconds(2).await;
    assert_eq!(pc.devices.name_of(SPARE), "Digital Output");
    pc.room.change(|r| r.offline = false);
    seconds(310).await;
    assert_eq!(pc.devices.name_of(SPARE), "Boathouse");

    // Nobody asked for a name.
    let (folder, store) = self::store();
    set_saved_route(&store, Some(PcAudioRoute { rename_output: false, ..route }));
    let pc = run(folder, store, FakeRoom::playing(MUSIC)).await;
    seconds(400).await;
    assert_eq!(pc.devices.name_of(SPARE), "Digital Output");
}

#[tokio::test(start_paused = true)]
async fn a_route_that_cannot_work_is_refused_and_changes_nothing() {
    let pc = without_route().await;
    let route = PcAudioRoute {
        output: SPARE.into(),
        room: pc.room.id(),
        rename_output: true,
        only_this_room: false,
    };
    let elsewhere = PcAudioRoute { room: "nowhere".into(), ..route.clone() };
    assert_eq!(pc.sound.set_route(Some(elsewhere)).await, Err(Error::RoomNotFound));
    let missing = PcAudioRoute { output: "missing".into(), ..route.clone() };
    assert!(pc.sound.set_route(Some(missing)).await.is_err());
    pc.devices.change(|d| d.refuse_changes = true);
    assert!(pc.sound.set_route(Some(route)).await.is_err());
    assert_eq!(pc.store.read::<Settings>().unwrap(), Settings::default());
    assert_eq!(pc.sound.status().await.unwrap(), PcAudioStatus::default());
}

#[tokio::test(start_paused = true)]
async fn an_announcement_in_the_room_does_not_end_the_session() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    seconds(5).await;
    let ours = pc.room.uri();
    // Longer than the time between two checks. The announcement then puts our stream back.
    pc.person_plays(CLIP);
    seconds(25).await;
    assert_eq!(pc.streams.open_now(), 1, "the stream it goes back to is still there");
    pc.person_plays(&ours);
    seconds(60).await;
    assert!(pc.is_streaming());
    assert_eq!((pc.streams.opened(), pc.room.log()), (1, vec!["play".to_owned()]));
    pc.sound.stop().await.unwrap();
    assert_eq!((pc.room.uri().as_str(), pc.saved_uri()), (MUSIC, None));
}

#[tokio::test(start_paused = true)]
async fn an_announcement_is_never_what_the_room_goes_back_to() {
    let pc = routed().await;
    pc.person_plays(CLIP);
    assert_eq!(pc.sound.send_now(pc.room.id(), false).await, Err(Error::Announcing));
    pc.devices.select(SPARE);
    seconds(5).await;
    assert_eq!((pc.saved_uri(), pc.room.log().len()), (None, 0));
    pc.person_plays(MUSIC);
    seconds(20).await;
    assert!(pc.is_streaming());
    assert_eq!(pc.saved_uri().unwrap(), MUSIC);

    // Stopped in the middle of another one: the room is given back once that is over.
    let ours = pc.room.uri();
    pc.person_plays(CLIP);
    pc.sound.stop().await.unwrap();
    pc.person_plays(&ours);
    seconds(20).await;
    assert_eq!((pc.room.uri().as_str(), pc.saved_uri()), (MUSIC, None));
}

#[tokio::test(start_paused = true)]
async fn a_source_the_speaker_refuses_leaves_its_queue_and_not_our_address() {
    const AIRPLAY: &str = "x-sonos-vli:boathouse:1";
    let pc = routed().await;
    pc.person_plays(AIRPLAY);
    pc.room.change(|r| r.refused_source = Some(AIRPLAY));
    pc.devices.select(SPARE);
    seconds(5).await;
    assert_eq!(pc.saved_uri().unwrap(), AIRPLAY);
    pc.sound.stop().await.unwrap();
    // An empty source stands for the room's own queue.
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), ("", PlaybackState::Stopped));
    assert_eq!(pc.saved_uri(), None);
}

#[tokio::test(start_paused = true)]
async fn a_room_that_left_the_household_gets_its_source_back_when_it_returns() {
    let pc = routed().await;
    pc.devices.play_on(Some(SPARE));
    seconds(30).await;
    pc.devices.play_on(None);
    pc.room.change(|r| r.gone = true);
    seconds(900).await;
    assert_eq!(pc.saved_uri().unwrap(), MUSIC);
    pc.room.change(|r| r.gone = false);
    seconds(310).await;
    assert_eq!((pc.room.uri().as_str(), pc.room.state()), (MUSIC, PlaybackState::Paused));
    assert_eq!(pc.saved_uri(), None);
}

#[tokio::test(start_paused = true)]
async fn an_old_address_of_ours_that_nobody_saved_is_cleaned_up() {
    let pc = routed().await;
    pc.person_plays(OUR_OLD_STREAM);
    pc.devices.select(SPARE);
    seconds(5).await;
    assert!(pc.is_streaming());
    pc.sound.stop().await.unwrap();
    assert_eq!((pc.room.uri().as_str(), pc.saved_uri()), ("", None));
}

#[tokio::test(start_paused = true)]
async fn sending_that_fails_does_not_silence_the_route() {
    let pc = routed().await;
    pc.devices.select(SPARE);
    pc.devices.play_on(Some(SPARE));
    seconds(5).await;
    pc.room.change(|r| r.play_error = Some(Error::UnsupportedFormat));
    let sent = pc.sound.send_now("elsewhere".into(), false).await;
    assert_eq!(sent, Err(Error::UnsupportedFormat));
    pc.room.change(|r| r.play_error = None);
    seconds(5).await;
    assert!(pc.is_streaming(), "{:?}", pc.state());
}

#[tokio::test(start_paused = true)]
async fn only_the_chosen_room_plays_and_then_joins_its_group_again() {
    let pc = routed().await;
    pc.room.change(|r| r.leader = Some("workshop".into()));
    pc.sound.send_now(pc.room.id(), true).await.unwrap();
    assert_eq!(pc.room.log(), ["leave", "play"]);
    assert_eq!(pc.room.played_in(), [pc.room.id()]);
    seconds(60).await;
    assert!(pc.is_streaming());
    pc.sound.stop().await.unwrap();
    assert_eq!(pc.room.log(), ["leave", "play", "join"]);
    assert_eq!(pc.saved().rooms, []);

    // A speaker that refuses the sound goes back at once.
    pc.room.change(|r| r.play_error = Some(Error::UnsupportedFormat));
    pc.sound.send_now(pc.room.id(), true).await.unwrap_err();
    assert_eq!(pc.room.log()[3..], ["leave", "join"]);
    seconds(5).await;
    assert_eq!((pc.room.log().len(), pc.saved().rooms.len()), (5, 0));
}
