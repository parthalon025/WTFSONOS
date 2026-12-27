//! The request layer against the fake household: what speakers receive, and what callers get back.

#![allow(clippy::unwrap_used)]

use std::{sync::Arc, time::Duration};

use wtfsonos_core::{
    Caller, Error, didl,
    discovery::StaticDiscovery,
    household::{Household, To},
    soap::{Args, Service, SoapClient, SoapError},
    store::Store,
    types::{PlayerId, RoomId, Settings},
};
use wtfsonos_fake::{FakeHousehold, Fault, rooms::*};

const TIMEOUT: Duration = Duration::from_millis(600);

struct Setup {
    fake: FakeHousehold,
    household: Household,
    store: Store,
    _folder: tempfile::TempDir,
}

async fn setup(caller: Caller) -> Setup {
    assert!(wtfsonos_core::loopback_only(), "run tests with cargo, from inside the repository");
    let fake = FakeHousehold::start().await;
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    let household = Household::new(
        SoapClient::new(TIMEOUT).unwrap(),
        Arc::new(StaticDiscovery(fake.addresses())),
        store.clone(),
        caller,
    );
    Setup { fake, household, store, _folder: folder }
}

impl Setup {
    fn room(&self, name: &str) -> RoomId {
        RoomId(self.fake.room(name))
    }

    async fn play(&self, room: &str) -> Result<(), Error> {
        let room = self.room(room);
        let to = To::Coordinator(&room);
        self.household.call(to, Service::AvTransport, "Play", &[("Speed", "1")]).await.map(|_| ())
    }

    /// Room name and action of every command sent.
    fn sent(&self) -> Vec<(String, String)> {
        self.fake.commands().into_iter().map(|r| (r.room, r.action)).collect()
    }
}

fn pairs(expected: Args<'_>) -> Vec<(String, String)> {
    expected.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

#[tokio::test]
async fn bonded_speakers_are_one_room() {
    let s = setup(Caller::Person).await;
    let topology = s.household.topology().await.unwrap();
    let mut names: Vec<_> = topology.rooms().map(|r| (r.name.as_str(), r.players.len())).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            (BOATHOUSE, 1),
            (CINEMA, 4),
            (GREENHOUSE, 1),
            (LIGHTHOUSE, 1),
            (OBSERVATORY, 2),
            (WORKSHOP, 1)
        ]
    );
}

#[tokio::test]
async fn group_commands_go_to_the_coordinator_and_room_commands_to_the_room() {
    let s = setup(Caller::Person).await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.play(GREENHOUSE).await.unwrap();
    let room = s.room(GREENHOUSE);
    let args = [("Channel", "Master"), ("DesiredVolume", "33")];
    s.household.call(To::Room(&room), Service::RenderingControl, "SetVolume", &args).await.unwrap();
    assert_eq!(s.sent(), pairs(&[(WORKSHOP, "Play"), (GREENHOUSE, "SetVolume")]));
    assert_eq!(s.fake.state().primary(GREENHOUSE).volume, 33);
}

#[tokio::test]
async fn a_stale_topology_is_read_again_and_the_command_sent_once_more() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    // Someone groups the rooms with another app.
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.play(GREENHOUSE).await.unwrap();
    assert_eq!(s.sent(), pairs(&[(GREENHOUSE, "Play"), (WORKSHOP, "Play")]));
    assert_eq!(s.fake.state().primary(WORKSHOP).transport.state, "PLAYING");
}

#[tokio::test]
async fn the_retry_happens_only_once() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.fake.break_room(WORKSHOP, Fault::Refuses { action: "Play", code: 701, times: 5 }).await;
    assert_eq!(s.play(GREENHOUSE).await, Err(Error::TransitionUnavailable));
    assert_eq!(s.sent().len(), 2);
}

#[tokio::test]
async fn a_refusal_from_the_right_coordinator_is_not_repeated() {
    let s = setup(Caller::Person).await;
    assert_eq!(s.play(BOATHOUSE).await, Err(Error::TransitionUnavailable));
    assert_eq!(s.sent(), pairs(&[(BOATHOUSE, "Play")]));
}

#[tokio::test]
async fn a_speaker_that_moved_is_found_again() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    s.fake.move_room(WORKSHOP).await;
    s.play(WORKSHOP).await.unwrap();
    assert_eq!(s.sent(), pairs(&[(WORKSHOP, "Play")]));
}

