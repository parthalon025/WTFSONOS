//! Queue, saved music, alarms, presets, history and announcements against the fake household.

#![allow(clippy::unwrap_used)]

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use wtfsonos_core::{
    Caller, Controller, ControllerConfig, Error, SonosController,
    clips::{ClipHost, HostedClip},
    discovery::StaticDiscovery,
    store::Store,
    types::*,
};
use wtfsonos_fake::{Entry as FakeEntry, FakeHousehold, Fault, Group as FakeGroup, rooms::*};

const CLIP: &str = "http://127.0.0.1:9/clip.wav";

/// Counts the clips that are still being served.
#[derive(Default)]
struct Clips(Arc<AtomicUsize>);

struct Served(Arc<AtomicUsize>);

impl Drop for Served {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl ClipHost for Clips {
    async fn host(&self, _: &Announcement, _: &[SocketAddr]) -> wtfsonos_core::Result<HostedClip> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(HostedClip {
            url: CLIP.to_owned(),
            duration: Duration::from_millis(10),
            guard: Box::new(Served(self.0.clone())),
        })
    }
}

struct Setup {
    fake: FakeHousehold,
    c: SonosController,
    served: Arc<AtomicUsize>,
    _folder: tempfile::TempDir,
}

async fn setup_as(caller: Caller) -> Setup {
    assert!(wtfsonos_core::loopback_only(), "run tests with cargo, from inside the repository");
    let fake = FakeHousehold::start().await;
    let folder = tempfile::tempdir().unwrap();
    let clips = Clips::default();
    let served = clips.0.clone();
    let c = SonosController::new(ControllerConfig {
        caller,
        store: Store::new(folder.path()),
        discovery: Arc::new(StaticDiscovery(fake.addresses())),
        clips: Some(Arc::new(clips)),
        timeout: Duration::from_secs(2),
    })
    .unwrap();
    Setup { fake, c, served, _folder: folder }
}

async fn setup() -> Setup {
    setup_as(Caller::Person).await
}

impl Setup {
    fn room(&self, name: &str) -> RoomId {
        RoomId(self.fake.room(name))
    }

    fn queue(&self, room: &str) -> Vec<String> {
        self.fake.state().primary(room).queue.iter().map(|t| t.title.clone()).collect()
    }

    fn uri(&self, room: &str) -> String {
        self.fake.state().primary(room).transport.uri.clone()
    }

    /// Track number, state.
    fn at(&self, room: &str) -> (u32, &'static str) {
        let state = self.fake.state();
        let transport = &state.primary(room).transport;
        (transport.track, transport.state)
    }

    /// Takes a room out of its group, as another app would.
    fn ungroup(&self, room: &str) {
        let id = self.fake.room(room);
        let mut state = self.fake.state();
        for group in &mut state.groups {
            group.members.retain(|m| *m != id);
        }
        state.groups.retain(|g| !g.members.is_empty());
        let group = FakeGroup { id: format!("{id}:9"), coordinator: id.clone(), members: vec![id] };
        state.groups.push(group);
    }

    fn plays_queue(&self, room: &str) -> bool {
        self.fake.state().primary(room).plays_queue()
    }

    async fn queue_page(&self, room: &str) -> ItemPage {
        self.c.get_queue(self.room(room), 0, 100).await.unwrap()
    }

    async fn favorite(&self) -> Item {
        self.c.list_favorites().await.unwrap().remove(0)
    }

    async fn album(&self) -> Item {
        let albums = self.c.browse_library(Some("A:ALBUM".into()), 0, 10).await.unwrap();
        albums.items[0].clone()
    }
}

fn titles(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.title.as_str()).collect()
}

const TRACKS: [&str; 4] = ["Track 1", "Track 2", "Track 3", "Track 4"];

#[tokio::test]
async fn the_queue_is_read_in_pages_and_edited() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let page = s.c.get_queue(workshop.clone(), 1, 2).await.unwrap();
    assert_eq!(titles(&page.items), ["Track 2", "Track 3"]);
    assert_eq!((page.offset, page.total), (1, 4));
    assert_eq!(page.items[0].duration_seconds, Some(182));

    s.c.move_in_queue(workshop.clone(), 3, 1, 0, page.update_id).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 4", "Track 1", "Track 2", "Track 3"]);

    let update_id = s.queue_page(WORKSHOP).await.update_id;
    s.c.remove_from_queue(workshop.clone(), vec![3, 0, 1, 1], update_id).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 2"]);

    s.c.clear_queue(workshop, None).await.unwrap();
    assert!(s.queue(WORKSHOP).is_empty());
}

#[tokio::test]
async fn an_edit_of_a_changed_queue_is_refused() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let old = s.queue_page(WORKSHOP).await.update_id;
    s.fake.state().primary_mut(WORKSHOP).queue_update_id += 1;

    let removed = s.c.remove_from_queue(workshop.clone(), vec![0], old).await;
    assert_eq!(removed, Err(Error::ListChanged));
    assert_eq!(s.c.move_in_queue(workshop.clone(), 0, 1, 3, old).await, Err(Error::ListChanged));
    assert!(s.fake.commands().is_empty());

    let new = s.queue_page(WORKSHOP).await.update_id;
    let outside = s.c.remove_from_queue(workshop, vec![4], new).await;
    assert!(matches!(outside, Err(Error::InvalidInput(_))));
    assert_eq!(s.queue(WORKSHOP), TRACKS);
}

#[tokio::test]
async fn items_play_now_next_or_at_the_end() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let morning = s.c.list_playlists().await.unwrap().remove(0);

    s.c.play_item(workshop.clone(), morning.id.clone(), PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 1", "Track 2"]);
    assert_eq!(s.at(WORKSHOP), (1, "PLAYING"));

    let library = s.c.browse_library(Some("A:TRACKS".into()), 0, 10).await.unwrap().items;
    s.c.play_item(workshop.clone(), library[3].id.clone(), PlayMode::Next).await.unwrap();
    s.c.play_item(workshop, library[2].id.clone(), PlayMode::Add).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 1", "Track 4", "Track 2", "Track 3"]);
    assert_eq!(s.at(WORKSHOP), (1, "PLAYING"));
}

#[tokio::test]
async fn a_queue_entry_plays_until_the_queue_changes() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let third = s.queue_page(WORKSHOP).await.items[2].id.clone();
    s.c.play_item(workshop.clone(), third.clone(), PlayMode::Add).await.unwrap();
    assert_eq!(s.queue(WORKSHOP).last().unwrap(), "Track 3");

    s.c.clear_queue(workshop.clone(), None).await.unwrap();
    let gone = s.c.play_item(workshop, third, PlayMode::Replace).await;
    assert_eq!(gone, Err(Error::ItemNotFound));
}

#[tokio::test]
async fn a_refused_item_leaves_the_queue_alone() {
    let s = setup().await;
    let album = s.album().await;
    let fault = Fault::Refuses { action: "AddURIToQueue", code: 714, times: 1 };
    s.fake.break_room(WORKSHOP, fault).await;
    let played = s.c.play_item(s.room(WORKSHOP), album.id, PlayMode::Replace).await;
    assert_eq!(played, Err(Error::UnsupportedFormat));
    assert_eq!(s.queue(WORKSHOP), TRACKS);
}

