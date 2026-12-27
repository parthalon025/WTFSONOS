//! Transport, play modes, the sleep timer, sources and autoplay.

use wtfsonos_core::{
    Caller, Controller, Error,
    store::{PcAudioRestore, TakenRoom},
    types::*,
};
use wtfsonos_fake::rooms::*;

use crate::{Setup, setup, setup_as};

/// Makes a room play something, as another app would.
fn playing(s: &Setup, room: &str, uri: &str, metadata: &str) {
    let mut state = s.fake.state();
    let transport = &mut state.primary_mut(room).transport;
    (transport.state, transport.uri) = ("PLAYING", uri.to_owned());
    metadata.clone_into(&mut transport.metadata);
}

async fn playback(s: &Setup, room: &str) -> Playback {
    s.controller.get_playback(s.room(room)).await.unwrap()
}

fn titled(title: &str) -> String {
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\"><item id=\"1\" parentID=\"0\"><dc:title>{title}</dc:title></item></DIDL-Lite>"
    )
}

#[tokio::test]
async fn a_queue_shows_its_track_and_allows_its_buttons() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    let playback = playback(&s, GREENHOUSE).await;
    assert_eq!(playback.state, PlaybackState::Paused);
    assert_eq!(playback.source, Source::Queue);
    let track = playback.track.unwrap();
    assert_eq!(track.title, "Track 2");
    assert_eq!(track.artist.as_deref(), Some("The Placeholders"));
    assert_eq!(playback.position_seconds, Some(65));
    assert_eq!(playback.duration_seconds, Some(182));
    assert_eq!(playback.queue_position, Some(2));
    let can = playback.actions;
    assert!(can.play && can.pause && can.next && can.previous && can.seek && can.shuffle);
}

#[tokio::test]
async fn radio_tv_line_in_and_airplay_are_told_apart() {
    let s = setup().await;
    playing(&s, BOATHOUSE, "x-rincon-mp3radio://radio.example.com/a", &titled("Station"));
    let radio = playback(&s, BOATHOUSE).await;
    assert_eq!(radio.source, Source::Radio { name: Some("Station".into()) });
    assert_eq!(radio.track.unwrap().title, "Station");
    assert_eq!((radio.position_seconds, radio.duration_seconds), (None, None));
    assert!(!radio.actions.shuffle && !radio.actions.seek && !radio.actions.next);

    let cinema = s.room(CINEMA);
    playing(&s, CINEMA, &format!("x-sonos-htastream:{cinema}:spdif"), "");
    let tv = playback(&s, CINEMA).await;
    assert_eq!(tv.source, Source::Tv { audio_format: None });
    assert_eq!(tv.track, None);

    let workshop = s.room(WORKSHOP);
    playing(&s, BOATHOUSE, &format!("x-rincon-stream:{workshop}"), "");
    let line_in = playback(&s, BOATHOUSE).await;
    assert_eq!(line_in.source, Source::LineIn { room: workshop, name: Some("Line-In".into()) });

    playing(&s, BOATHOUSE, "x-sonos-vli:RINCON_FAKE:1,airplay:abc", "");
    assert_eq!(playback(&s, BOATHOUSE).await.source, Source::AirPlay);
}

#[tokio::test]
async fn sound_sent_by_this_pc_is_recognised() {
    let s = setup().await;
    let uri = "x-rincon-mp3radio://127.0.0.1:5555/stream.wav";
    playing(&s, BOATHOUSE, uri, &titled("PC"));
    let room = s.room(BOATHOUSE);
    assert!(matches!(playback(&s, BOATHOUSE).await.source, Source::Radio { .. }));
    s.store
        .update::<PcAudioRestore>(|x| {
            let before = PlaybackSnapshot {
                room: room.clone(),
                coordinator: room,
                state: PlaybackState::Stopped,
                uri: String::new(),
                uri_metadata: String::new(),
                track: None,
                track_uri: None,
                position_seconds: None,
                volume: 20,
                muted: false,
            };
            x.rooms = vec![TakenRoom { before, heard_in: vec![], quietly: false }];
            Ok(())
        })
        .unwrap();
    assert_eq!(playback(&s, BOATHOUSE).await.source, Source::PcAudio);
}

#[tokio::test]
async fn transport_commands_go_to_the_coordinator() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    let room = s.room(GREENHOUSE);
    let c = &s.controller;
    c.play(room.clone()).await.unwrap();
    c.pause(room.clone()).await.unwrap();
    c.next_track(room.clone()).await.unwrap();
    c.previous_track(room.clone()).await.unwrap();
    c.seek(room.clone(), 90).await.unwrap();
    c.skip(room.clone(), -15).await.unwrap();
    c.skip(room.clone(), 30).await.unwrap();
    c.stop(room.clone()).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            "Workshop Play Speed=1",
            "Workshop Pause",
            "Workshop Next",
            "Workshop Previous",
            "Workshop Seek Unit=REL_TIME Target=00:01:30",
            "Workshop Seek Unit=TIME_DELTA Target=-00:00:15",
            "Workshop Seek Unit=TIME_DELTA Target=+00:00:30",
            "Workshop Stop",
        ]
    );
    assert_eq!(c.seek(room, 9999).await, Err(Error::InvalidSeek));
}

