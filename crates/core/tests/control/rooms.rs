//! Finding speakers, what the system shows, groups, bonding and devices.

use std::sync::Arc;

use wtfsonos_core::{
    Caller, Controller, Error,
    discovery::{Discovery, NetworkDiscovery, SsdpDiscovery, StaticDiscovery},
    store::LastSystem,
    types::*,
};
use wtfsonos_fake::{FakeHousehold, Fault, rooms::*};

use crate::{Setup, setup, setup_as, with_discovery};

async fn without_discovery() -> Setup {
    let fake = FakeHousehold::start().await;
    with_discovery(fake, Caller::Person, Arc::new(StaticDiscovery::default()))
}

#[tokio::test]
async fn the_system_shows_rooms_with_what_each_can_do() {
    let s = setup().await;
    let system = s.system().await;
    let names: Vec<_> = system.rooms.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, [BOATHOUSE, CINEMA, GREENHOUSE, LIGHTHOUSE, OBSERVATORY, WORKSHOP]);
    assert_eq!(system.groups.len(), 6);
    assert!(!system.stale);

    let room = |name: &str| system.rooms.iter().find(|r| r.name == name).unwrap();
    let cinema = room(CINEMA);
    assert_eq!(cinema.model, "Sonos Arc Ultra");
    let roles: Vec<_> = cinema.players.iter().map(|p| p.role).collect();
    assert_eq!(roles.len(), 4);
    assert_eq!(roles[0], PlayerRole::Primary);
    let can = cinema.capabilities;
    assert!(can.tv && can.night_sound && can.lip_sync && can.surrounds && can.sub && can.height);
    assert!(can.trueplay && can.volume_limit && can.ir_repeater && can.ir_feedback_light);
    assert!(!can.line_in && !can.battery && !can.fixed_output);
    assert_eq!(can.speech_enhancement_levels, 4);

    let workshop = room(WORKSHOP).capabilities;
    assert!(workshop.line_in && workshop.fixed_output && workshop.balance);
    assert!(!workshop.tv && !workshop.night_sound && !workshop.sub && !workshop.trueplay);
    assert!(room(OBSERVATORY).capabilities.balance);
    assert_eq!(room(GREENHOUSE).battery, Some(Battery { percent: 80, charging: false }));
    assert_eq!(room(BOATHOUSE).battery, None);
    assert!(system.rooms.iter().all(|r| r.reachable && r.volume == 20));

    let workshop = &room(WORKSHOP).id;
    let group = system.groups.iter().find(|g| g.coordinator == *workshop).unwrap();
    assert_eq!(group.playback.state, PlaybackState::Paused);
    assert_eq!(group.playback.source, Source::Queue);
    assert!(s.fake.commands().is_empty(), "reading must change nothing");
}

#[tokio::test]
async fn an_unchanged_system_reads_the_same_and_is_kept_for_the_next_start() {
    let s = setup().await;
    assert_eq!(s.controller.get_cached_system().await.unwrap(), None);
    let first = s.system().await;
    assert_eq!(s.system().await, first);
    let cached = s.controller.get_cached_system().await.unwrap().unwrap();
    assert_eq!(cached, System { stale: true, ..first.clone() });
    let mut addresses = s.store.read::<LastSystem>().unwrap().addresses;
    addresses.sort_unstable();
    let mut expected = s.fake.addresses();
    expected.sort_unstable();
    assert_eq!(addresses, expected);

    s.fake.state().primary_mut(BOATHOUSE).volume = 33;
    assert_ne!(s.system().await, first);
}

#[tokio::test]
async fn the_chosen_room_order_comes_first() {
    let s = setup().await;
    let order = vec![s.room(WORKSHOP), s.room(CINEMA)];
    s.store
        .update::<Settings>(|x| {
            x.room_order = order;
            Ok(())
        })
        .unwrap();
    let names: Vec<_> = s.system().await.rooms.into_iter().map(|r| r.name).collect();
    assert_eq!(names[..3], [WORKSHOP, CINEMA, BOATHOUSE]);
}

#[tokio::test]
async fn a_speaker_that_does_not_answer_is_listed_as_unreachable() {
    let s = setup().await;
    s.system().await;
    s.fake.break_room(WORKSHOP, Fault::Offline).await;
    let workshop = s.read_room(WORKSHOP).await;
    assert!(!workshop.reachable);
    assert_eq!(workshop.model, "Sonos Five", "what was known is still shown");
    assert!(s.read_room(BOATHOUSE).await.reachable);
}