#[tokio::test]
async fn a_grouped_room_adds_to_the_groups_queue_and_stays_grouped() {
    let s = setup().await;
    // Read before another app groups the rooms.
    assert_eq!(s.queue_page(BOATHOUSE).await.total, 0);
    s.fake.state().group(&[WORKSHOP, BOATHOUSE]);
    assert_eq!(s.queue_page(BOATHOUSE).await.total, 4);
    let album = s.album().await;
    s.c.play_item(s.room(BOATHOUSE), album.id, PlayMode::Add).await.unwrap();
    assert_eq!(s.queue(WORKSHOP).len(), 8);
    s.c.play_queue_position(s.room(BOATHOUSE), 3, None).await.unwrap();
    assert_eq!(s.at(WORKSHOP), (4, "PLAYING"));
    assert_eq!(s.fake.state().grouped_with(BOATHOUSE), [WORKSHOP, BOATHOUSE]);
}

#[tokio::test]
async fn radio_plays_directly_and_the_queue_is_returned_to() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let station = s.favorite().await;
    assert_eq!(station.kind, ItemKind::Station);
    let added = s.c.play_item(workshop.clone(), station.id.clone(), PlayMode::Add).await;
    assert!(matches!(added, Err(Error::InvalidInput(_))));

    s.c.play_item(workshop.clone(), station.id, PlayMode::Replace).await.unwrap();
    assert!(s.uri(WORKSHOP).starts_with("x-rincon-mp3radio:"));
    assert_eq!(s.queue(WORKSHOP), TRACKS);

    // The workshop was at the second track.
    s.c.switch_source(workshop.clone(), SourceChoice::Queue).await.unwrap();
    assert!(s.plays_queue(WORKSHOP));
    assert_eq!(s.at(WORKSHOP), (2, "PLAYING"));
    // Choosing the queue when it is already the source only starts it.
    s.fake.forget_requests();
    s.c.switch_source(workshop, SourceChoice::Queue).await.unwrap();
    let sent: Vec<_> = s.fake.commands().into_iter().map(|r| r.action).collect();
    assert_eq!(sent, ["Play"]);
}

#[tokio::test]
async fn playlists_are_made_filled_edited_and_deleted() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let saved = s.c.save_queue_as_playlist(workshop.clone(), " Evening ".into()).await.unwrap();
    assert_eq!(saved.playlist.title, "Evening");
    let playlist = s.c.create_playlist("Rock & <Roll>".into()).await.unwrap();
    let album = s.album().await;
    s.c.add_to_playlist(playlist.id.clone(), album.id).await.unwrap();

    let page = s.c.get_playlist(playlist.id.clone(), 0, 100).await.unwrap();
    assert_eq!(titles(&page.items), TRACKS);
    s.c.move_in_playlist(playlist.id.clone(), 0, 3, page.update_id).await.unwrap();
    let stale = s.c.remove_from_playlist(playlist.id.clone(), vec![0], page.update_id).await;
    assert_eq!(stale, Err(Error::ListChanged));
    let page = s.c.get_playlist(playlist.id.clone(), 0, 100).await.unwrap();
    assert_eq!(titles(&page.items), ["Track 2", "Track 3", "Track 4", "Track 1"]);
    s.c.remove_from_playlist(playlist.id.clone(), vec![2, 0], page.update_id).await.unwrap();

    let page = s.c.get_playlist(playlist.id.clone(), 0, 100).await.unwrap();
    assert_eq!(titles(&page.items), ["Track 3", "Track 1"]);
    s.c.play_item(workshop, page.items[1].id.clone(), PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Track 1"]);

    s.c.rename_playlist(playlist.id.clone(), "Night".into()).await.unwrap();
    let lists = s.c.list_playlists().await.unwrap();
    assert_eq!(titles(&lists), ["Morning", "Evening", "Night"]);
    s.c.delete_playlist(playlist.id).await.unwrap();
    s.c.delete_playlist(saved.playlist.id).await.unwrap();
    assert_eq!(titles(&s.c.list_playlists().await.unwrap()), ["Morning"]);
}

#[tokio::test]
async fn deleting_cannot_reach_another_list() {
    let s = setup().await;
    for id in ["FV:2/1", "R:0/0/1", "S://nas/music", "A:ALBUM", "SQ:", "SQ:1/1"] {
        let id = ItemId::from(id);
        assert_eq!(s.c.delete_playlist(id).await, Err(Error::ItemNotFound));
    }
    for id in ["SQ:1", "R:0/0/1", "A:ALBUM"] {
        assert_eq!(s.c.remove_favorite(id.into()).await, Err(Error::ItemNotFound));
        assert_eq!(s.c.remove_library_share(id.into()).await, Err(Error::ItemNotFound));
    }
    assert_eq!(s.c.remove_radio_station("SQ:1".into()).await, Err(Error::ItemNotFound));
    assert!(s.fake.commands().is_empty());
}

#[tokio::test]
async fn an_id_cannot_carry_an_address() {
    let s = setup().await;
    for id in [
        "x-rincon-mp3radio://example.com/stream",
        "http://example.com/a.mp3",
        "h:0000000000000000",
        "q:nowhere:0:0000000000000000",
        "p:FV:2:0:0000000000000000",
        "FV:2/99",
        "A:ALBUM",
    ] {
        let played = s.c.play_item(s.room(WORKSHOP), id.into(), PlayMode::Replace).await;
        assert!(played.is_err(), "{id}");
    }
    assert!(s.fake.commands().is_empty());
}

#[tokio::test]
async fn favorites_are_added_ordered_and_removed() {
    let s = setup().await;
    let station = s.favorite().await;
    let album = s.album().await;
    assert!(!album.favoritable);
    // Albums and radio stations are not confirmed as favorites on real speakers.
    for refused in [album.id, station.id.clone()] {
        let added = s.c.add_favorite(refused).await;
        assert!(matches!(added, Err(Error::InvalidInput(_))), "{added:?}");
    }
    let morning = s.c.list_playlists().await.unwrap().remove(0);
    assert!(morning.favoritable);
    s.c.add_favorite(morning.id.clone()).await.unwrap();
    s.c.add_favorite(morning.id).await.unwrap();
    let listed = s.c.list_favorites().await.unwrap();
    assert_eq!(titles(&listed), ["Placeholder Radio", "Morning"]);
    assert!(listed[1].playable);
    assert_eq!(listed[1].kind, ItemKind::Playlist);
    let sent = s.fake.commands();
    assert_eq!(sent.len(), 1, "a favorite is added once");
    assert!(sent[0].arg("Elements").unwrap().contains("instantPlay"));

    s.c.set_favorite_order(vec![listed[1].id.clone()]).await.unwrap();
    let ordered = s.c.list_favorites().await.unwrap();
    assert_eq!(titles(&ordered), ["Morning", "Placeholder Radio"]);

    s.c.play_item(s.room(BOATHOUSE), ordered[0].id.clone(), PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(BOATHOUSE), ["Track 1", "Track 2"]);

    s.c.remove_favorite(station.id).await.unwrap();
    assert_eq!(titles(&s.c.list_favorites().await.unwrap()), ["Morning"]);
}

#[tokio::test]
async fn what_is_playing_can_be_made_a_favorite() {
    let s = setup().await;
    // A file of the library is not confirmed as a favorite on real speakers.
    let local = s.c.add_playing_to_favorites(s.room(WORKSHOP)).await;
    assert!(matches!(local, Err(Error::InvalidInput(_))));
    s.fake.state().primary_mut(WORKSHOP).queue[1] = apple_song(7);
    s.c.add_playing_to_favorites(s.room(WORKSHOP)).await.unwrap();
    let listed = s.c.list_favorites().await.unwrap();
    assert_eq!(titles(&listed), ["Placeholder Radio", "Song 7"]);

    let nothing = s.c.add_playing_to_favorites(s.room(BOATHOUSE)).await;
    assert!(matches!(nothing, Err(Error::InvalidInput(_))));
}

