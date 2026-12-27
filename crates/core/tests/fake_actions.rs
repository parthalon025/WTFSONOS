//! The fake household must behave like speakers where the lanes rely on it. These tests also show
//! the exact arguments of the less obvious actions.

#![allow(clippy::unwrap_used)]

use std::{sync::Arc, time::Duration};

use wtfsonos_core::{
    Caller, Error,
    discovery::StaticDiscovery,
    household::{Household, To},
    soap::{Args, Service, SoapClient, SoapResponse},
    store::Store,
    types::RoomId,
};
use wtfsonos_fake::{FakeHousehold, rooms::*};

struct Speakers {
    fake: FakeHousehold,
    household: Household,
}

impl Speakers {
    async fn start() -> Self {
        let fake = FakeHousehold::start().await;
        let household = Household::new(
            SoapClient::new(Duration::from_secs(2)).unwrap(),
            Arc::new(StaticDiscovery(fake.addresses())),
            Store::new("unused: a person's commands never read the store"),
            Caller::Person,
        );
        Self { fake, household }
    }

    async fn ask(
        &self,
        room: &str,
        service: Service,
        action: &str,
        args: Args<'_>,
    ) -> Result<SoapResponse, Error> {
        let room = RoomId(self.fake.room(room));
        self.household.call(To::Room(&room), service, action, args).await
    }

    async fn browse(&self, room: &str, id: &str) -> Result<SoapResponse, Error> {
        let args = [
            ("ObjectID", id),
            ("BrowseFlag", "BrowseDirectChildren"),
            ("Filter", "*"),
            ("StartingIndex", "0"),
            ("RequestedCount", "100"),
            ("SortCriteria", ""),
        ];
        self.ask(room, Service::ContentDirectory, "Browse", &args).await
    }

    fn queue(&self, room: &str) -> Vec<String> {
        self.fake.state().primary(room).queue.iter().map(|t| t.title.clone()).collect()
    }
}

