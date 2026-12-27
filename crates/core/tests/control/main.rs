//! Speakers, groups, playback, volume, sound and sources against the fake household: what the
//! speakers receive, and what callers get back.

#![allow(clippy::unwrap_used)]

mod playback;
mod rooms;
mod sound;
mod volume;

use std::{sync::Arc, time::Duration};

use wtfsonos_core::{
    Caller, Controller, ControllerConfig, SonosController,
    discovery::{Discovery, StaticDiscovery},
    store::Store,
    types::{Room, RoomId, System},
};
use wtfsonos_fake::FakeHousehold;

pub struct Setup {
    pub fake: FakeHousehold,
    pub controller: SonosController,
    pub store: Store,
    _folder: tempfile::TempDir,
}

pub async fn setup() -> Setup {
    setup_as(Caller::Person).await
}

pub async fn setup_as(caller: Caller) -> Setup {
    let fake = FakeHousehold::start().await;
    let addresses = fake.addresses();
    with_discovery(fake, caller, Arc::new(StaticDiscovery(addresses)))
}

pub fn with_discovery(fake: FakeHousehold, caller: Caller, discovery: Arc<dyn Discovery>) -> Setup {
    assert!(wtfsonos_core::loopback_only(), "run tests with cargo, from inside the repository");
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    let controller = SonosController::new(ControllerConfig {
        caller,
        store: store.clone(),
        discovery,
        clips: None,
        timeout: Duration::from_millis(1500),
    })
    .unwrap();
    Setup { fake, controller, store, _folder: folder }
}

impl Setup {
    pub fn room(&self, name: &str) -> RoomId {
        RoomId(self.fake.room(name))
    }

    pub async fn system(&self) -> System {
        self.controller.get_system().await.unwrap()
    }

    pub async fn read_room(&self, name: &str) -> Room {
        let id = self.room(name);
        self.system().await.rooms.into_iter().find(|r| r.id == id).unwrap()
    }

    pub fn volume(&self, room: &str) -> u8 {
        self.fake.state().primary(room).volume
    }

    pub fn set_volumes(&self, volumes: &[(&str, u8)]) {
        let mut state = self.fake.state();
        for (room, volume) in volumes {
            state.primary_mut(room).volume = *volume;
        }
    }

    /// Who is grouped with `room`, the coordinator first.
    pub fn group_of(&self, room: &str) -> Vec<String> {
        self.fake.state().grouped_with(room).into_iter().map(str::to_owned).collect()
    }

    /// Every command as "Room Action name=value …", and then forgets them.
    pub fn sent(&self) -> Vec<String> {
        let sent = self
            .fake
            .commands()
            .into_iter()
            .map(|r| {
                let args: String = r.args.iter().map(|(n, v)| format!(" {n}={v}")).collect();
                format!("{} {}{args}", r.room, r.action)
            })
            .collect();
        self.fake.forget_requests();
        sent
    }

    pub fn assert_nothing_sent(&self) {
        assert_eq!(self.sent(), Vec::<String>::new());
    }
}