#[tokio::test]
async fn shuffle_and_repeat_keep_each_other() {
    let s = setup().await;
    let room = s.room(WORKSHOP);
    s.controller.set_shuffle(room.clone(), true).await.unwrap();
    s.controller.set_repeat(room.clone(), RepeatMode::One).await.unwrap();
    s.controller.set_crossfade(room.clone(), true).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            "Workshop SetPlayMode NewPlayMode=SHUFFLE_NOREPEAT",
            "Workshop SetPlayMode NewPlayMode=SHUFFLE_REPEAT_ONE",
            "Workshop SetCrossfadeMode CrossfadeMode=1",
        ]
    );
    let playback = playback(&s, WORKSHOP).await;
    assert!(playback.shuffle && playback.crossfade);
    assert_eq!(playback.repeat, RepeatMode::One);
    s.controller.set_shuffle(room, false).await.unwrap();
    assert_eq!(s.sent(), ["Workshop SetPlayMode NewPlayMode=REPEAT_ONE"]);
}

#[tokio::test]
async fn the_sleep_timer_is_set_and_cancelled() {
    let s = setup().await;
    let room = s.room(WORKSHOP);
    s.controller.set_sleep_timer(room.clone(), Some(90)).await.unwrap();
    assert_eq!(playback(&s, WORKSHOP).await.sleep_timer_seconds, Some(5400));
    s.controller.set_sleep_timer(room.clone(), None).await.unwrap();
    assert_eq!(playback(&s, WORKSHOP).await.sleep_timer_seconds, None);
    assert_eq!(
        s.sent(),
        [
            "Workshop ConfigureSleepTimer NewSleepTimerDuration=01:30:00",
            "Workshop ConfigureSleepTimer NewSleepTimerDuration=",
        ]
    );
    let long = s.controller.set_sleep_timer(room, Some(1440)).await;
    assert!(matches!(long, Err(Error::InvalidInput(_))));
}

#[tokio::test]
async fn sources_are_switched_and_the_queue_comes_back_where_it_was() {
    let s = setup().await;
    let (cinema, workshop) = (s.room(CINEMA), s.room(WORKSHOP));
    s.controller.switch_source(cinema.clone(), SourceChoice::Tv).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            format!(
                "Cinema SetAVTransportURI CurrentURI=x-sonos-htastream:{cinema}:spdif CurrentURIMetaData="
            ),
            "Cinema Play Speed=1".to_owned(),
        ]
    );
    let no_tv = s.controller.switch_source(workshop.clone(), SourceChoice::Tv).await;
    assert!(matches!(no_tv, Err(Error::NotSupported(_))));
    let no_line_in = SourceChoice::LineIn { room: cinema.clone() };
    let refused = s.controller.switch_source(workshop.clone(), no_line_in).await;
    assert!(matches!(refused, Err(Error::NotSupported(_))));
    s.assert_nothing_sent();

    // The queue is at track 2. Leaving it remembers that, with no poll to do so.
    let line_in = SourceChoice::LineIn { room: workshop.clone() };
    s.controller.switch_source(workshop.clone(), line_in).await.unwrap();
    assert_eq!(playback(&s, WORKSHOP).await.state, PlaybackState::Playing);
    s.sent();
    s.controller.switch_source(workshop.clone(), SourceChoice::Queue).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            format!(
                "Workshop SetAVTransportURI CurrentURI=x-rincon-queue:{workshop}#0 CurrentURIMetaData="
            ),
            "Workshop Seek Unit=TRACK_NR Target=2".to_owned(),
            "Workshop Play Speed=1".to_owned(),
        ]
    );
    // An empty queue is chosen without an error.
    s.controller.switch_source(s.room(BOATHOUSE), SourceChoice::Queue).await.unwrap();
}

#[tokio::test]
async fn a_web_address_is_played_and_a_wrong_one_refused() {
    let s = setup().await;
    let room = s.room(BOATHOUSE);
    for bad in ["file:///c:/a.mp3", "http://", "http:///x", "http://a b"] {
        let result = s.controller.play_url(room.clone(), bad.to_owned(), None).await;
        assert!(matches!(result, Err(Error::InvalidInput(_))), "{bad}");
    }
    s.assert_nothing_sent();
    let url = "https://radio.example.com/live".to_owned();
    s.controller.play_url(room, url, Some("A & B".into())).await.unwrap();
    let sent = s.sent();
    assert!(sent[0].contains("CurrentURI=https://radio.example.com/live"), "{sent:?}");
    assert!(sent[0].contains("<dc:title>A &amp; B</dc:title>"), "{sent:?}");
    assert_eq!(sent[1], "Boathouse Play Speed=1");
}