#[tokio::test]
async fn a_room_added_since_the_last_read_is_found() {
    let s = setup(Caller::Person).await;
    let mut removed = None;
    let id = s.fake.room(WORKSHOP);
    {
        let mut state = s.fake.state();
        let at = state.groups.iter().position(|g| g.coordinator == id).unwrap();
        removed.replace(state.groups.remove(at));
    }
    s.household.topology().await.unwrap();
    assert_eq!(s.play(WORKSHOP).await, Err(Error::RoomNotFound));
    s.fake.state().groups.extend(removed);
    s.play(WORKSHOP).await.unwrap();
}

#[tokio::test]
async fn upnp_switched_off_is_recognised_first_and_later() {
    let s = setup(Caller::Person).await;
    s.fake.break_all(&Fault::UpnpOff).await;
    assert_eq!(s.play(WORKSHOP).await, Err(Error::UpnpDisabled));
    s.fake.heal(WORKSHOP).await;
    s.play(WORKSHOP).await.unwrap();
    s.fake.break_room(WORKSHOP, Fault::UpnpOff).await;
    let error = s.play(WORKSHOP).await.unwrap_err();
    assert_eq!(error, Error::UpnpDisabled);
    assert!(error.next_step().contains("turn on UPnP"));
}

#[tokio::test]
async fn a_command_that_may_have_been_carried_out_is_never_repeated() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    s.fake.break_room(WORKSHOP, Fault::Slow(Duration::from_secs(2))).await;
    assert_eq!(s.play(WORKSHOP).await, Err(Error::TimedOut(TIMEOUT)));
    assert_eq!(s.sent(), []);
    s.fake.forget_requests();
    s.fake.break_room(WORKSHOP, Fault::HangsUp).await;
    assert_eq!(s.play(WORKSHOP).await, Err(Error::Unreachable));
    assert_eq!(s.sent(), pairs(&[(WORKSHOP, "Play")]));
}

#[tokio::test]
async fn an_unplugged_speaker_is_unreachable_and_comes_back() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    s.fake.break_room(WORKSHOP, Fault::Offline).await;
    assert_eq!(s.play(WORKSHOP).await, Err(Error::Unreachable));
    s.fake.heal(WORKSHOP).await;
    s.play(WORKSHOP).await.unwrap();
}

#[tokio::test]
async fn an_answer_that_is_not_soap_is_an_error() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    s.fake.break_room(WORKSHOP, Fault::Garbage).await;
    assert!(matches!(s.play(WORKSHOP).await, Err(Error::BadResponse(_))));
}

#[tokio::test]
async fn household_requests_use_any_speaker_that_answers() {
    let s = setup(Caller::Person).await;
    s.household.topology().await.unwrap();
    for room in [CINEMA, OBSERVATORY] {
        s.fake.break_room(room, Fault::Offline).await;
    }
    s.household.call(To::Any, Service::AlarmClock, "ListAlarms", &[]).await.unwrap();
}

#[tokio::test]
async fn no_speakers_at_all_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let household = Household::new(
        SoapClient::new(Duration::from_millis(200)).unwrap(),
        Arc::new(StaticDiscovery::default()),
        Store::new(folder.path()),
        Caller::Person,
    );
    assert_eq!(household.topology().await.unwrap_err(), Error::NoSpeakers);
}

#[tokio::test]
async fn hostile_text_arrives_unchanged_in_both_directions() {
    let s = setup(Caller::Person).await;
    let room = s.room(WORKSHOP);
    let title = "Rock & <Roll> \"it's\" ]]> é 🎵";
    let answer = s
        .household
        .call(
            To::Coordinator(&room),
            Service::AvTransport,
            "SaveQueue",
            &[("Title", title), ("ObjectID", "")],
        )
        .await
        .unwrap();
    let id = answer.text("AssignedObjectID").unwrap();
    let args = [
        ("ObjectID", id),
        ("BrowseFlag", "BrowseMetadata"),
        ("Filter", "*"),
        ("StartingIndex", "0"),
        ("RequestedCount", "1"),
        ("SortCriteria", ""),
    ];
    let answer =
        s.household.call(To::Any, Service::ContentDirectory, "Browse", &args).await.unwrap();
    let playlist = didl::parse(answer.text("Result").unwrap()).unwrap().remove(0);
    assert_eq!(playlist.title, title);
    assert_eq!(answer.number::<u32>("TotalMatches").unwrap(), 1);
}