#[tokio::test]
async fn upnp_switched_off_is_reported() {
    let s = setup().await;
    s.fake.break_all(&Fault::UpnpOff).await;
    assert_eq!(s.controller.get_system().await, Err(Error::UpnpDisabled));
}

#[tokio::test]
async fn a_speaker_added_by_address_is_remembered_and_can_be_forgotten() {
    let s = without_discovery().await;
    assert_eq!(s.controller.get_system().await, Err(Error::NoSpeakers));
    let address = s.fake.address(WORKSHOP).to_string();
    let system = s.controller.add_speaker(format!(" {address} ")).await.unwrap();
    assert_eq!(system.rooms.len(), 6, "one speaker lists all the others");
    let manual = || s.store.read::<Settings>().unwrap().manual_speakers;
    assert_eq!(manual(), std::slice::from_ref(&address));
    s.controller.add_speaker(address.clone()).await.unwrap();
    assert_eq!(manual().len(), 1);
    s.controller.remove_speaker(address).await.unwrap();
    assert!(manual().is_empty());

    let gone = "127.0.0.1:1".to_owned();
    assert_eq!(s.controller.add_speaker(gone).await, Err(Error::Unreachable));
    let bad = s.controller.add_speaker("not an address".to_owned()).await;
    assert!(matches!(bad, Err(Error::InvalidInput(_))));
    assert!(manual().is_empty());
}

#[tokio::test]
async fn a_search_finds_speakers_and_keeps_the_known_ones() {
    let s = setup().await;
    let search = SsdpDiscovery::at(s.fake.ssdp_address());
    let mut found = search.find().await.unwrap();
    let players = s.fake.state().players.len();
    assert_eq!(found.len(), players);
    found.retain(|a| s.fake.addresses().contains(a));
    assert_eq!(found.len(), 6);

    let multicast = SsdpDiscovery::default().find().await.unwrap();
    assert!(multicast.is_empty(), "development builds do not search the network");

    // Speakers added by hand and the last known rooms are asked even when nothing answers.
    s.store
        .update::<Settings>(|x| {
            x.manual_speakers = vec!["127.0.0.1:7001".into(), "192.0.2.1".into()];
            Ok(())
        })
        .unwrap();
    s.store
        .update::<LastSystem>(|x| {
            x.addresses = vec!["127.0.0.1:7002".parse().unwrap()];
            Ok(())
        })
        .unwrap();
    let silent = SsdpDiscovery::at("127.0.0.1:1".parse().unwrap());
    let all = NetworkDiscovery::with_search(s.store.clone(), silent).find().await.unwrap();
    let expected: Vec<std::net::SocketAddr> =
        vec!["127.0.0.1:7001".parse().unwrap(), "127.0.0.1:7002".parse().unwrap()];
    assert_eq!(all, expected);
}

#[tokio::test]
async fn discover_searches_again() {
    let fake = FakeHousehold::start().await;
    let folder = tempfile::tempdir().unwrap();
    let store = wtfsonos_core::store::Store::new(folder.path());
    let discovery = NetworkDiscovery::with_search(store, SsdpDiscovery::at(fake.ssdp_address()));
    let s = with_discovery(fake, Caller::Person, Arc::new(discovery));
    assert_eq!(s.controller.discover().await.unwrap().rooms.len(), 6);
}

#[tokio::test]
async fn rooms_join_and_leave() {
    let s = setup().await;
    s.controller.join_room(s.room(GREENHOUSE), s.room(WORKSHOP)).await.unwrap();
    s.controller.join_room(s.room(BOATHOUSE), s.room(GREENHOUSE)).await.unwrap();
    assert_eq!(s.group_of(BOATHOUSE), [WORKSHOP, GREENHOUSE, BOATHOUSE]);
    s.sent();
    s.controller.join_room(s.room(BOATHOUSE), s.room(WORKSHOP)).await.unwrap();
    s.assert_nothing_sent();

    s.controller.leave_group(s.room(GREENHOUSE)).await.unwrap();
    assert_eq!(s.group_of(GREENHOUSE), [GREENHOUSE]);
    assert_eq!(s.group_of(WORKSHOP), [WORKSHOP, BOATHOUSE]);
    assert_eq!(s.sent(), ["Greenhouse BecomeCoordinatorOfStandaloneGroup"]);
    s.controller.leave_group(s.room(GREENHOUSE)).await.unwrap();
    s.assert_nothing_sent();
}

