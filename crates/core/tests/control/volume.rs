//! Room and group volume, locks, and the cap on assistants.

use wtfsonos_core::{Caller, Controller, Error, types::Settings};
use wtfsonos_fake::rooms::*;

use crate::{Setup, setup, setup_as};

/// A group of three, at 10, 50 and 30.
fn grouped(s: &Setup) {
    s.fake.state().group(&[WORKSHOP, GREENHOUSE, BOATHOUSE]);
    s.set_volumes(&[(WORKSHOP, 10), (GREENHOUSE, 50), (BOATHOUSE, 30)]);
}

fn volumes(s: &Setup) -> [u8; 3] {
    [s.volume(WORKSHOP), s.volume(GREENHOUSE), s.volume(BOATHOUSE)]
}

fn locks(s: &Setup) -> Vec<u8> {
    s.store.read::<Settings>().unwrap().volume_locks.into_values().collect()
}

#[tokio::test]
async fn room_volume_and_mute() {
    let s = setup().await;
    let room = s.room(BOATHOUSE);
    assert_eq!(s.controller.set_room_volume(room.clone(), 80).await, Ok(80));
    assert_eq!(s.controller.adjust_room_volume(room.clone(), -5).await, Ok(75));
    s.controller.set_room_mute(room.clone(), true).await.unwrap();
    s.controller.set_room_mute(room.clone(), false).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            "Boathouse SetVolume Channel=Master DesiredVolume=80",
            "Boathouse SetRelativeVolume Channel=Master Adjustment=-5",
            "Boathouse SetMute Channel=Master DesiredMute=1",
            "Boathouse SetMute Channel=Master DesiredMute=0",
        ]
    );
    let over = s.controller.set_room_volume(room, 101).await;
    assert!(matches!(over, Err(Error::InvalidInput(_))));
    s.assert_nothing_sent();
}

#[tokio::test]
async fn group_volume_goes_to_the_coordinator() {
    let s = setup().await;
    grouped(&s);
    let member = s.room(GREENHOUSE);
    s.controller.begin_group_volume(member.clone()).await.unwrap();
    assert_eq!(s.controller.set_group_volume(member.clone(), 45).await, Ok(45));
    assert_eq!(volumes(&s), [15, 75, 45]);
    assert_eq!(s.controller.adjust_group_volume(member.clone(), -9).await, Ok(36));
    s.controller.set_group_mute(member, true).await.unwrap();
    assert_eq!(
        s.sent(),
        [
            "Workshop SnapshotGroupVolume",
            "Workshop SetGroupVolume DesiredVolume=45",
            "Workshop SetRelativeGroupVolume Adjustment=-9",
            "Workshop SetGroupMute DesiredMute=1",
        ]
    );
}

#[tokio::test]
async fn a_group_is_levelled() {
    let s = setup().await;
    grouped(&s);
    s.controller.level_group(s.room(BOATHOUSE), 25).await.unwrap();
    assert_eq!(volumes(&s), [25, 25, 25]);
}

#[tokio::test]
async fn a_locked_room_stays_put_inside_its_group() {
    let s = setup().await;
    grouped(&s);
    let locked = s.room(GREENHOUSE);
    s.controller.lock_room_volume(locked.clone(), Some(40)).await.unwrap();
    assert_eq!(s.volume(GREENHOUSE), 40);
    assert_eq!(s.read_room(GREENHOUSE).await.locked_volume, Some(40));

    s.controller.set_group_volume(s.room(WORKSHOP), 60).await.unwrap();
    assert_eq!(s.volume(GREENHOUSE), 40);
    s.controller.adjust_group_volume(s.room(WORKSHOP), 10).await.unwrap();
    assert_eq!(s.volume(GREENHOUSE), 40);
    s.controller.level_group(s.room(WORKSHOP), 5).await.unwrap();
    assert_eq!(volumes(&s), [5, 40, 5]);

    // Another app moves it: the poll puts it back.
    s.set_volumes(&[(GREENHOUSE, 90)]);
    let system = s.system().await;
    // History belongs to another part of the app, so its result is not looked at here.
    let _ = s.controller.maintain(&system).await;
    assert_eq!(s.volume(GREENHOUSE), 40);

    // Changing the room itself moves the lock with it.
    s.controller.set_room_volume(locked.clone(), 30).await.unwrap();
    assert_eq!(locks(&s), [30]);
    s.controller.adjust_room_volume(locked.clone(), 2).await.unwrap();
    assert_eq!(locks(&s), [32]);

    s.controller.lock_room_volume(locked, None).await.unwrap();
    assert!(locks(&s).is_empty());
}