#[tokio::test]
async fn pages_can_be_read_from_bonded_speakers_too() {
    let s = setup(Caller::Person).await;
    let satellite = {
        let state = s.fake.state();
        let found = state.players.iter().find(|p| !p.is_primary()).unwrap();
        PlayerId(found.id.clone())
    };
    let (_, page) = s.household.get(&satellite, "/xml/device_description.xml").await.unwrap();
    let page = String::from_utf8(page).unwrap();
    assert!(page.contains("Sonos Era 100") && !page.contains("AVTransport"));
    assert_eq!(s.household.get(&satellite, "/nothing").await, Err(Error::ItemNotFound));
}

#[tokio::test]
async fn forbidden_requests_never_leave() {
    let fake = FakeHousehold::start().await;
    let soap = SoapClient::new(Duration::from_millis(200)).unwrap();
    let speaker = fake.address(WORKSHOP);
    let update = soap.call(speaker, Service::ZoneGroupTopology, "BeginSoftwareUpdate", &[]).await;
    assert_eq!(update, Err(SoapError::Forbidden));
    assert_eq!(soap.get(speaker, "@example.com/").await, Err(SoapError::Forbidden));
    let elsewhere = "192.0.2.1:1400".parse().unwrap();
    let read = soap.call(elsewhere, Service::AlarmClock, "ListAlarms", &[]).await;
    assert_eq!(read, Err(SoapError::Forbidden), "development builds may only use 127.0.0.1");
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn an_assistant_cannot_exceed_the_volume_cap() {
    let s = setup(Caller::Assistant).await;
    let room = s.room(WORKSHOP);
    let set = async |level: &str| {
        let args = [("Channel", "Master"), ("DesiredVolume", level)];
        let to = To::Room(&room);
        s.household.call(to, Service::RenderingControl, "SetVolume", &args).await.map(|_| ())
    };
    set("90").await.unwrap();
    assert_eq!(s.fake.state().primary(WORKSHOP).volume, 60);
    // A change in the interface counts at once.
    s.store
        .update::<Settings>(|x| {
            x.assistant.volume_cap = 30;
            Ok(())
        })
        .unwrap();
    set("90").await.unwrap();
    assert_eq!(s.fake.state().primary(WORKSHOP).volume, 30);
    set("10").await.unwrap();
    assert_eq!(s.fake.state().primary(WORKSHOP).volume, 10);
    // When the cap cannot be read, nothing is sent.
    std::fs::write(s.store.folder().join("settings.json"), "damaged").unwrap();
    assert!(matches!(set("5").await, Err(Error::DamagedData(_))));
    assert_eq!(s.fake.state().primary(WORKSHOP).volume, 10);
}

#[tokio::test]
async fn an_assistant_cannot_reach_around_the_cap_or_change_the_setup() {
    let s = setup(Caller::Assistant).await;
    let room = s.room(WORKSHOP);
    let blocked: [(Service, &str, Args<'_>); 9] = [
        (
            Service::RenderingControl,
            "SetRelativeVolume",
            &[("Channel", "Master"), ("Adjustment", "50")],
        ),
        (Service::GroupRenderingControl, "SetRelativeGroupVolume", &[("Adjustment", "50")]),
        (
            Service::RenderingControl,
            "SetEQ",
            &[("EQType", "VolumeScalingFactor"), ("DesiredValue", "100")],
        ),
        (Service::RenderingControl, "SetOutputFixed", &[("DesiredFixed", "1")]),
        (Service::DeviceProperties, "AddBondedZones", &[("ChannelMapSet", "")]),
        (Service::DeviceProperties, "RemoveHTSatellite", &[("SatRoomUUID", "")]),
        (Service::DeviceProperties, "SetLEDState", &[("DesiredLEDState", "Off")]),
        (Service::DeviceProperties, "SetAutoplayRoomUUID", &[("RoomUUID", ""), ("Source", "TV")]),
        (Service::AudioIn, "SetLineInLevel", &[("DesiredLeftLineInLevel", "12")]),
    ];
    for (service, action, args) in blocked {
        let result = s.household.call(To::Room(&room), service, action, args).await;
        assert!(matches!(result, Err(Error::AssistantNotAllowed(_))), "{action} was allowed");
    }
    assert!(s.fake.requests().is_empty());

    s.store
        .update::<Settings>(|x| {
            x.assistant.allow_room_setup = true;
            Ok(())
        })
        .unwrap();
    let (service, args) = (Service::DeviceProperties, [("DesiredLEDState", "Off")]);
    s.household.call(To::Room(&room), service, "SetLEDState", &args).await.unwrap();
}