#[tokio::test]
async fn the_coordinator_leaves_without_stopping_the_others() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.controller.leave_group(s.room(WORKSHOP)).await.unwrap();
    assert_eq!(s.group_of(WORKSHOP), [WORKSHOP]);
    assert!(s.fake.state().primary(GREENHOUSE).plays_queue());
    let greenhouse = s.fake.room(GREENHOUSE);
    assert_eq!(
        s.sent(),
        [format!(
            "Workshop DelegateGroupCoordinationTo NewCoordinator={greenhouse} RejoinGroup=0 ClearSource=0"
        )]
    );
}

#[tokio::test]
async fn group_members_are_set_in_one_step() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    // The old coordinator is dropped: the music moves to the rooms that stay.
    let members = vec![s.room(BOATHOUSE), s.room(LIGHTHOUSE)];
    s.controller.set_group_members(s.room(GREENHOUSE), members).await.unwrap();
    assert_eq!(s.group_of(GREENHOUSE), [GREENHOUSE, BOATHOUSE, LIGHTHOUSE]);
    assert_eq!(s.group_of(WORKSHOP), [WORKSHOP]);
    assert!(s.fake.state().primary(GREENHOUSE).plays_queue());

    s.controller.set_group_members(s.room(GREENHOUSE), vec![]).await.unwrap();
    assert_eq!(s.group_of(GREENHOUSE), [GREENHOUSE]);
    assert_eq!(s.group_of(BOATHOUSE), [BOATHOUSE]);
}

#[tokio::test]
async fn one_silent_speaker_does_not_keep_the_others_from_grouping() {
    let s = setup().await;
    s.system().await;
    s.fake.break_room(BOATHOUSE, Fault::Offline).await;
    let members = vec![s.room(BOATHOUSE), s.room(LIGHTHOUSE)];
    let result = s.controller.set_group_members(s.room(WORKSHOP), members).await;
    assert_eq!(result, Err(Error::Unreachable));
    assert_eq!(s.group_of(WORKSHOP), [WORKSHOP, LIGHTHOUSE]);
}

#[tokio::test]
async fn every_room_can_be_grouped_and_ungrouped() {
    let s = setup().await;
    s.controller.group_all(s.room(WORKSHOP)).await.unwrap();
    assert_eq!(s.group_of(CINEMA).len(), 6);
    assert_eq!(s.group_of(CINEMA)[0], WORKSHOP);
    s.controller.ungroup_all().await.unwrap();
    assert_eq!(s.system().await.groups.len(), 6);
    assert!(s.fake.state().primary(WORKSHOP).plays_queue(), "the coordinator keeps the music");
}

#[tokio::test]
async fn a_group_command_uses_the_groups_as_they_are_now() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.system().await;
    // Another app regroups.
    s.fake.state().group(&[BOATHOUSE, GREENHOUSE]);
    s.controller.leave_group(s.room(GREENHOUSE)).await.unwrap();
    assert_eq!(s.group_of(BOATHOUSE), [BOATHOUSE]);
    assert_eq!(s.sent(), ["Greenhouse BecomeCoordinatorOfStandaloneGroup"]);
}

#[tokio::test]
async fn playback_does_not_trust_groups_read_a_while_ago() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.system().await;
    // Another app takes the room out. The old coordinator would still accept a command for it.
    s.fake.state().group(&[BOATHOUSE, GREENHOUSE]);
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    s.controller.stop(s.room(GREENHOUSE)).await.unwrap();
    assert_eq!(s.sent(), ["Boathouse Stop"]);
}

#[tokio::test]
async fn music_moves_to_another_room() {
    let s = setup().await;
    s.controller.move_playback(s.room(WORKSHOP), s.room(GREENHOUSE), false).await.unwrap();
    assert_eq!(s.group_of(GREENHOUSE), [GREENHOUSE]);
    assert_eq!(s.group_of(WORKSHOP), [WORKSHOP]);
    assert!(s.fake.state().primary(GREENHOUSE).plays_queue());
    assert!(!s.fake.state().primary(WORKSHOP).plays_queue());

    s.controller.move_playback(s.room(GREENHOUSE), s.room(BOATHOUSE), true).await.unwrap();
    assert_eq!(s.group_of(GREENHOUSE), [BOATHOUSE, GREENHOUSE]);
    assert!(s.fake.state().primary(BOATHOUSE).plays_queue());

    // From a room that only follows: it goes, and the coordinator carries on.
    s.sent();
    s.controller.move_playback(s.room(GREENHOUSE), s.room(LIGHTHOUSE), false).await.unwrap();
    assert_eq!(s.group_of(LIGHTHOUSE), [BOATHOUSE, LIGHTHOUSE]);
    assert_eq!(s.group_of(GREENHOUSE), [GREENHOUSE]);
}