#[tokio::test]
async fn every_read_the_commands_need_is_answered() {
    let s = Speakers::start().await;
    let master = [("Channel", "Master")];
    let tv = [("Source", "TV")];
    let update = [("UpdateType", "All"), ("CachedOnly", "0"), ("Version", "")];
    let reads: [(Service, &str, Args<'_>); 32] = [
        (Service::ZoneGroupTopology, "CheckForUpdate", &update),
        (Service::AvTransport, "GetTransportInfo", &[]),
        (Service::AvTransport, "GetPositionInfo", &[]),
        (Service::AvTransport, "GetMediaInfo", &[]),
        (Service::AvTransport, "GetTransportSettings", &[]),
        (Service::AvTransport, "GetCurrentTransportActions", &[]),
        (Service::AvTransport, "GetCrossfadeMode", &[]),
        (Service::AvTransport, "GetRemainingSleepTimerDuration", &[]),
        (Service::RenderingControl, "GetVolume", &master),
        (Service::RenderingControl, "GetMute", &master),
        (Service::RenderingControl, "GetLoudness", &master),
        (Service::RenderingControl, "GetBass", &[]),
        (Service::RenderingControl, "GetTreble", &[]),
        (Service::RenderingControl, "GetEQ", &[("EQType", "NightMode")]),
        (Service::RenderingControl, "GetSupportsOutputFixed", &[]),
        (Service::RenderingControl, "GetOutputFixed", &[]),
        (Service::RenderingControl, "GetRoomCalibrationStatus", &[]),
        (Service::GroupRenderingControl, "GetGroupVolume", &[]),
        (Service::GroupRenderingControl, "GetGroupMute", &[]),
        (Service::ContentDirectory, "GetShareIndexInProgress", &[]),
        (Service::ContentDirectory, "GetAllPrefixLocations", &[("ObjectID", "A:ARTIST")]),
        (Service::MusicServices, "ListAvailableServices", &[]),
        (Service::AlarmClock, "ListAlarms", &[]),
        (Service::AlarmClock, "GetTimeZone", &[]),
        (Service::AlarmClock, "GetFormat", &[]),
        (Service::DeviceProperties, "GetZoneInfo", &[]),
        (Service::DeviceProperties, "GetZoneAttributes", &[]),
        (Service::DeviceProperties, "GetLEDState", &[]),
        (Service::DeviceProperties, "GetButtonLockState", &[]),
        (Service::DeviceProperties, "GetAutoplayRoomUUID", &tv),
        (Service::HtControl, "GetIRRepeaterState", &[]),
        (Service::HtControl, "GetLEDFeedbackState", &[]),
    ];
    for (service, action, args) in reads {
        let answer = s.ask(CINEMA, service, action, args).await;
        assert!(answer.is_ok(), "{action}: {answer:?}");
    }
    for folder in ["Q:0", "SQ:", "SQ:1", "FV:2", "R:0/0", "S:", "A:", "A:ALBUM", "A:TRACKS:track 2"]
    {
        assert!(s.browse(CINEMA, folder).await.is_ok(), "{folder}");
    }
    for action in ["GetAudioInputAttributes", "GetLineInLevel"] {
        s.ask(WORKSHOP, Service::AudioIn, action, &[]).await.unwrap();
        assert!(s.ask(BOATHOUSE, Service::AudioIn, action, &[]).await.is_err());
    }
}

#[tokio::test]
async fn leaving_joining_and_handing_over_keep_the_music_with_the_group() {
    let s = Speakers::start().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE, BOATHOUSE]);
    let greenhouse = s.fake.room(GREENHOUSE);
    let args = [("NewCoordinator", &*greenhouse), ("RejoinGroup", "0")];
    s.ask(WORKSHOP, Service::AvTransport, "DelegateGroupCoordinationTo", &args).await.unwrap();
    assert_eq!(s.fake.state().grouped_with(BOATHOUSE), [GREENHOUSE, BOATHOUSE]);
    assert_eq!(s.fake.state().grouped_with(WORKSHOP), [WORKSHOP]);
    assert_eq!(s.queue(GREENHOUSE).len(), 4);
    assert!(s.fake.state().primary(GREENHOUSE).plays_queue());

    let uri = format!("x-rincon:{greenhouse}");
    let args = [("CurrentURI", &*uri), ("CurrentURIMetaData", "")];
    s.ask(WORKSHOP, Service::AvTransport, "SetAVTransportURI", &args).await.unwrap();
    s.ask(GREENHOUSE, Service::AvTransport, "BecomeCoordinatorOfStandaloneGroup", &[])
        .await
        .unwrap();
    assert_eq!(s.fake.state().grouped_with(WORKSHOP), [BOATHOUSE, WORKSHOP]);
    assert_eq!(s.queue(BOATHOUSE).len(), 4);
}

#[tokio::test]
async fn queue_edits_are_one_based_and_checked() {
    let s = Speakers::start().await;
    let edit = async |action: &str, args: Args<'_>| {
        s.ask(WORKSHOP, Service::AvTransport, action, args).await
    };
    let move_first_two_to_the_end =
        [("StartingIndex", "1"), ("NumberOfTracks", "2"), ("InsertBefore", "5"), ("UpdateID", "0")];
    edit("ReorderTracksInQueue", &move_first_two_to_the_end).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 3", "Track 4", "Track 1", "Track 2"]);

    let stale = [("UpdateID", "1"), ("StartingIndex", "1"), ("NumberOfTracks", "1")];
    assert!(matches!(edit("RemoveTrackRangeFromQueue", &stale).await, Err(Error::Refused { .. })));
    let current = [("UpdateID", "2"), ("StartingIndex", "2"), ("NumberOfTracks", "2")];
    edit("RemoveTrackRangeFromQueue", &current).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 3", "Track 2"]);

    let playlist = [
        ("EnqueuedURI", "file:///jffs/settings/savedqueues.rsq#1"),
        ("EnqueuedURIMetaData", ""),
        ("DesiredFirstTrackNumberEnqueued", "0"),
        ("EnqueueAsNext", "0"),
    ];
    let answer = edit("AddURIToQueue", &playlist).await.unwrap();
    assert_eq!(answer.number::<u32>("FirstTrackNumberEnqueued").unwrap(), 3);
    assert_eq!(s.queue(WORKSHOP), ["Track 3", "Track 2", "Track 1", "Track 2"]);
}