#[tokio::test]
async fn a_lock_is_not_held_for_a_room_on_its_own() {
    let s = setup().await;
    s.controller.lock_room_volume(s.room(GREENHOUSE), Some(40)).await.unwrap();
    s.set_volumes(&[(GREENHOUSE, 55)]);
    let system = s.system().await;
    let _ = s.controller.maintain(&system).await;
    assert_eq!(s.volume(GREENHOUSE), 55);
    s.controller.set_group_volume(s.room(GREENHOUSE), 25).await.unwrap();
    assert_eq!(locks(&s), [25]);
    s.controller.level_group(s.room(GREENHOUSE), 35).await.unwrap();
    assert_eq!(locks(&s), [35]);
}

/// Every level any speaker was told.
fn levels_sent(s: &Setup) -> Vec<u8> {
    let commands = s.fake.commands();
    commands.iter().filter_map(|r| r.arg("DesiredVolume")?.parse().ok()).collect()
}

#[tokio::test]
async fn an_assistant_stays_under_the_cap_in_every_way() {
    let s = setup_as(Caller::Assistant).await;
    let room = s.room(BOATHOUSE);
    assert_eq!(s.controller.set_room_volume(room.clone(), 100).await, Ok(60));
    assert_eq!(s.controller.adjust_room_volume(room.clone(), 30).await, Ok(60));
    assert_eq!(s.controller.adjust_room_volume(room.clone(), -10).await, Ok(50));
    s.controller.lock_room_volume(room.clone(), Some(95)).await.unwrap();
    assert_eq!(locks(&s), [60], "a lock is applied later with a person's rights");
    s.controller.level_group(room, 90).await.unwrap();
    assert_eq!(s.volume(BOATHOUSE), 60);
    assert!(levels_sent(&s).iter().all(|level| *level <= 60));
}

#[tokio::test]
async fn an_assistant_moves_a_group_without_any_room_passing_the_cap() {
    let s = setup_as(Caller::Assistant).await;
    grouped(&s);
    // In proportion, the loud room would reach 100.
    assert_eq!(s.controller.set_group_volume(s.room(WORKSHOP), 60).await, Ok(46));
    assert_eq!(volumes(&s), [20, 60, 60]);
    let sent = s.sent();
    assert!(sent.iter().all(|c| !c.contains("GroupVolume")), "{sent:?}");

    assert_eq!(s.controller.adjust_group_volume(s.room(WORKSHOP), -23).await, Ok(23));
    assert_eq!(volumes(&s), [10, 30, 30]);
    assert!(s.controller.adjust_group_volume(s.room(WORKSHOP), 100).await.unwrap() <= 60);
    assert!(volumes(&s).iter().all(|v| *v <= 60));
    assert!(levels_sent(&s).iter().all(|level| *level <= 60));

    // A silent group rises evenly.
    s.set_volumes(&[(WORKSHOP, 0), (GREENHOUSE, 0), (BOATHOUSE, 0)]);
    s.controller.set_group_volume(s.room(WORKSHOP), 90).await.unwrap();
    assert_eq!(volumes(&s), [60, 60, 60]);
}

#[tokio::test]
async fn an_assistant_leaves_a_locked_room_alone() {
    let s = setup_as(Caller::Assistant).await;
    grouped(&s);
    let greenhouse = s.room(GREENHOUSE);
    s.store
        .update::<Settings>(|x| {
            x.volume_locks.insert(greenhouse, 50);
            Ok(())
        })
        .unwrap();
    s.controller.set_group_volume(s.room(WORKSHOP), 40).await.unwrap();
    assert_eq!(volumes(&s), [20, 50, 60]);
}

#[tokio::test]
async fn an_assistant_cannot_unmute_a_room_above_the_cap() {
    let s = setup_as(Caller::Assistant).await;
    grouped(&s);
    s.set_volumes(&[(WORKSHOP, 90)]);
    s.controller.set_room_mute(s.room(WORKSHOP), true).await.unwrap();
    assert_eq!(s.volume(WORKSHOP), 90, "muting changes no level");
    s.controller.set_room_mute(s.room(WORKSHOP), false).await.unwrap();
    assert_eq!(s.volume(WORKSHOP), 60);

    s.set_volumes(&[(BOATHOUSE, 80)]);
    s.controller.set_group_mute(s.room(WORKSHOP), false).await.unwrap();
    assert_eq!(volumes(&s), [60, 50, 60]);
}