#[tokio::test]
async fn bonding_options_match_models() {
    let s = setup().await;
    let options = async |room: &str| s.controller.get_bonding_options(s.room(room)).await.unwrap();
    assert_eq!(options(BOATHOUSE).await.pair_with, [s.room(LIGHTHOUSE)]);
    let workshop = options(WORKSHOP).await;
    assert_eq!(workshop, BondingOptions::default());
    let observatory = options(OBSERVATORY).await;
    assert!(observatory.can_separate_pair && observatory.pair_with.is_empty());
    let cinema = options(CINEMA).await;
    assert!(cinema.can_remove_surrounds && cinema.surrounds.is_empty());
    assert_eq!(cinema.removable_subs.len(), 1);
    assert_eq!(cinema.removable_subs[0].model, "Sonos Sub");
}

#[tokio::test]
async fn a_stereo_pair_is_made_and_separated() {
    let s = setup().await;
    let (left, right) = (s.room(BOATHOUSE), s.room(LIGHTHOUSE));
    let wrong = s.controller.create_stereo_pair(left.clone(), s.room(WORKSHOP)).await;
    assert!(matches!(wrong, Err(Error::InvalidInput(_))));
    s.assert_nothing_sent();

    s.controller.create_stereo_pair(left.clone(), right.clone()).await.unwrap();
    assert_eq!(
        s.sent(),
        [format!("Boathouse AddBondedZones ChannelMapSet={left}:LF,LF;{right}:RF,RF")]
    );
    assert_eq!(s.system().await.rooms.len(), 5);
    s.controller.separate_stereo_pair(left.clone()).await.unwrap();
    assert_eq!(s.sent(), ["Boathouse RemoveBondedZones ChannelMapSet= KeepGrouped=0"]);
    assert_eq!(s.system().await.rooms.len(), 6);
    assert!(s.controller.separate_stereo_pair(left).await.is_err());
}

#[tokio::test]
async fn surrounds_and_a_sub_are_removed_and_added_again() {
    let s = setup().await;
    let cinema = s.room(CINEMA);
    s.controller.remove_surrounds(cinema.clone()).await.unwrap();
    assert_eq!(s.sent().len(), 2);
    assert!(!s.read_room(CINEMA).await.capabilities.surrounds);

    let options = s.controller.get_bonding_options(cinema.clone()).await.unwrap();
    // The two separated speakers, and the single Era 100 rooms: all one model.
    assert_eq!(options.surrounds.len(), 4);
    let sub = options.removable_subs[0].id.clone();
    s.controller.remove_sub(cinema.clone(), sub.clone()).await.unwrap();
    let options = s.controller.get_bonding_options(cinema.clone()).await.unwrap();
    assert_eq!(options.subs.iter().map(|p| &p.id).collect::<Vec<_>>(), [&sub]);
    assert_eq!(s.system().await.rooms.iter().filter(|r| r.name.contains("Sub")).count(), 0);
    s.sent();

    s.controller.add_sub(cinema.clone(), sub.clone()).await.unwrap();
    let (left, right) = (s.room(BOATHOUSE), s.room(LIGHTHOUSE));
    s.controller.add_surrounds(cinema.clone(), left.clone(), right.clone()).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            format!("Cinema AddHTSatellite HTSatChanMapSet={cinema}:LF,RF;{sub}:SW"),
            format!("Cinema AddHTSatellite HTSatChanMapSet={cinema}:LF,RF;{left}:LR;{right}:RR"),
        ]
    );
    let room = s.read_room(CINEMA).await;
    assert!(room.capabilities.surrounds && room.capabilities.sub);
}

#[tokio::test]
async fn an_assistant_cannot_bond_speakers() {
    let s = setup_as(Caller::Assistant).await;
    let pair = s.controller.create_stereo_pair(s.room(BOATHOUSE), s.room(LIGHTHOUSE)).await;
    assert!(matches!(pair, Err(Error::AssistantNotAllowed(_))));
    let surrounds = s.controller.remove_surrounds(s.room(CINEMA)).await;
    assert!(matches!(surrounds, Err(Error::AssistantNotAllowed(_))));
    s.assert_nothing_sent();
}

#[tokio::test]
async fn a_room_is_renamed_and_keeps_its_icon() {
    let s = setup().await;
    let room = s.room(BOATHOUSE);
    for bad in ["  ", "a\nb"] {
        let result = s.controller.rename_room(room.clone(), bad.to_owned()).await;
        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }
    s.controller.rename_room(room, " Shed & <Loft> ".to_owned()).await.unwrap();
    assert_eq!(
        s.sent(),
        ["Boathouse SetZoneAttributes DesiredZoneName=Shed & <Loft> DesiredIcon= \
          DesiredConfiguration=1 DesiredTargetRoomName="]
    );
    assert!(s.system().await.rooms.iter().any(|r| r.name == "Shed & <Loft>"));
}