/// A song of Apple Music as a queue holds it: no account, and an address that names the service.
fn apple_song(number: u32) -> FakeEntry {
    FakeEntry {
        id: format!("Q:0/{number}"),
        parent: "Q:0".to_owned(),
        title: format!("Song {number}"),
        class: "object.item.audioItem.musicTrack".to_owned(),
        uri: Some(format!("x-sonos-http:song%3a{number}.mp4?sid=204&flags=8232&sn=3")),
        ..FakeEntry::default()
    }
}

impl Setup {
    /// Turns shuffle on for a room's queue, as another app would.
    fn shuffle(&self, room: &str) {
        self.fake.state().primary_mut(room).transport.play_mode = "SHUFFLE_NOREPEAT".to_owned();
    }

    /// The song the room's queue is at.
    fn current(&self, room: &str) -> String {
        let state = self.fake.state();
        let player = state.primary(room);
        let index = usize::try_from(player.transport.track).unwrap() - 1;
        player.queue[index].title.clone()
    }
}

/// A queue of five songs of which the third plays, and a playlist of two more.
async fn shuffled_queue() -> (Setup, ItemId) {
    let s = setup().await;
    {
        let mut state = s.fake.state();
        let player = state.primary_mut(WORKSHOP);
        player.queue = (1..=5).map(apple_song).collect();
        player.transport.track = 3;
        let extra = |n: u32| FakeEntry {
            id: format!("SQ:1/{n}"),
            parent: "SQ:1".to_owned(),
            ..apple_song(10 + n)
        };
        state.entries.retain(|e| e.parent != "SQ:1");
        state.entries.extend([extra(1), extra(2)]);
    }
    s.shuffle(WORKSHOP);
    (s, "SQ:1".into())
}

#[tokio::test]
async fn play_next_in_shuffle_mode_follows_the_current_song() {
    let (s, playlist) = shuffled_queue().await;
    s.c.play_item(s.room(WORKSHOP), playlist, PlayMode::Next).await.unwrap();
    let queue = s.queue(WORKSHOP);
    assert_eq!(s.current(WORKSHOP), "Song 3");
    let at = queue.iter().position(|title| title == "Song 3").unwrap();
    let mut next = queue[at + 1..at + 3].to_vec();
    next.sort();
    assert_eq!(next, ["Song 11", "Song 12"], "{queue:?}");
    let old: Vec<_> = queue.iter().filter(|t| !next.contains(t)).collect();
    assert_eq!(old, ["Song 1", "Song 2", "Song 3", "Song 4", "Song 5"]);
}

#[tokio::test]
async fn replacing_a_shuffled_queue_removes_the_old_songs_only() {
    let (s, playlist) = shuffled_queue().await;
    s.c.play_item(s.room(WORKSHOP), playlist, PlayMode::Replace).await.unwrap();
    let mut queue = s.queue(WORKSHOP);
    queue.sort();
    assert_eq!(queue, ["Song 11", "Song 12"]);
    assert_eq!(s.at(WORKSHOP), (1, "PLAYING"));
}

#[tokio::test]
async fn an_addition_behind_the_radio_keeps_the_song_to_return_to() {
    let (s, playlist) = shuffled_queue().await;
    let station = s.favorite().await;
    s.c.play_item(s.room(WORKSHOP), station.id, PlayMode::Replace).await.unwrap();
    // The pretend speaker forgets the play mode with the queue; a real one can be in shuffle.
    s.shuffle(WORKSHOP);
    s.c.play_item(s.room(WORKSHOP), playlist, PlayMode::Add).await.unwrap();
    s.c.switch_source(s.room(WORKSHOP), SourceChoice::Queue).await.unwrap();
    assert_eq!(s.current(WORKSHOP), "Song 3");
}

#[tokio::test]
async fn a_room_is_put_back_on_the_same_song_after_additions() {
    let (s, playlist) = shuffled_queue().await;
    s.fake.state().primary_mut(WORKSHOP).queue[2].duration = Some("0:03:00".into());
    let before = s.c.capture_playback(s.room(WORKSHOP)).await.unwrap();
    s.c.play_item(s.room(WORKSHOP), playlist, PlayMode::Add).await.unwrap();
    s.fake.state().primary_mut(WORKSHOP).transport.track = 1;
    s.c.restore_playback(before).await.unwrap();
    assert_eq!(s.current(WORKSHOP), "Song 3");
    assert_eq!(s.fake.state().primary(WORKSHOP).transport.seconds, 65);
}

#[tokio::test]
async fn a_preset_without_shuffle_plays_its_playlist_in_order() {
    let (s, playlist) = shuffled_queue().await;
    let item = PresetItem { id: playlist, title: "Morning".into(), shuffle: false };
    let rooms = vec![in_preset(s.room(WORKSHOP), None)];
    let contents = PresetContents { item: Some(item), ..preset(rooms) };
    let saved = s.c.save_preset(None, contents).await.unwrap();
    s.c.apply_preset(saved.id).await.unwrap();
    assert_eq!(s.queue(WORKSHOP), ["Song 11", "Song 12"]);
    assert_eq!(s.fake.state().primary(WORKSHOP).transport.play_mode, "NORMAL");
}

#[tokio::test]
async fn a_queue_id_still_names_its_song_under_another_address() {
    let (s, _) = shuffled_queue().await;
    let second = s.queue_page(WORKSHOP).await.items[1].clone();
    s.fake.state().primary_mut(WORKSHOP).queue[1].uri =
        Some("x-sonosapi-hls-static:song%3a2?sid=204&flags=8232&sn=3".into());
    s.c.play_item(s.room(BOATHOUSE), second.id, PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(BOATHOUSE), ["Song 2"]);
}

#[tokio::test]
async fn a_jump_in_a_changed_queue_is_refused() {
    let (s, playlist) = shuffled_queue().await;
    let read = s.queue_page(WORKSHOP).await.update_id;
    s.c.play_item(s.room(WORKSHOP), playlist, PlayMode::Add).await.unwrap();
    let jumped = s.c.play_queue_position(s.room(WORKSHOP), 0, Some(read)).await;
    assert_eq!(jumped, Err(Error::ListChanged));
}

#[tokio::test]
async fn saving_the_queue_says_how_many_songs_were_left_out() {
    let s = setup().await;
    s.fake.state().save_drops = 1;
    let saved = s.c.save_queue_as_playlist(s.room(WORKSHOP), "Kept".into()).await.unwrap();
    assert_eq!((saved.queued, saved.saved), (4, Some(3)));
    // Nothing relied on the playlist: the queue has every song.
    assert_eq!(s.queue(WORKSHOP), TRACKS);
}

/// The metadata that real speakers accepted for a song of Apple Music.
#[tokio::test]
async fn a_song_of_apple_music_becomes_a_favorite_with_its_account() {
    let (s, _) = shuffled_queue().await;
    let second = s.queue_page(WORKSHOP).await.items[1].clone();
    assert!(second.favoritable);
    s.c.add_favorite(second.id).await.unwrap();
    let elements = s.fake.commands()[0].arg("Elements").unwrap().to_owned();
    assert!(elements.contains("item id=&quot;10032020song%3a2&quot;"), "{elements}");
    assert!(elements.contains("SA_RINCON52231_X_#Svc52231-0-Token"), "{elements}");
    let favorite = s.c.list_favorites().await.unwrap().remove(1);
    assert_eq!((favorite.title.as_str(), favorite.kind), ("Song 2", ItemKind::Track));
    s.c.play_item(s.room(BOATHOUSE), favorite.id, PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(BOATHOUSE).len(), 1);
}