#[tokio::test]
async fn an_assistant_plays_web_addresses_only_when_allowed() {
    let s = setup_as(Caller::Assistant).await;
    let url = "http://radio.example.com/live".to_owned();
    let refused = s.controller.play_url(s.room(BOATHOUSE), url.clone(), None).await;
    assert!(matches!(refused, Err(Error::AssistantNotAllowed(_))));
    s.assert_nothing_sent();
    s.store
        .update::<Settings>(|x| {
            x.assistant.allow_play_url = true;
            Ok(())
        })
        .unwrap();
    s.controller.play_url(s.room(BOATHOUSE), url, None).await.unwrap();
}

#[tokio::test]
async fn autoplay_is_read_and_set() {
    let s = setup().await;
    let (cinema, workshop) = (s.room(CINEMA), s.room(WORKSHOP));
    let wanted =
        Autoplay { room: Some(cinema.clone()), volume: Some(35), include_grouped_rooms: false };
    let tv = AutoplaySource::Tv;
    s.controller.set_autoplay(cinema.clone(), tv, wanted.clone()).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            "Cinema SetAutoplayVolume Volume=35 Source=TV".to_owned(),
            "Cinema SetUseAutoplayVolume UseVolume=1 Source=TV".to_owned(),
            "Cinema SetAutoplayLinkedZones IncludeLinkedZones=0 Source=TV".to_owned(),
            format!("Cinema SetAutoplayRoomUUID RoomUUID={cinema} Source=TV"),
        ]
    );
    assert_eq!(s.controller.get_autoplay(cinema, tv).await.unwrap(), wanted);

    let off = Autoplay { room: None, volume: None, include_grouped_rooms: true };
    let line = AutoplaySource::LineIn;
    s.controller.set_autoplay(workshop.clone(), line, off.clone()).await.unwrap();
    assert_eq!(s.controller.get_autoplay(workshop.clone(), line).await.unwrap(), off);
    let no_tv = s.controller.get_autoplay(workshop, tv).await;
    assert!(matches!(no_tv, Err(Error::NotSupported(_))));
}

#[tokio::test]
async fn line_in_is_named_and_levelled() {
    let s = setup().await;
    let room = s.room(WORKSHOP);
    s.controller.set_line_in(room.clone(), " Turntable ".to_owned(), 7).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            "Workshop SetAudioInputAttributes DesiredName=Turntable DesiredIcon=AudioComponent",
            "Workshop SetLineInLevel DesiredLeftLineInLevel=7 DesiredRightLineInLevel=7",
        ]
    );
    let line_in = s.controller.get_line_in(room.clone()).await.unwrap();
    assert_eq!(line_in, LineIn { name: "Turntable".into(), level: 7, connected: None });
    let loud = s.controller.set_line_in(room, "x".to_owned(), 13).await;
    assert!(matches!(loud, Err(Error::InvalidInput(_))));
    let none = s.controller.get_line_in(s.room(BOATHOUSE)).await;
    assert!(matches!(none, Err(Error::NotSupported(_))));
}

/// Real speakers that follow a group report PLAYING while the group is stopped.
#[tokio::test]
async fn a_rooms_state_comes_from_its_coordinator() {
    let s = setup().await;
    s.fake.state().group(&[BOATHOUSE, LIGHTHOUSE]);
    s.fake.state().primary_mut(LIGHTHOUSE).transport.state = "PLAYING";

    assert_eq!(playback(&s, LIGHTHOUSE).await.state, PlaybackState::Stopped);
    let system = s.system().await;
    let group = system.groups.iter().find(|g| g.coordinator == s.room(BOATHOUSE)).unwrap();
    assert_eq!(group.playback.state, PlaybackState::Stopped);
    let captured = s.controller.capture_playback(s.room(LIGHTHOUSE)).await.unwrap();
    assert_eq!(captured.state, PlaybackState::Stopped);
}

/// Real speakers name art for music files and service tracks, and none for radio. Their own
/// controllers then ask the speaker to draw it from the track's address.
#[tokio::test]
async fn what_plays_has_art_that_loads() {
    let s = setup().await;
    let playing_art = async |room: &str| playback(&s, room).await.track.unwrap().art;

    let queued = playing_art(WORKSHOP).await.expect("a queued music file has art");
    assert!(queued.as_str().starts_with("/getaa?"), "{queued:?}");
    assert!(s.controller.load_art(queued).await.unwrap().content_type.starts_with("image/"));

    let station = "x-sonosapi-stream:s123?sid=254&flags=8224&sn=0";
    playing(&s, BOATHOUSE, station, &titled("Example FM"));
    let radio = playing_art(BOATHOUSE).await.expect("radio without named art has art");
    assert_eq!(
        radio.as_str(),
        "/getaa?s=1&u=x-sonosapi-stream%3as123%3fsid%3d254%26flags%3d8224%26sn%3d0"
    );
    assert!(s.controller.load_art(radio).await.is_ok());

    // An address the speaker cannot draw from is not asked about.
    playing(&s, LIGHTHOUSE, "http://127.0.0.1:9/a.mp3", &titled("A file on the web"));
    assert_eq!(playing_art(LIGHTHOUSE).await, None);
}