#[tokio::test]
async fn device_details_cover_every_speaker_of_a_room() {
    let s = setup().await;
    let details = s.controller.get_device_details(s.room(CINEMA)).await.unwrap();
    assert_eq!(details.len(), 4);
    let bar = &details[0];
    assert_eq!(bar.model_number.as_deref(), Some("S45"));
    assert_eq!(bar.software_version.as_deref(), Some("99.9"));
    assert_eq!(bar.connection, ConnectionKind::Wireless);
    assert_eq!(bar.microphone, MicrophoneState::On);
    assert_eq!(details[1].microphone, MicrophoneState::None);
    let move_2 = s.controller.get_device_details(s.room(GREENHOUSE)).await.unwrap();
    assert_eq!(move_2[0].battery.map(|b| b.percent), Some(80));
}

#[tokio::test]
async fn lights_and_buttons_are_read_and_set() {
    let s = setup().await;
    let cinema = s.room(CINEMA);
    let controls = s.controller.get_device_controls(cinema.clone()).await.unwrap();
    assert_eq!(
        controls,
        DeviceControls {
            status_light: Some(true),
            touch_lock: Some(false),
            ir_repeater: Some(false),
            ir_feedback_light: Some(true),
        }
    );
    for change in [
        DeviceControlChange::StatusLight(false),
        DeviceControlChange::TouchLock(true),
        DeviceControlChange::IrRepeater(true),
        DeviceControlChange::IrFeedbackLight(false),
    ] {
        s.controller.set_device_control(cinema.clone(), change).await.unwrap();
    }
    assert_eq!(
        s.sent(),
        [
            "Cinema SetLEDState DesiredLEDState=Off",
            "Cinema SetButtonLockState DesiredButtonLockState=On",
            "Cinema SetIRRepeaterState DesiredIRRepeaterState=On",
            "Cinema SetLEDFeedbackState LEDFeedbackState=Off",
        ]
    );
    let none = s
        .controller
        .set_device_control(s.room(BOATHOUSE), DeviceControlChange::IrRepeater(true))
        .await;
    assert!(matches!(none, Err(Error::NotSupported(_))));
}

#[tokio::test]
async fn newer_speaker_software_is_reported_and_nothing_is_installed() {
    let s = setup().await;
    let update = s.controller.check_speaker_update().await.unwrap();
    assert_eq!(update, SpeakerUpdate { available: false, version: None });
    s.fake.state().newer_software = Some("99.9-99999".to_owned());
    assert!(!s.controller.check_speaker_update().await.unwrap().available);
    s.fake.state().newer_software = Some("100.1-10000".to_owned());
    let update = s.controller.check_speaker_update().await.unwrap();
    assert_eq!(update.version.as_deref(), Some("100.1-10000"));
    assert!(s.fake.commands().is_empty());
}

#[tokio::test]
async fn art_comes_only_from_known_speakers_and_only_images() {
    let s = setup().await;
    let art = |id: &str| s.controller.load_art(ArtId(id.to_owned()));
    let picture = art("/getaa?s=1&u=x").await.unwrap();
    assert_eq!(picture.content_type, "image/png");
    let known = format!("http://{}/getaa?s=1&u=x", s.fake.address(WORKSHOP));
    assert_eq!(art(&known).await.unwrap(), picture);

    let requests = s.fake.requests().len();
    for refused in [
        "http://192.0.2.1:1400/getaa?s=1",
        "http://127.0.0.1:1/getaa?s=1",
        "https://cdn.example.com/a.png",
        "/status/batterystatus",
        "/getaa?a b",
        "/img/../wifictrl?wifi=off",
        "/img/%2e%2e/reboot",
        "/img/..\\status/zp",
        "file:///c:/secrets",
    ] {
        assert_eq!(art(refused).await, Err(Error::ItemNotFound), "{refused}");
    }
    assert_eq!(s.fake.requests().len(), requests);
}

#[tokio::test]
async fn damaged_settings_do_not_hide_the_rooms() {
    let s = setup().await;
    std::fs::write(s.store.folder().join("settings.json"), "{\"version\":1,\"the").unwrap();
    assert_eq!(s.system().await.rooms.len(), 6);
    let error = s.store.read::<Settings>().unwrap_err();
    assert!(matches!(error, Error::DamagedData(_)));
    assert!(error.next_step().contains("Repair saved data"));
}