#[tokio::test]
async fn a_favorite_the_speakers_list_late_is_shown_at_once_and_added_once() {
    let s = setup().await;
    s.fake.state().favorite_lag = 1000;
    let added = s.c.add_favorite("SQ:1".into()).await;
    assert_eq!(added, Err(Error::FavoritesNotUpdated));
    let listed = s.c.list_favorites().await.unwrap();
    assert_eq!(titles(&listed), ["Placeholder Radio", "Morning"]);
    let again = s.c.add_favorite("SQ:1".into()).await;
    assert_eq!(again, Err(Error::FavoritesNotUpdated));
    let creates = s.fake.commands().iter().filter(|r| r.action == "CreateObject").count();
    assert_eq!(creates, 1);
    s.c.play_item(s.room(BOATHOUSE), listed[1].id.clone(), PlayMode::Replace).await.unwrap();

    let removed = s.c.remove_favorite("FV:2/1".into()).await;
    assert_eq!(removed, Err(Error::FavoritesNotUpdated));
    assert_eq!(titles(&s.c.list_favorites().await.unwrap()), ["Morning"]);
}

#[tokio::test]
async fn a_favorite_change_is_waited_for() {
    let s = setup().await;
    s.fake.state().favorite_lag = 5;
    s.c.add_favorite("SQ:1".into()).await.unwrap();
    assert!(s.fake.state().unlisted.is_empty(), "it returned before the speakers listed it");
    s.c.remove_favorite("FV:2/1".into()).await.unwrap();
    assert!(s.fake.state().unlisted.is_empty());
    assert_eq!(titles(&s.c.list_favorites().await.unwrap()), ["Morning"]);
}

#[tokio::test]
async fn radio_stations_are_added_and_removed() {
    let s = setup().await;
    for url in ["file:///c:/x", "https://", "http://a b", "example.com"] {
        let added = s.c.add_radio_station("Bad".into(), url.into()).await;
        assert!(matches!(added, Err(Error::InvalidInput(_))), "{url}");
    }
    let url = "https://radio.example.com/new?a=1&b=2";
    s.c.add_radio_station("New FM".into(), url.into()).await.unwrap();
    let stations = s.c.list_radio_stations().await.unwrap();
    assert_eq!(titles(&stations), ["Example FM", "New FM"]);

    s.c.play_item(s.room(BOATHOUSE), stations[1].id.clone(), PlayMode::Replace).await.unwrap();
    assert_eq!(s.uri(BOATHOUSE), "x-rincon-mp3radio://radio.example.com/new?a=1&b=2");
    s.c.remove_radio_station(stations[1].id.clone()).await.unwrap();
    assert_eq!(titles(&s.c.list_radio_stations().await.unwrap()), ["Example FM"]);
}

#[tokio::test]
async fn the_library_is_browsed_searched_and_reindexed() {
    let s = setup().await;
    let top = s.c.browse_library(None, 0, 100).await.unwrap();
    assert!(top.items.iter().all(|i| i.container && !i.playable), "{:?}", top.items);
    let album = s.album().await;
    assert!(album.container && album.playable);
    let inside = s.c.browse_library(Some(album.id), 1, 2).await.unwrap();
    assert_eq!(titles(&inside.items), ["Track 2", "Track 3"]);
    assert_eq!(inside.total, 4);

    let search = |words: &str| s.c.search_library(LibraryCategory::Albums, words.to_owned(), 0, 10);
    assert_eq!(titles(&search("test & measure").await.unwrap().items), ["Test & Measure"]);
    assert!(search("nothing").await.unwrap().items.is_empty());
    search("Test & Measure").await.unwrap();
    assert_eq!(s.c.list_recent_searches().await.unwrap(), ["Test & Measure", "nothing"]);

    let letters = s.c.get_library_index("A:TRACKS".into()).await.unwrap();
    assert_eq!(letters, [IndexEntry { label: "T".to_owned(), offset: 0 }]);

    let status = s.c.get_library_status().await.unwrap();
    assert!(!status.indexing);
    assert_eq!(status.shares[0].path, "//nas/music");
    s.c.reindex_library().await.unwrap();
    assert!(s.c.get_library_status().await.unwrap().indexing);
    s.c.remove_library_share(status.shares[0].id.clone()).await.unwrap();
    assert!(s.c.get_library_status().await.unwrap().shares.is_empty());
}

#[tokio::test]
async fn a_share_link_plays_when_its_service_is_linked() {
    let s = setup().await;
    let spotify = "https://open.spotify.com/track/4uLU6hMC?si=1";
    let link = s.c.inspect_share_link(spotify.into()).await.unwrap();
    let expected =
        ShareLink { service: MusicService::Spotify, kind: ItemKind::Track, offered: true };
    assert_eq!(link, expected);

    s.c.play_share_link(s.room(BOATHOUSE), spotify.into(), PlayMode::Replace).await.unwrap();
    let sent = s.fake.commands();
    assert_eq!(sent[0].arg("EnqueuedURI"), Some("spotify%3atrack%3a4uLU6hMC"));
    assert!(sent[0].arg("EnqueuedURIMetaData").unwrap().contains("SA_RINCON2311_"));
    assert_eq!(s.at(BOATHOUSE), (1, "PLAYING"));
}

#[tokio::test]
async fn a_share_link_of_a_service_that_is_not_linked_says_so() {
    let s = setup().await;
    let apple = "https://music.apple.com/us/album/name/217502930";
    assert!(!s.c.inspect_share_link(apple.into()).await.unwrap().offered);
    let played = s.c.play_share_link(s.room(WORKSHOP), apple.into(), PlayMode::Replace).await;
    let not_linked = |name: &str| Error::ServiceNotLinked { service: name.to_owned() };
    assert_eq!(played, Err(not_linked("Apple Music")));
    assert!(s.fake.commands().is_empty());

    // Offered, but the speaker refuses it: nobody has signed in.
    let fault = Fault::Refuses { action: "AddURIToQueue", code: 800, times: 1 };
    s.fake.break_room(WORKSHOP, fault).await;
    let spotify = "spotify:album:1DFix".to_owned();
    let played = s.c.play_share_link(s.room(WORKSHOP), spotify, PlayMode::Replace).await;
    assert_eq!(played, Err(not_linked("Spotify")));
    assert_eq!(s.queue(WORKSHOP), TRACKS);
}

fn alarm(room: RoomId) -> AlarmSettings {
    AlarmSettings {
        room,
        enabled: true,
        time: "07:30".into(),
        recurrence: Recurrence::Days { days: vec![6, 0, 6] },
        duration_minutes: Some(90),
        volume: 25,
        item: None,
        shuffle: true,
        repeat: RepeatMode::Off,
        include_grouped_rooms: true,
    }
}