#[tokio::test]
async fn a_group_volume_can_push_one_room_above_the_group_level() {
    let s = Speakers::start().await;
    {
        let mut state = s.fake.state();
        state.group(&[WORKSHOP, GREENHOUSE]);
        state.primary_mut(WORKSHOP).volume = 10;
        state.primary_mut(GREENHOUSE).volume = 50;
    }
    let (service, args) = (Service::GroupRenderingControl, [("DesiredVolume", "60")]);
    s.ask(WORKSHOP, service, "SetGroupVolume", &args).await.unwrap();
    let state = s.fake.state();
    assert_eq!((state.primary(WORKSHOP).volume, state.primary(GREENHOUSE).volume), (20, 100));
}

#[tokio::test]
async fn an_alarm_is_listed_as_it_was_created() {
    let s = Speakers::start().await;
    let room = s.fake.room(BOATHOUSE);
    let alarm = [
        ("StartLocalTime", "07:30:00"),
        ("Duration", "01:00:00"),
        ("Recurrence", "WEEKDAYS"),
        ("Enabled", "1"),
        ("RoomUUID", &*room),
        ("ProgramURI", "x-rincon-buzzer:0"),
        ("ProgramMetaData", "<a & b>"),
        ("PlayMode", "SHUFFLE_NOREPEAT"),
        ("Volume", "20"),
        ("IncludeLinkedZones", "0"),
    ];
    s.ask(CINEMA, Service::AlarmClock, "CreateAlarm", &alarm).await.unwrap();
    let again = s.ask(CINEMA, Service::AlarmClock, "CreateAlarm", &alarm).await;
    assert_eq!(again, Err(Error::Refused { action: "CreateAlarm".into(), code: 801 }));
    let list = s.ask(CINEMA, Service::AlarmClock, "ListAlarms", &[]).await.unwrap();
    let list = list.text("CurrentAlarmList").unwrap();
    assert!(
        list.contains("StartTime=\"07:30:00\"") && list.contains("&lt;a &amp; b&gt;"),
        "{list}"
    );
}

#[tokio::test]
async fn bonding_hides_a_speaker_and_separating_brings_it_back() {
    let s = Speakers::start().await;
    let (left, right) = (s.fake.room(BOATHOUSE), s.fake.room(LIGHTHOUSE));
    let map = format!("{left}:LF,LF;{right}:RF,RF");
    let args = [("ChannelMapSet", &*map)];
    s.ask(BOATHOUSE, Service::DeviceProperties, "AddBondedZones", &args).await.unwrap();
    let topology = s.household.refresh().await.unwrap();
    assert!(topology.room(&RoomId(right.clone())).is_err());
    assert_eq!(topology.room(&RoomId(left)).unwrap().players.len(), 2);

    let args = [("ChannelMapSet", ""), ("KeepGrouped", "0")];
    s.ask(BOATHOUSE, Service::DeviceProperties, "RemoveBondedZones", &args).await.unwrap();
    assert!(s.household.refresh().await.unwrap().room(&RoomId(right)).is_ok());
}

#[tokio::test]
async fn speakers_answer_a_search_without_multicast() {
    let fake = FakeHousehold::start().await;
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\n\
                  MX: 1\r\nST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";
    socket.send_to(search.as_bytes(), fake.ssdp_address()).await.unwrap();
    let mut buffer = [0; 1024];
    let answer = tokio::time::timeout(Duration::from_secs(2), socket.recv(&mut buffer)).await;
    let answer = String::from_utf8_lossy(&buffer[..answer.unwrap().unwrap()]).into_owned();
    assert!(answer.contains("LOCATION: http://127.0.0.1:"), "{answer}");
}