#[tokio::test]
async fn alarms_are_created_changed_and_deleted() {
    let s = setup().await;
    let created = s.c.create_alarm(alarm(s.room(WORKSHOP))).await.unwrap();
    assert_eq!(created.sound_title, "Sonos chime");
    let days = Recurrence::Days { days: vec![0, 6] };
    assert_eq!(created.settings, AlarmSettings { recurrence: days, ..alarm(s.room(WORKSHOP)) });
    let sent = s.fake.commands().remove(0);
    assert_eq!(sent.arg("StartLocalTime"), Some("07:30:00"));
    assert_eq!(sent.arg("Duration"), Some("01:30:00"));
    assert_eq!(sent.arg("Recurrence"), Some("ON_06"));
    assert_eq!(sent.arg("PlayMode"), Some("SHUFFLE_NOREPEAT"));
    assert_eq!(sent.arg("ProgramURI"), Some("x-rincon-buzzer:0"));

    let again = s.c.create_alarm(alarm(s.room(WORKSHOP))).await;
    assert!(matches!(again, Err(Error::InvalidInput(_))));

    let station = s.favorite().await;
    let with_radio = AlarmSettings { item: Some(station.id), ..created.settings.clone() };
    let updated = s.c.update_alarm(created.id.clone(), with_radio).await.unwrap();
    assert_eq!(updated.sound_title, "Placeholder Radio");
    // Saving it as listed keeps its sound.
    let later = AlarmSettings { time: "08:00".into(), ..updated.settings };
    let later = s.c.update_alarm(updated.id, later).await.unwrap();
    assert_eq!(later.sound_title, "Placeholder Radio");

    s.c.set_alarm_enabled(created.id.clone(), false).await.unwrap();
    let listed = s.c.list_alarms().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0],
        Alarm { settings: AlarmSettings { enabled: false, ..later.settings.clone() }, ..later }
    );

    s.c.delete_alarm(created.id.clone()).await.unwrap();
    assert!(s.c.list_alarms().await.unwrap().is_empty());
    assert_eq!(s.c.delete_alarm(created.id).await, Err(Error::ItemNotFound));
}

#[tokio::test]
async fn a_list_longer_than_one_answer_is_read_to_the_end() {
    let s = setup().await;
    {
        let mut state = s.fake.state();
        let queue = &mut state.primary_mut(WORKSHOP).queue;
        let track = queue[0].clone();
        queue.clear();
        queue.extend((1..=2300).map(|n| FakeEntry { title: format!("Long {n}"), ..track.clone() }));
    }
    let page = s.c.get_queue(s.room(WORKSHOP), 100, 2100).await.unwrap();
    assert_eq!((page.offset, page.total, page.items.len()), (100, 2300, 2100));
    assert_eq!(titles(&page.items[..1]), ["Long 101"]);
    assert_eq!(titles(&page.items[2099..]), ["Long 2200"]);
    let end = s.c.get_queue(s.room(WORKSHOP), 1200, 5000).await.unwrap();
    assert_eq!((end.items.len(), end.items[1099].title.as_str()), (1100, "Long 2300"));
}

#[tokio::test]
async fn an_impossible_alarm_is_not_sent() {
    let s = setup().await;
    let good = alarm(s.room(WORKSHOP));
    for bad in [
        AlarmSettings { time: "24:00".into(), ..good.clone() },
        AlarmSettings { time: "7:30".into(), ..good.clone() },
        AlarmSettings { recurrence: Recurrence::Days { days: vec![7] }, ..good.clone() },
        AlarmSettings { recurrence: Recurrence::Days { days: vec![] }, ..good.clone() },
        AlarmSettings { volume: 101, ..good.clone() },
        AlarmSettings { duration_minutes: Some(0), ..good.clone() },
    ] {
        assert!(matches!(s.c.create_alarm(bad).await, Err(Error::InvalidInput(_))));
    }
    assert!(s.fake.commands().is_empty());
}

#[tokio::test]
async fn an_assistants_alarm_is_capped() {
    let s = setup_as(Caller::Assistant).await;
    let loud = AlarmSettings { volume: 95, ..alarm(s.room(WORKSHOP)) };
    assert_eq!(s.c.create_alarm(loud).await.unwrap().settings.volume, 60);
}

#[tokio::test]
async fn an_assistant_keeps_the_level_a_person_gave_an_alarm() {
    let s = setup_as(Caller::Assistant).await;
    let loud = s.c.create_alarm(alarm(s.room(WORKSHOP))).await.unwrap();
    s.fake.state().alarms.iter_mut().for_each(|a| {
        a.fields.insert("Volume".to_owned(), "85".to_owned());
    });
    let volume = async || {
        let alarms = s.c.list_alarms().await.unwrap();
        alarms.into_iter().find(|a| a.id == loud.id).unwrap().settings.volume
    };
    s.c.set_alarm_enabled(loud.id.clone(), false).await.unwrap();
    assert_eq!(volume().await, 85);

    let settings = AlarmSettings { volume: 85, ..alarm(s.room(WORKSHOP)) };
    let shorter = AlarmSettings { duration_minutes: Some(20), ..settings };
    s.c.update_alarm(loud.id.clone(), shorter).await.unwrap();
    assert_eq!(volume().await, 85);
}

/// Otherwise an assistant could have any room play anything at that level a minute from now.
#[tokio::test]
async fn the_level_a_person_gave_an_alarm_is_no_pass_to_another_alarm() {
    let s = setup_as(Caller::Assistant).await;
    let loud = s.c.create_alarm(alarm(s.room(WORKSHOP))).await.unwrap();
    let station = s.favorite().await.id;
    let settings = AlarmSettings { volume: 85, ..alarm(s.room(WORKSHOP)) };
    let changed = [
        AlarmSettings { time: "09:15".into(), ..settings.clone() },
        AlarmSettings { recurrence: Recurrence::Daily, ..settings.clone() },
        AlarmSettings { item: Some(station), ..settings.clone() },
        AlarmSettings { repeat: RepeatMode::All, ..settings.clone() },
        AlarmSettings { room: s.room(BOATHOUSE), ..settings.clone() },
        AlarmSettings { include_grouped_rooms: false, ..settings.clone() },
        AlarmSettings { volume: 90, ..settings },
    ];
    let as_a_person_left_it = s.fake.state().alarms.clone();
    for change in changed {
        s.fake.state().alarms.clone_from(&as_a_person_left_it);
        s.fake.state().alarms[0].fields.insert("Volume".to_owned(), "85".to_owned());
        let saved = s.c.update_alarm(loud.id.clone(), change.clone()).await.unwrap();
        assert_eq!(saved.settings.volume, 60, "{change:?}");
    }
}

#[tokio::test]
async fn the_clock_is_read_and_set_and_an_alarm_snoozed() {
    let s = setup().await;
    let clock = s.c.get_clock().await.unwrap();
    assert!(!clock.twenty_four_hour);
    let changed = Clock {
        time_zone: 3,
        adjust_for_daylight_saving: false,
        twenty_four_hour: true,
        date_order: DateOrder::DayMonthYear,
    };
    s.c.set_clock(changed.clone()).await.unwrap();
    assert_eq!(s.c.get_clock().await.unwrap(), changed);

    let silent = s.c.snooze_alarm(s.room(WORKSHOP), 10).await;
    assert!(matches!(silent, Err(Error::InvalidInput(_))));
    s.fake.state().primary_mut(WORKSHOP).transport.state = "PLAYING";
    s.fake.forget_requests();
    s.c.snooze_alarm(s.room(WORKSHOP), 10).await.unwrap();
    assert_eq!(s.fake.commands()[0].arg("Duration"), Some("00:10:00"));
}

fn playing(room: RoomId, source: Source, title: &str, place: Option<u32>) -> System {
    let playback = Playback {
        state: PlaybackState::Playing,
        source,
        track: Some(Track { title: title.to_owned(), ..Track::default() }),
        queue_position: place,
        ..Playback::default()
    };
    let group = Group {
        id: GroupId("group".into()),
        coordinator: room.clone(),
        members: vec![room],
        volume: 20,
        muted: false,
        playback,
    };
    System { groups: vec![group], ..System::default() }
}

impl Setup {
    async fn poll(&self, system: &System) {
        // Locked volumes belong to another part, which may report its own failure.
        let _ = self.c.maintain(system).await;
    }

    async fn played(&self) -> Vec<String> {
        let entries = self.c.list_recently_played().await.unwrap();
        entries.into_iter().map(|e| e.item.title).collect()
    }
}

#[tokio::test]
async fn what_is_played_is_remembered_once_and_can_be_played_again() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    let track = playing(workshop.clone(), Source::Queue, "Track 2", Some(2));
    s.poll(&track).await;
    s.fake.forget_requests();
    s.poll(&track).await;
    assert!(s.fake.requests().is_empty(), "nothing new, so nothing is asked");

    let station = s.favorite().await;
    s.c.play_item(workshop.clone(), station.id, PlayMode::Replace).await.unwrap();
    let radio = Source::Radio { name: Some("Placeholder Radio".into()) };
    s.poll(&playing(workshop, radio, "A song", None)).await;
    assert_eq!(s.played().await, ["Placeholder Radio", "Track 2"]);

    let entries = s.c.list_recently_played().await.unwrap();
    assert_eq!(entries[0].item.kind, ItemKind::Station);
    assert_eq!(entries[1].item.subtitle.as_deref(), Some("The Placeholders"));
    let boathouse = s.room(BOATHOUSE);
    s.c.play_item(boathouse.clone(), entries[1].item.id.clone(), PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(BOATHOUSE), ["Track 2"]);
    s.c.play_item(boathouse, entries[0].item.id.clone(), PlayMode::Replace).await.unwrap();
    assert!(s.uri(BOATHOUSE).starts_with("x-rincon-mp3radio:"));

    s.c.clear_history().await.unwrap();
    assert!(s.played().await.is_empty());
}

#[tokio::test]
async fn the_queue_place_seen_by_a_poll_is_returned_to() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    s.poll(&playing(workshop.clone(), Source::Queue, "Track 3", Some(3))).await;
    // Another app switches to the TV or a station.
    s.fake.state().primary_mut(WORKSHOP).transport.uri = "x-rincon-mp3radio://a".into();
    s.c.switch_source(workshop, SourceChoice::Queue).await.unwrap();
    assert_eq!(s.at(WORKSHOP).0, 3);
}

#[tokio::test]
async fn a_room_is_put_back_as_it_was() {
    let s = setup().await;
    let workshop = s.room(WORKSHOP);
    s.fake.state().primary_mut(WORKSHOP).transport.state = "PLAYING";
    let before = s.fake.state().primary(WORKSHOP).transport.clone();
    let snapshot = s.c.capture_playback(workshop.clone()).await.unwrap();
    assert!(s.fake.commands().is_empty());

    let station = s.favorite().await;
    s.c.play_item(workshop, station.id, PlayMode::Replace).await.unwrap();
    s.fake.state().primary_mut(WORKSHOP).volume = 55;
    s.fake.state().primary_mut(WORKSHOP).muted = true;
    s.c.restore_playback(snapshot).await.unwrap();

    assert_eq!(s.fake.state().primary(WORKSHOP).transport, before);
    let state = s.fake.state();
    let player = state.primary(WORKSHOP);
    assert_eq!((player.volume, player.muted), (20, false));
}

#[tokio::test]
async fn a_grouped_room_is_put_back_in_its_group() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, BOATHOUSE]);
    let snapshot = s.c.capture_playback(s.room(BOATHOUSE)).await.unwrap();
    let station = s.favorite().await;
    s.ungroup(BOATHOUSE);
    s.c.play_item(s.room(BOATHOUSE), station.id, PlayMode::Replace).await.unwrap();
    s.c.restore_playback(snapshot).await.unwrap();
    assert_eq!(s.fake.state().grouped_with(WORKSHOP), [WORKSHOP, BOATHOUSE]);
}

impl Setup {
    async fn announce(&self, rooms: &[&str], volume: Option<u8>) -> wtfsonos_core::Result<()> {
        let rooms = rooms.iter().map(|r| self.room(r)).collect();
        self.c.announce(rooms, Announcement::Text { text: "Dinner".into() }, volume).await
    }

    /// Rooms that were given the clip to play.
    fn given_clip(&self) -> Vec<String> {
        let sent = self.fake.commands();
        let clips = sent.iter().filter(|r| r.arg("CurrentURI") == Some(CLIP));
        clips.map(|r| r.room.clone()).collect()
    }

    /// Every level a room was set to, in order.
    fn set_volumes(&self, room: &str) -> Vec<String> {
        let sent = self.fake.commands();
        let volumes = sent.iter().filter(|r| r.room == room && r.action == "SetVolume");
        volumes.filter_map(|r| r.arg("DesiredVolume").map(str::to_owned)).collect()
    }
}

#[tokio::test]
async fn an_announcement_is_heard_and_the_music_resumes() {
    let s = setup().await;
    s.fake.state().primary_mut(WORKSHOP).transport.state = "PLAYING";
    let before = s.fake.state().primary(WORKSHOP).transport.clone();
    s.announce(&[WORKSHOP], Some(45)).await.unwrap();

    assert_eq!(s.given_clip(), [WORKSHOP]);
    assert_eq!(s.set_volumes(WORKSHOP), ["45", "20"]);
    assert_eq!(s.fake.state().primary(WORKSHOP).transport, before);
    assert_eq!(s.served.load(Ordering::SeqCst), 0, "the clip is no longer served");
}

#[tokio::test]
async fn rooms_that_were_not_asked_for_do_not_hear_it() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, BOATHOUSE, LIGHTHOUSE]);
    s.fake.state().primary_mut(WORKSHOP).transport.state = "PLAYING";
    s.announce(&[WORKSHOP, LIGHTHOUSE], None).await.unwrap();

    assert_eq!(s.given_clip(), [WORKSHOP]);
    let sent = s.fake.commands();
    let left: Vec<_> =
        sent.iter().filter(|r| r.action == "BecomeCoordinatorOfStandaloneGroup").collect();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].room, BOATHOUSE);
    assert_eq!(s.at(WORKSHOP), (2, "PLAYING"));
    let mut grouped = s.fake.state().grouped_with(WORKSHOP).join(",");
    for room in [WORKSHOP, BOATHOUSE, LIGHTHOUSE] {
        assert!(grouped.contains(room), "{grouped}");
    }

    // A member alone steps out, hears it, and joins again.
    s.fake.forget_requests();
    s.announce(&[BOATHOUSE], None).await.unwrap();
    assert_eq!(s.given_clip(), [BOATHOUSE]);
    grouped = s.fake.state().grouped_with(WORKSHOP).join(",");
    assert!(grouped.contains(BOATHOUSE), "{grouped}");
}

#[tokio::test]
async fn an_assistants_announcement_is_capped() {
    let s = setup_as(Caller::Assistant).await;
    s.fake.state().primary_mut(BOATHOUSE).volume = 80;
    s.announce(&[BOATHOUSE], None).await.unwrap();
    assert_eq!(s.set_volumes(BOATHOUSE), ["60", "80"], "a person had set the 80");
    assert_eq!(s.fake.state().primary(BOATHOUSE).volume, 80);
}

/// The clip lasts most of a second.
const DURING_THE_CLIP: Duration = Duration::from_millis(400);

#[tokio::test]
async fn what_a_person_chooses_during_an_announcement_stays() {
    for item in ["SQ:1", "FV:2/1"] {
        let s = setup().await;
        s.fake.state().primary_mut(WORKSHOP).transport.track = 4;
        let (said, chosen) = tokio::join!(s.announce(&[WORKSHOP], Some(45)), async {
            tokio::time::sleep(DURING_THE_CLIP).await;
            assert_eq!(s.uri(WORKSHOP), CLIP);
            s.c.play_item(s.room(WORKSHOP), item.into(), PlayMode::Replace).await
        });
        said.unwrap();
        chosen.unwrap();
        assert_eq!(s.plays_queue(WORKSHOP), item == "SQ:1", "{}", s.uri(WORKSHOP));
        assert_eq!(s.at(WORKSHOP), (1, "PLAYING"), "{item}");
        assert_eq!(s.fake.state().primary(WORKSHOP).volume, 20, "{item}");
    }
}

#[tokio::test]
async fn a_room_that_stepped_out_and_got_other_music_does_not_rejoin() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, BOATHOUSE, LIGHTHOUSE]);
    let (said, chosen) = tokio::join!(s.announce(&[WORKSHOP], None), async {
        tokio::time::sleep(DURING_THE_CLIP).await;
        s.c.play_item(s.room(BOATHOUSE), "FV:2/1".into(), PlayMode::Replace).await
    });
    said.unwrap();
    chosen.unwrap();
    assert_eq!(s.fake.state().grouped_with(WORKSHOP), [WORKSHOP, LIGHTHOUSE]);
    assert_eq!(s.at(BOATHOUSE), (1, "PLAYING"));
    assert!(s.uri(BOATHOUSE).starts_with("x-rincon-mp3radio:"));
}

#[tokio::test]
async fn a_source_that_cannot_be_chosen_again_leaves_the_queue_and_not_the_clip() {
    let s = setup().await;
    // An AirPlay session: only the device that sends it can start it.
    let airplay = "x-sonos-vli:RINCON_FAKE:1,airplay:abc";
    {
        let mut state = s.fake.state();
        let transport = &mut state.primary_mut(WORKSHOP).transport;
        (transport.uri, transport.state) = (airplay.to_owned(), "PLAYING");
    }
    assert_eq!(s.announce(&[WORKSHOP], Some(45)).await, Err(Error::CannotGoBack));
    assert_eq!(s.given_clip(), [WORKSHOP]);
    assert!(s.plays_queue(WORKSHOP), "{}", s.uri(WORKSHOP));
    assert_eq!(s.at(WORKSHOP).1, "STOPPED", "nobody asked for the queue to play");
    assert_eq!(s.fake.state().primary(WORKSHOP).volume, 20);
}

#[tokio::test]
async fn a_group_that_cannot_be_joined_again_leaves_the_queue_and_not_the_clip() {
    let s = setup().await;
    let leader = s.room(WORKSHOP);
    let refused = PlaybackSnapshot {
        coordinator: leader.clone(),
        ..s.c.capture_playback(s.room(BOATHOUSE)).await.unwrap()
    };
    s.fake.state().primary_mut(BOATHOUSE).transport.uri = CLIP.to_owned();
    let fault = Fault::Refuses { action: "SetAVTransportURI", code: 800, times: 1 };
    s.fake.break_room(BOATHOUSE, fault).await;
    let restored = s.c.restore_playback(refused).await;
    assert_eq!(restored, Err(Error::CannotGoBack), "{}", s.uri(BOATHOUSE));
    assert!(s.plays_queue(BOATHOUSE), "{}", s.uri(BOATHOUSE));
}

#[tokio::test]
async fn an_announcement_that_fails_still_puts_the_room_back() {
    let s = setup().await;
    let before = s.fake.state().primary(WORKSHOP).transport.clone();
    s.fake.break_room(WORKSHOP, Fault::Refuses { action: "Play", code: 701, times: 1 }).await;
    let announced = s.announce(&[WORKSHOP], Some(45)).await;
    assert_eq!(announced, Err(Error::TransitionUnavailable));
    assert_eq!(s.fake.state().primary(WORKSHOP).transport.uri, before.uri);
    assert_eq!(s.fake.state().primary(WORKSHOP).volume, 20);
}

#[tokio::test]
async fn a_room_that_is_unplugged_does_not_silence_the_others() {
    let s = setup().await;
    // Learnt while it still answered.
    s.c.list_favorites().await.unwrap();
    s.c.get_queue(s.room(LIGHTHOUSE), 0, 1).await.unwrap();
    s.fake.break_room(LIGHTHOUSE, Fault::Offline).await;
    let announced = s.announce(&[LIGHTHOUSE, WORKSHOP], None).await;
    assert_eq!(announced, Err(Error::Unreachable));
    assert_eq!(s.given_clip(), [WORKSHOP]);
    assert!(s.plays_queue(WORKSHOP));
}

#[tokio::test]
async fn a_track_heard_in_a_queue_is_replayed_without_a_guessed_account() {
    let s = setup().await;
    s.fake.state().primary_mut(WORKSHOP).queue[1].uri =
        Some("x-sonos-spotify:spotify%3atrack%3a1?sid=9&sn=1".into());
    s.c.play(s.room(WORKSHOP)).await.unwrap();
    s.c.maintain(&s.c.get_system().await.unwrap()).await.unwrap();
    let heard = s.c.list_recently_played().await.unwrap().remove(0).item;
    s.fake.forget_requests();
    s.c.play_item(s.room(BOATHOUSE), heard.id, PlayMode::Replace).await.unwrap();
    let metadata = s.fake.commands()[0].arg("EnqueuedURIMetaData").unwrap().to_owned();
    // A place in a queue beside the account of a service is refused by real speakers.
    assert!(metadata.contains("Track 2") && !metadata.contains("SA_RINCON"), "{metadata}");
}

#[tokio::test]
async fn an_empty_announcement_is_not_made() {
    let s = setup().await;
    assert!(matches!(s.announce(&[], None).await, Err(Error::InvalidInput(_))));
    let silent =
        s.c.announce(vec![s.room(WORKSHOP)], Announcement::Text { text: " ".into() }, None);
    assert!(matches!(silent.await, Err(Error::InvalidInput(_))));
    assert!(s.fake.commands().is_empty());
}

fn preset(rooms: Vec<PresetRoom>) -> PresetContents {
    PresetContents { name: "Morning".into(), rooms, item: None }
}

fn in_preset(room: RoomId, volume: Option<u8>) -> PresetRoom {
    PresetRoom { room, volume, sound: Vec::new() }
}

#[tokio::test]
async fn presets_are_saved_replaced_and_deleted() {
    let s = setup().await;
    let room = in_preset(s.room(WORKSHOP), Some(30));
    let first = s.c.save_preset(None, preset(vec![room.clone()])).await.unwrap();
    let second = s.c.save_preset(None, preset(vec![room.clone()])).await.unwrap();
    assert_ne!(first.id, second.id);

    let renamed = PresetContents { name: " Evening ".into(), ..preset(vec![room.clone()]) };
    let replaced = s.c.save_preset(Some(first.id.clone()), renamed).await.unwrap();
    assert_eq!((replaced.id, replaced.contents.name.as_str()), (first.id.clone(), "Evening"));

    for bad in [
        preset(vec![]),
        preset(vec![room.clone(), room.clone()]),
        preset(vec![in_preset(s.room(WORKSHOP), Some(101))]),
        PresetContents { name: " ".into(), ..preset(vec![room.clone()]) },
    ] {
        assert!(matches!(s.c.save_preset(None, bad).await, Err(Error::InvalidInput(_))));
    }
    s.c.delete_preset(first.id.clone()).await.unwrap();
    assert_eq!(s.c.list_presets().await.unwrap(), [second]);
    assert_eq!(s.c.apply_preset(first.id).await, Err(Error::ItemNotFound));
}

#[tokio::test]
async fn a_preset_is_captured_and_applied() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, BOATHOUSE]);
    let station = s.favorite().await;
    s.c.play_item(s.room(WORKSHOP), station.id.clone(), PlayMode::Replace).await.unwrap();
    s.fake.state().primary_mut(BOATHOUSE).volume = 33;
    s.fake.state().primary_mut(BOATHOUSE).bass = 4;

    let captured = s.c.capture_preset(s.room(BOATHOUSE), "Kitchen".into()).await.unwrap();
    assert_eq!(captured.rooms[0].room, s.room(WORKSHOP));
    assert_eq!(captured.rooms[1].volume, Some(33));
    assert!(captured.rooms[1].sound.contains(&SoundChange::Bass(4)));
    assert_eq!(captured.item.as_ref().map(|i| &i.id), Some(&station.id));
    let saved = s.c.save_preset(None, captured).await.unwrap();

    s.ungroup(BOATHOUSE);
    s.fake.state().primary_mut(BOATHOUSE).volume = 5;
    s.fake.state().primary_mut(BOATHOUSE).bass = 0;
    s.fake.state().primary_mut(WORKSHOP).transport.uri = String::new();
    s.c.apply_preset(saved.id).await.unwrap();

    assert_eq!(s.fake.state().grouped_with(WORKSHOP), [WORKSHOP, BOATHOUSE]);
    assert_eq!(s.fake.state().primary(BOATHOUSE).volume, 33);
    assert_eq!(s.fake.state().primary(BOATHOUSE).bass, 4);
    assert!(s.uri(WORKSHOP).starts_with("x-rincon-mp3radio:"));
    assert_eq!(s.at(WORKSHOP).1, "PLAYING");
}

#[tokio::test]
async fn a_draft_preset_needs_no_name_until_it_is_saved() {
    let s = setup().await;
    let draft = s.c.capture_preset(s.room(WORKSHOP), String::new()).await.unwrap();
    assert_eq!((draft.name.as_str(), draft.rooms.len()), ("", 1));
    assert!(!draft.rooms[0].sound.is_empty());
    let unnamed = s.c.save_preset(None, draft.clone()).await;
    assert!(matches!(unnamed, Err(Error::InvalidInput(_))));
    s.c.save_preset(None, PresetContents { name: "Kitchen".into(), ..draft }).await.unwrap();
}

#[tokio::test]
async fn a_preset_takes_a_room_out_of_another_group_without_stopping_it() {
    let s = setup().await;
    s.fake.state().group(&[WORKSHOP, GREENHOUSE]);
    s.c.play(s.room(WORKSHOP)).await.unwrap();
    let before = s.fake.state().primary(WORKSHOP).transport.clone();
    let rooms = vec![in_preset(s.room(GREENHOUSE), None), in_preset(s.room(BOATHOUSE), None)];
    let saved = s.c.save_preset(None, preset(rooms)).await.unwrap();
    s.c.apply_preset(saved.id).await.unwrap();

    assert_eq!(s.fake.state().primary(WORKSHOP).transport, before);
    assert_eq!(s.queue(WORKSHOP), TRACKS);
    assert_eq!(s.fake.state().grouped_with(WORKSHOP), [WORKSHOP]);
    assert_eq!(s.fake.state().grouped_with(GREENHOUSE), [GREENHOUSE, BOATHOUSE]);
}

/// The XML that real speakers accepted, for a favorite that points at a saved playlist.
#[tokio::test]
async fn a_favorite_is_sent_as_real_speakers_accept_it() {
    let s = setup().await;
    s.c.add_favorite("SQ:1".into()).await.unwrap();

    const NAMESPACES: &str = "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
        xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
        xmlns:r=\"urn:schemas-rinconnetworks-com:metadata-1-0/\" \
        xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\"";
    let metadata = format!(
        "<DIDL-Lite {NAMESPACES}><item id=\"SQ:1\" parentID=\"SQ:\" restricted=\"true\">\
         <dc:title>Morning</dc:title><upnp:class>object.container.playlistContainer</upnp:class>\
         <desc id=\"cdudn\" nameSpace=\"urn:schemas-rinconnetworks-com:metadata-1-0/\">\
         RINCON_AssociatedZPUDN</desc></item></DIDL-Lite>"
    );
    let escaped = metadata.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let expected = format!(
        "<DIDL-Lite {NAMESPACES}><item id=\"\" parentID=\"FV:2\" restricted=\"false\">\
         <dc:title>Morning</dc:title><upnp:class>object.itemobject.item.sonos-favorite</upnp:class>\
         <r:ordinal>0</r:ordinal><res protocolInfo=\"file:*:audio/mpegurl:*\">\
         file:///jffs/settings/savedqueues.rsq#1</res><r:type>instantPlay</r:type>\
         <r:description>Sonos playlist</r:description><r:resMD>{}</r:resMD></item></DIDL-Lite>",
        escaped.replace('"', "&quot;")
    );
    let sent = s.fake.commands();
    assert_eq!(sent[0].action, "CreateObject");
    assert_eq!(sent[0].arg("ContainerID"), Some("FV:2"));
    assert_eq!(sent[0].arg("Elements"), Some(expected.as_str()));

    let favorite = s.c.list_favorites().await.unwrap().remove(1);
    assert_eq!((favorite.kind, favorite.playable), (ItemKind::Playlist, true));
    assert_eq!(favorite.subtitle.as_deref(), Some("Sonos playlist"));
    s.c.play_item(s.room(BOATHOUSE), favorite.id, PlayMode::Replace).await.unwrap();
    assert_eq!(s.queue(BOATHOUSE), ["Track 1", "Track 2"]);
}

/// The address of the sound this PC sends must never become something to come back to.
#[tokio::test]
async fn our_own_stream_is_saved_nowhere() {
    let s = setup().await;
    let ours = "http://127.0.0.1:9/wtfsonos/pc-sound/0.wav";
    s.fake.state().primary_mut(WORKSHOP).transport.uri = ours.to_owned();
    s.fake.state().primary_mut(WORKSHOP).transport.state = "PLAYING";

    let favorite = s.c.add_playing_to_favorites(s.room(WORKSHOP)).await;
    assert!(matches!(favorite, Err(Error::InvalidInput(_))));
    let preset = s.c.capture_preset(s.room(WORKSHOP), "Kitchen".into()).await.unwrap();
    assert_eq!(preset.item, None);
    s.c.maintain(&s.c.get_system().await.unwrap()).await.unwrap();
    assert!(s.c.list_recently_played().await.unwrap().is_empty());
    assert!(s.fake.commands().is_empty());
}
