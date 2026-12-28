//! Edits of a queue must not move, lose or repeat a song that nobody named: with copies of a song,
//! in shuffle mode, behind the radio, when a request fails and when somebody else edits it too.

#![allow(clippy::unwrap_used)]

use std::{sync::Arc, time::Duration};

use wtfsonos_core::{
    Caller, Controller, ControllerConfig, Error, SonosController, discovery::StaticDiscovery,
    store::Store, types::*,
};
use wtfsonos_fake::{Entry, Event, FakeHousehold, Household, rooms::*};

const PLAYLIST: &str = "SQ:1";
const ADD: &str = "AddURIToQueue";
const REMOVE: &str = "RemoveTrackRangeFromQueue";
const MOVE: &str = "ReorderTracksInQueue";

struct Setup {
    fake: FakeHousehold,
    c: SonosController,
    folder: tempfile::TempDir,
}

/// `number` is the song. `title` starts with it and tells copies apart.
fn song(number: u32, title: &str) -> Entry {
    Entry {
        parent: "Q:0".to_owned(),
        title: format!("{number}{title}"),
        class: "object.item.audioItem.musicTrack".to_owned(),
        uri: Some(format!("x-sonos-http:song%3a{number}.mp4?sid=204&flags=8232&sn=3")),
        duration: Some("0:03:00".to_owned()),
        ..Entry::default()
    }
}

fn controller(fake: &FakeHousehold, folder: &std::path::Path) -> SonosController {
    SonosController::new(ControllerConfig {
        caller: Caller::Person,
        store: Store::new(folder),
        discovery: Arc::new(StaticDiscovery(fake.addresses())),
        clips: None,
        timeout: Duration::from_secs(5),
    })
    .unwrap()
}

/// The workshop plays its queue of these songs in shuffle mode, at the 1-based `track`. The songs
/// of the playlist are to be added.
async fn setup(queue: &[u32], track: u32, playlist: &[u32]) -> Setup {
    assert!(wtfsonos_core::loopback_only(), "run tests with cargo, from inside the repository");
    let fake = FakeHousehold::start().await;
    {
        let mut state = fake.state();
        // Every request takes a port for minutes, and thousands are sent here: no other rooms.
        state.players.retain(|p| p.name == WORKSHOP);
        let alone = state.players[0].id.clone();
        state.groups.retain(|g| g.coordinator == alone);
        let player = state.primary_mut(WORKSHOP);
        player.queue = (1..).zip(queue).map(|(i, &n)| song(n, &format!(" old {i}"))).collect();
        player.transport.track = track;
        player.transport.state = "PLAYING";
        player.transport.play_mode = "SHUFFLE_NOREPEAT".to_owned();
        state.entries.retain(|e| e.parent != PLAYLIST);
        state.entries.extend((1..).zip(playlist).map(|(i, &n)| Entry {
            id: format!("{PLAYLIST}/{i}"),
            parent: PLAYLIST.to_owned(),
            ..song(n, &format!(" new {i}"))
        }));
    }
    let folder = tempfile::tempdir().unwrap();
    let c = controller(&fake, folder.path());
    Setup { fake, c, folder }
}

fn number(title: &str) -> u32 {
    title.split(' ').next().unwrap().parse().unwrap()
}

fn sorted(songs: &[u32]) -> Vec<u32> {
    let mut songs = songs.to_vec();
    songs.sort_unstable();
    songs
}

fn upto(last: u32) -> Vec<u32> {
    (1..=last).collect()
}

impl Setup {
    fn room(&self) -> RoomId {
        RoomId(self.fake.room(WORKSHOP))
    }

    fn titles(&self) -> Vec<String> {
        self.fake.state().primary(WORKSHOP).queue.iter().map(|e| e.title.clone()).collect()
    }

    fn songs(&self) -> Vec<u32> {
        self.titles().iter().map(|t| number(t)).collect()
    }

    /// 0-based.
    fn at(&self) -> usize {
        self.fake.state().primary(WORKSHOP).transport.track as usize - 1
    }

    fn current(&self) -> String {
        self.titles()[self.at()].clone()
    }

    fn state(&self) -> &'static str {
        self.fake.state().primary(WORKSHOP).transport.state
    }

    fn set_mode(&self, mode: &str) {
        self.fake.state().primary_mut(WORKSHOP).transport.play_mode = mode.to_owned();
    }

    async fn play(&self, mode: PlayMode) -> wtfsonos_core::Result<()> {
        self.c.play_item(self.room(), PLAYLIST.into(), mode).await
    }

    async fn radio(&self) {
        self.c.play_item(self.room(), "FV:2/1".into(), PlayMode::Replace).await.unwrap();
    }

    async fn back(&self) {
        self.c.switch_source(self.room(), SourceChoice::Queue).await.unwrap();
    }

    async fn update_id(&self) -> u32 {
        self.c.get_queue(self.room(), 0, 1).await.unwrap().update_id
    }

    fn count(&self, action: &str) -> usize {
        self.fake.requests().iter().filter(|r| r.action == action).count()
    }

    async fn preset(&self, shuffle: bool) -> wtfsonos_core::Result<()> {
        let item = PresetItem { id: PLAYLIST.into(), title: "Morning".into(), shuffle };
        let rooms = vec![PresetRoom { room: self.room(), volume: None, sound: vec![] }];
        let contents = PresetContents { name: "Morning".into(), rooms, item: Some(item) };
        let saved = self.c.save_preset(None, contents).await.unwrap();
        self.c.apply_preset(saved.id).await
    }

    fn favorites_named(&self, title: &str) -> usize {
        let state = self.fake.state();
        state.entries.iter().filter(|e| e.parent == "FV:2" && e.title == title).count()
    }
}

/// What a person is told.
fn told(result: wtfsonos_core::Result<()>) -> String {
    let error = result.unwrap_err();
    format!("{error} {}", error.next_step())
}

/// Another app takes the first song out.
fn first_removed(h: &mut Household) {
    let player = h.primary_mut(WORKSHOP);
    player.queue.remove(0);
    player.queue_update_id += 1;
    player.transport.track -= 1;
}

/// Another app adds song 77 at the third place.
fn another_added(h: &mut Household) {
    let player = h.primary_mut(WORKSHOP);
    player.queue.insert(2.min(player.queue.len()), song(77, " elsewhere"));
    player.queue_update_id += 1;
    if player.transport.track > 2 {
        player.transport.track += 1;
    }
}

/// Numbers that are the same in every run (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(limit)).unwrap()
    }

    /// `kinds` songs, so that few kinds give many copies.
    fn songs(&mut self, count: u32, kinds: u32) -> Vec<u32> {
        (0..count).map(|_| 1 + self.below(kinds)).collect()
    }
}

/// A queue, what is added to it and how the room is meanwhile.
struct Case {
    s: Setup,
    old: Vec<u32>,
    new: Vec<u32>,
    /// 0-based.
    at: usize,
    behind_radio: bool,
    shuffled: bool,
    text: String,
}

async fn case(random: &mut Random, round: u32) -> Case {
    let kinds = [3, 6, 1000][random.below(3) as usize];
    let length = 1 + random.below(12);
    let added = 1 + random.below(5);
    let (old, new) = (random.songs(length, kinds), random.songs(added, kinds));
    let track = 1 + random.below(length);
    let s = setup(&old, track, &new).await;
    let shuffled = random.below(3) > 0;
    if !shuffled {
        s.set_mode("NORMAL");
    }
    let how = random.below(3);
    match how {
        0 => {}
        1 => s.fake.state().primary_mut(WORKSHOP).transport.state = "STOPPED",
        _ => s.radio().await,
    }
    s.fake.state().scatter = random.0;
    let how = ["playing", "stopped", "behind the radio"][how as usize];
    let text = format!("{round}: {old:?} at {track} + {new:?}, {how}, shuffled {shuffled}");
    let (at, behind_radio) = (track as usize - 1, how == "behind the radio");
    Case { s, old, new, at, behind_radio, shuffled, text }
}

#[tokio::test]
async fn play_next_puts_the_new_songs_behind_the_current_one_and_moves_no_other() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut wrong = Vec::new();
    for round in 0..100 {
        let Case { s, old, new, at, behind_radio, shuffled, text } = case(&mut random, round).await;
        let result = s.play(PlayMode::Next).await;
        if behind_radio {
            s.back().await;
        }
        let (queue, now) = (s.songs(), s.at());
        let block = at + 1..at + 1 + new.len();
        let right = result.is_ok()
            && queue.len() == old.len() + new.len()
            && now == at
            && queue[..=at] == old[..=at]
            && queue[block.end..] == old[at + 1..]
            && sorted(&queue[block.clone()]) == sorted(&new)
            && (shuffled || queue[block] == new);
        if !right {
            wrong.push(format!("{text} -> {queue:?} at {}, {result:?}", now + 1));
        }
    }
    assert!(wrong.is_empty(), "{} of 100: {:#?}", wrong.len(), &wrong[..wrong.len().min(5)]);
}

#[tokio::test]
async fn an_addition_keeps_the_order_and_the_song_to_return_to() {
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let mut wrong = Vec::new();
    for round in 0..100 {
        let Case { s, old, new, at, behind_radio, shuffled, text } = case(&mut random, round).await;
        let result = s.play(PlayMode::Add).await;
        if behind_radio {
            s.back().await;
        }
        let (queue, now) = (s.songs(), s.at());
        // The old songs before the current one are before it, and those after it after it.
        let follows = |old: &[u32], queue: &[u32]| {
            let mut left = old.iter().peekable();
            for song in queue {
                left.next_if(|&next| next == song);
            }
            left.next().is_none()
        };
        let together = sorted(&[&old[..], &new[..]].concat());
        let right = result.is_ok()
            && sorted(&queue) == together
            && queue[now] == old[at]
            && follows(&old[..at], &queue[..now])
            && follows(&old[at + 1..], &queue[now + 1..])
            && (shuffled || queue == [&old[..], &new[..]].concat());
        if !right {
            wrong.push(format!("{text} -> {queue:?} at {}, {result:?}", now + 1));
        }
    }
    assert!(wrong.is_empty(), "{} of 100: {:#?}", wrong.len(), &wrong[..wrong.len().min(5)]);
}

#[tokio::test]
async fn replacing_leaves_the_new_songs_alone_and_plays_the_first() {
    let mut random = Random(0x1234_5678_9abc);
    for round in 0..100 {
        let Case { s, new, shuffled, text, .. } = case(&mut random, round).await;
        if random.below(5) == 0 {
            s.fake.state().primary_mut(WORKSHOP).queue.clear();
        }
        s.play(PlayMode::Replace).await.unwrap();
        let queue = s.songs();
        assert_eq!(sorted(&queue), sorted(&new), "{text}");
        assert!(shuffled || queue == new, "{text} -> {queue:?}");
        assert_eq!((s.at(), s.state()), (0, "PLAYING"), "{text}");
    }
}

/// At any request of any edit, another app removes, adds or moves a song.
#[tokio::test]
async fn an_edit_that_meets_another_one_moves_no_song_of_its_own_accord() {
    let mut random = Random(0x0bad_cafe_f00d);
    let mut stopped = 0;
    for round in 0..100 {
        let (length, added) = (3 + random.below(8), 1 + random.below(4));
        let track = 1 + random.below(length);
        let new: Vec<u32> = (101..=100 + added).collect();
        let s = setup(&upto(length), track, &new).await;
        s.fake.state().scatter = random.0;
        let action = [ADD, MOVE, MOVE, "Browse", "GetPositionInfo"][random.below(5) as usize];
        let skip = random.below(4) as usize;
        let place = random.below(length) as usize;
        let kind = random.below(3);
        let (seen, left) = std::sync::mpsc::channel();
        s.fake.meanwhile(action, skip, move |h| {
            let player = h.primary_mut(WORKSHOP);
            let at = player.transport.track as usize - 1;
            let place = place.min(player.queue.len() - 1);
            match kind {
                0 if place != at && number(&player.queue[place].title) <= 100 => {
                    player.queue.remove(place);
                    player.transport.track -= u32::from(place < at);
                }
                1 => {
                    player.queue.insert(place, song(77, " elsewhere"));
                    player.transport.track += u32::from(place <= at);
                }
                _ => {
                    // Two songs change places, and neither is the current one.
                    let other = (place + 1) % player.queue.len();
                    let old = |place: usize| place != at && number(&player.queue[place].title) < 77;
                    if old(place) && old(other) {
                        player.queue.swap(place, other);
                    }
                }
            }
            player.queue_update_id += 1;
            let _ = seen.send(player.queue.iter().map(|e| number(&e.title)).collect::<Vec<_>>());
        });
        let result = s.play(PlayMode::Next).await;
        let queue = s.songs();
        let old = |queue: &[u32]| queue.iter().copied().filter(|n| *n <= 100).collect::<Vec<_>>();
        // As the other app left them.
        let expected = left.try_recv().map_or_else(|_| upto(length), |queue| old(&queue));
        let text = format!("{round}: {action} {skip}, {kind} at {place} -> {queue:?} {result:?}");
        assert_eq!(old(&queue), expected, "{text}");
        let nothing_added = result == Err(Error::ListChanged);
        let added = if nothing_added { 0 } else { new.len() };
        assert_eq!(queue.iter().filter(|n| **n > 100).count(), added, "{text}");
        assert_eq!(s.current(), format!("{track} old {track}"), "{text}");
        match result {
            Ok(()) => {
                let next = queue[s.at() + 1..].iter().copied().filter(|n| *n != 77);
                let next: Vec<_> = next.take(new.len()).collect();
                assert_eq!(sorted(&next), new, "{text}");
            }
            Err(_) if nothing_added => {}
            Err(error) => {
                stopped += 1;
                let told = told(Err(error));
                assert!(told.contains("added to the queue"), "{told}");
                assert!(!told.to_lowercase().contains("try again"), "{told}");
            }
        }
    }
    assert!(stopped > 10, "only {stopped} edits met another one");
}

#[tokio::test]
async fn play_next_stops_when_another_app_edits_between_two_moves() {
    let s = setup(&upto(10), 3, &[101, 102, 103, 104]).await;
    s.fake.meanwhile(MOVE, 1, first_removed);
    let told = told(s.play(PlayMode::Next).await);
    assert!(told.contains("may not all play next"), "{told}");
    let old: Vec<_> = s.songs().into_iter().filter(|n| *n <= 10).collect();
    assert_eq!(old, (2..=10).collect::<Vec<_>>());
    assert_eq!(s.current(), "3 old 3");
}

/// The speaker refuses an edit of a queue that it no longer has, with error 1028.
#[tokio::test]
async fn an_outdated_edit_that_the_speaker_refuses_is_a_changed_list() {
    let s = setup(&upto(5), 3, &[]).await;
    let read = s.update_id().await;
    s.fake.meanwhile(REMOVE, 0, another_added);
    let removed = s.c.remove_from_queue(s.room(), vec![4], read).await;
    assert_eq!(removed, Err(Error::ListChanged));
    assert_eq!(s.songs(), [1, 2, 77, 3, 4, 5]);
}

#[tokio::test]
async fn a_removal_that_stops_halfway_says_so() {
    let s = setup(&upto(6), 3, &[]).await;
    let read = s.update_id().await;
    s.fake.meanwhile(REMOVE, 1, another_added);
    let told = told(s.c.remove_from_queue(s.room(), vec![0, 5], read).await);
    assert!(told.contains("Only some of the songs were removed"), "{told}");
    assert_eq!(s.songs(), [1, 2, 77, 3, 4, 5]);
}

#[tokio::test]
async fn the_song_that_plays_can_play_next_too() {
    for mode in ["NORMAL", "SHUFFLE_NOREPEAT"] {
        for scatter in 0..8 {
            let s = setup(&[1], 1, &[1, 1]).await;
            s.set_mode(mode);
            s.fake.state().scatter = scatter;
            s.play(PlayMode::Next).await.unwrap();
            assert_eq!((s.at(), s.songs().len()), (0, 3), "{mode} {scatter}: two follow it");
            assert_eq!(s.current(), "1 old 1", "{mode}");
        }
    }
}

/// "Next" is after the song that plays by then.
#[tokio::test]
async fn play_next_follows_a_song_that_began_meanwhile() {
    for action in [ADD, "Browse", MOVE] {
        for scatter in 0..20 {
            for skip in 0..2 {
                let s = setup(&upto(8), 3, &[101, 102, 103]).await;
                s.fake.state().scatter = scatter;
                s.fake.meanwhile(action, skip, |h| h.primary_mut(WORKSHOP).transport.track += 1);
                s.play(PlayMode::Next).await.unwrap();
                let (queue, at) = (s.songs(), s.at());
                // It may have gone on to the first of the new songs.
                let played = usize::from(queue[at] > 100);
                let next = &queue[at + 1..at + 4 - played];
                let text = format!("{action} {skip}, {scatter}: {queue:?} at {}", at + 1);
                assert!(next.iter().all(|n| *n > 100), "{text}");
                let old: Vec<_> = queue.iter().copied().filter(|n| *n <= 100).collect();
                assert_eq!(old, upto(8), "{text}");
            }
        }
    }
}

/// A move of ours that is refused is not a reason to add the music a second time.
#[tokio::test]
async fn play_next_that_fails_after_adding_does_not_say_to_try_again() {
    let s = setup(&upto(10), 3, &[101, 102, 103]).await;
    s.fake.at(MOVE, 0, Event::Refuses(501));
    let told = told(s.play(PlayMode::Next).await);
    assert!(told.contains("was added to the queue"), "{told}");
    assert!(!told.to_lowercase().contains("try again"), "{told}");
}

#[tokio::test]
async fn replacing_never_leaves_half_of_the_old_queue() {
    for mode in ["NORMAL", "SHUFFLE_NOREPEAT"] {
        for skip in 0..3 {
            let s = setup(&upto(10), 3, &[101, 102, 103]).await;
            s.set_mode(mode);
            s.fake.at(REMOVE, skip, Event::Refuses(501));
            s.fake.at("RemoveAllTracksFromQueue", skip, Event::Refuses(501));
            let result = s.play(PlayMode::Replace).await;
            let queue = s.songs();
            let old: Vec<_> = queue.iter().copied().filter(|n| *n <= 10).collect();
            assert!(old.is_empty() || old == upto(10), "{mode} {skip}: {queue:?}");
            assert_eq!(queue.len() - old.len(), 3, "{mode} {skip}: {queue:?}");
            assert_eq!(result.is_ok(), old.is_empty(), "{mode} {skip}: {queue:?}");
            if result.is_err() {
                let told = told(result);
                assert!(told.contains("the old songs are still in it"), "{told}");
                assert_eq!(s.current(), "3 old 3");
            }
        }
    }
}

#[tokio::test]
async fn replacing_a_big_shuffled_queue_takes_few_requests() {
    for (old, new) in [(200, 100), (900, 90)] {
        let s = setup(&upto(old), 3, &(2001..=2000 + new).collect::<Vec<_>>()).await;
        s.fake.forget_requests();
        s.play(PlayMode::Replace).await.unwrap();
        assert_eq!(s.songs().len(), new as usize);
        let requests = s.fake.requests().len();
        assert!(requests <= 20, "{requests} requests for {old} and {new} songs");
    }
}

/// Reading everything after each of many moves would take a real speaker minutes.
#[tokio::test]
async fn play_next_in_a_big_shuffled_queue_reads_little() {
    let s = setup(&upto(900), 3, &(2001..=2090).collect::<Vec<_>>()).await;
    s.fake.forget_requests();
    s.play(PlayMode::Next).await.unwrap();
    let reads = s.fake.requests();
    let reads = reads.iter().filter(|r| r.arg("ObjectID") == Some("Q:0"));
    let songs: u32 = reads
        .filter_map(|r| r.arg("RequestedCount")?.parse().ok())
        .map(|count: u32| count.min(1000))
        .sum();
    assert!(songs < 9000, "{songs} songs were asked for");
}

/// Nobody has seen a real speaker remove a whole queue as a range.
#[tokio::test]
async fn a_speaker_that_does_not_remove_a_whole_queue_as_a_range_clears_it() {
    let s = setup(&upto(10), 3, &[101, 102, 103]).await;
    s.fake.at(REMOVE, 0, Event::Refuses(402));
    s.play(PlayMode::Replace).await.unwrap();
    assert_eq!(sorted(&s.songs()), [101, 102, 103]);
    s.fake.at(REMOVE, 0, Event::Refuses(402));
    s.c.clear_queue(s.room(), Some(s.update_id().await)).await.unwrap();
    assert!(s.songs().is_empty());
}

/// The music was accepted once, the old queue is gone, and then the speaker refuses.
#[tokio::test]
async fn replacing_says_when_the_queue_is_empty_afterwards() {
    let s = setup(&upto(10), 3, &[101, 102, 103]).await;
    s.fake.at(ADD, 1, Event::Refuses(501));
    s.play(PlayMode::Replace).await.unwrap();
    assert_eq!(sorted(&s.songs()), [101, 102, 103], "it tries again");

    let s = setup(&upto(10), 3, &[101, 102, 103]).await;
    s.fake.at(ADD, 1, Event::Refuses(501));
    s.fake.at(ADD, 2, Event::Refuses(501));
    let told = told(s.play(PlayMode::Replace).await);
    assert!(s.songs().is_empty());
    assert!(told.contains("the queue is empty"), "{told}");
}

/// What another app adds while the queue is replaced belongs to neither the old nor the new music.
#[tokio::test]
async fn replacing_keeps_what_another_app_adds_at_the_same_time() {
    for mode in ["NORMAL", "SHUFFLE_NOREPEAT"] {
        for (action, skip) in [(ADD, 0), (ADD, 1), (REMOVE, 0), ("Browse", 2), ("Seek", 0)] {
            let s = setup(&upto(6), 3, &[101, 102]).await;
            s.set_mode(mode);
            s.fake.meanwhile(action, skip, another_added);
            let result = s.play(PlayMode::Replace).await;
            let queue = s.songs();
            // In normal order there is no second addition.
            let met = queue.contains(&77) || (mode == "NORMAL" && (action, skip) == (ADD, 1));
            assert!(met, "{mode}, {action} {skip}: {queue:?} {result:?}");
        }
    }
}

#[tokio::test]
async fn an_addition_whose_answer_is_lost_is_not_made_twice() {
    for mode in [PlayMode::Next, PlayMode::Add, PlayMode::Replace] {
        let s = setup(&upto(5), 3, &[101, 102]).await;
        s.fake.at(ADD, 0, Event::LosesAnswer);
        s.play(mode).await.unwrap();
        let queue = s.songs();
        assert_eq!(queue.iter().filter(|n| **n > 100).count(), 2, "{mode:?}: {queue:?}");
        if mode == PlayMode::Next {
            assert_eq!(sorted(&queue[3..5]), [101, 102], "{queue:?}");
        }
    }
    for action in [REMOVE, ADD] {
        let s = setup(&upto(5), 3, &[101, 102]).await;
        s.fake.at(action, usize::from(action == ADD), Event::LosesAnswer);
        s.play(PlayMode::Replace).await.unwrap();
        assert_eq!(sorted(&s.songs()), [101, 102]);
        assert_eq!((s.at(), s.state()), (0, "PLAYING"));
    }
    let s = setup(&upto(5), 3, &[101, 102]).await;
    let playlist = s.c.create_playlist("Evening".into()).await.unwrap();
    s.fake.at("AddURIToSavedQueue", 0, Event::LosesAnswer);
    s.c.add_to_playlist(playlist.id.clone(), PLAYLIST.into()).await.unwrap();
    assert_eq!(s.c.get_playlist(playlist.id, 0, 10).await.unwrap().total, 2);
}

/// Pressed twice, or pressed in the window while an assistant does the same: `SonosController`s
/// with one data folder share nothing else, as the processes do.
#[tokio::test]
async fn two_edits_at_once_take_turns() {
    for round in 0..10 {
        let s = setup(&upto(5), 3, &[101, 102]).await;
        s.fake.state().scatter = round;
        let other = controller(&s.fake, s.folder.path());
        let (first, second) = tokio::join!(
            s.play(PlayMode::Replace),
            other.play_item(s.room(), PLAYLIST.into(), PlayMode::Replace)
        );
        first.unwrap();
        second.unwrap();
        assert_eq!(sorted(&s.songs()), [101, 102]);
        assert_eq!((s.at(), s.state()), (0, "PLAYING"));

        let s = setup(&upto(5), 3, &[101, 102]).await;
        s.fake.state().scatter = round;
        let other = controller(&s.fake, s.folder.path());
        let single: ItemId = "A:TRACKS/201".into();
        let parent = "A:TRACKS".to_owned();
        let entry = Entry { id: single.to_string(), parent, ..song(201, " single") };
        s.fake.state().entries.push(entry);
        let (first, second) =
            tokio::join!(s.play(PlayMode::Next), other.play_item(s.room(), single, PlayMode::Next));
        first.unwrap();
        second.unwrap();
        let queue = s.songs();
        assert_eq!(queue[..3], [1, 2, 3], "{queue:?}");
        assert_eq!(sorted(&queue[3..6]), [101, 102, 201], "{queue:?}");
        assert_eq!(queue[6..], [4, 5], "{queue:?}");
    }
}

#[tokio::test]
async fn the_song_to_return_to_is_found_after_edits_behind_the_radio() {
    let edited = |change: fn(&mut Household)| async move {
        let s = setup(&upto(5), 3, &[]).await;
        s.set_mode("NORMAL");
        s.radio().await;
        change(&mut s.fake.state());
        s.back().await;
        s.current()
    };
    let foreign = |h: &mut Household| h.primary_mut(WORKSHOP).queue.insert(0, song(77, ""));
    assert_eq!(edited(foreign).await, "3 old 3");
    let removed = |h: &mut Household| drop(h.primary_mut(WORKSHOP).queue.remove(0));
    assert_eq!(edited(removed).await, "3 old 3");
    // The song itself is gone, so its place counts.
    let gone = |h: &mut Household| drop(h.primary_mut(WORKSHOP).queue.remove(2));
    assert_eq!(edited(gone).await, "4 old 4");

    let s = setup(&upto(5), 3, &[]).await;
    s.radio().await;
    let id = s.update_id().await;
    s.c.remove_from_queue(s.room(), vec![0], id).await.unwrap();
    let id = s.update_id().await;
    s.c.move_in_queue(s.room(), 3, 1, 0, id).await.unwrap();
    assert_eq!(s.songs(), [5, 2, 3, 4]);
    s.back().await;
    assert_eq!(s.current(), "3 old 3");
}

#[tokio::test]
async fn a_room_is_put_back_on_the_right_one_of_two_copies() {
    let s = setup(&[1, 2, 3, 1, 4], 4, &[]).await;
    let before = s.c.capture_playback(s.room()).await.unwrap();
    {
        let mut state = s.fake.state();
        let player = state.primary_mut(WORKSHOP);
        player.queue.splice(0..0, [song(8, " a"), song(9, " b")]);
        player.transport.track = 1;
    }
    s.c.restore_playback(before).await.unwrap();
    assert_eq!(s.current(), "1 old 4");
}

#[tokio::test]
async fn a_preset_without_shuffle_plays_in_order_from_any_queue() {
    let playlist: Vec<u32> = (101..=110).collect();
    for (old, radio) in [(vec![], false), (vec![], true), (upto(5), false), (upto(5), true)] {
        let s = setup(&old, 1, &playlist).await;
        if radio {
            s.radio().await;
        }
        s.preset(false).await.unwrap();
        assert_eq!(s.songs(), playlist, "{old:?}, behind the radio {radio}");
        let state = s.fake.state();
        let transport = &state.primary(WORKSHOP).transport;
        assert_eq!((transport.state, transport.play_mode.as_str()), ("PLAYING", "NORMAL"));
    }
}

#[tokio::test]
async fn a_preset_whose_music_is_refused_changes_neither_the_radio_nor_shuffle() {
    for shuffle in [false, true] {
        let s = setup(&upto(5), 3, &[101, 102]).await;
        s.radio().await;
        let before = s.fake.state().primary(WORKSHOP).transport.clone();
        s.fake.at(ADD, 0, Event::Refuses(714));
        assert_eq!(s.preset(shuffle).await, Err(Error::UnsupportedFormat));
        assert_eq!(s.fake.state().primary(WORKSHOP).transport, before);
        assert_eq!(s.songs(), upto(5));
    }
}

/// Real speakers refused every song that came from a queue, because it was described by its place.
#[tokio::test]
async fn a_song_from_a_queue_is_described_as_the_speaker_wants_it() {
    let s = setup(&upto(3), 1, &[101]).await;
    s.fake.state().primary_mut(WORKSHOP).queue[2].uri =
        Some("x-sonos-spotify:spotify%3atrack%3a7?sid=9&flags=8224&sn=1".to_owned());
    let queue = s.c.get_queue(s.room(), 0, 3).await.unwrap().items;
    for row in &queue[..] {
        s.c.add_to_playlist(PLAYLIST.into(), row.id.clone()).await.unwrap();
    }
    assert_eq!(s.c.get_playlist(PLAYLIST.into(), 0, 9).await.unwrap().total, 4);
    s.c.play_item(s.room(), queue[0].id.clone(), PlayMode::Add).await.unwrap();
    let sent = s.fake.commands();
    let last = sent.last().unwrap().arg("EnqueuedURIMetaData").unwrap();
    assert!(last.contains("id=\"10032020song%3a1\" parentID=\"-1\""), "{last}");
    assert!(last.contains("SA_RINCON52231_X_#Svc52231-0-Token"), "{last}");
}

#[tokio::test]
async fn a_favorite_whose_answer_is_lost_is_added_once() {
    let s = setup(&upto(5), 3, &[]).await;
    s.fake.at("CreateObject", 0, Event::LosesAnswer);
    s.c.add_favorite(PLAYLIST.into()).await.unwrap();
    s.c.add_favorite(PLAYLIST.into()).await.unwrap();
    assert_eq!(s.favorites_named("Morning"), 1);

    // The speakers list it so late that nobody knows whether it was added.
    let s = setup(&upto(5), 3, &[]).await;
    s.fake.state().favorite_lag = 1000;
    s.fake.at("CreateObject", 0, Event::LosesAnswer);
    for _ in 0..2 {
        assert_eq!(s.c.add_favorite(PLAYLIST.into()).await, Err(Error::FavoritesNotUpdated));
    }
    assert_eq!(s.favorites_named("Morning"), 1);
    let listed = s.c.list_favorites().await.unwrap();
    assert!(listed.iter().all(|i| i.id.as_str().starts_with("FV:2/")), "{listed:?}");
}

#[tokio::test]
async fn two_processes_add_a_favorite_once() {
    let s = setup(&upto(5), 3, &[]).await;
    let other = controller(&s.fake, s.folder.path());
    let (first, second) =
        tokio::join!(s.c.add_favorite(PLAYLIST.into()), other.add_favorite(PLAYLIST.into()));
    first.unwrap();
    second.unwrap();
    assert_eq!(s.favorites_named("Morning"), 1);
}

#[tokio::test]
async fn a_favorite_removed_elsewhere_stays_removed() {
    let s = setup(&upto(5), 3, &[]).await;
    s.c.add_favorite(PLAYLIST.into()).await.unwrap();
    s.fake.state().entries.retain(|e| !(e.parent == "FV:2" && e.title == "Morning"));
    let listed = s.c.list_favorites().await.unwrap();
    assert!(listed.iter().all(|i| i.title != "Morning"), "{listed:?}");
    s.c.add_favorite(PLAYLIST.into()).await.unwrap();
    assert_eq!(s.favorites_named("Morning"), 1);
}

#[tokio::test]
async fn a_short_save_is_noticed_while_another_app_adds() {
    let s = setup(&upto(6), 3, &[]).await;
    s.fake.state().save_drops = 1;
    s.fake.meanwhile("SaveQueue", 0, another_added);
    let saved = s.c.save_queue_as_playlist(s.room(), "Kept".into()).await.unwrap();
    assert_eq!((saved.queued, saved.saved), (7, Some(6)));
}

#[tokio::test]
async fn nothing_is_asked_of_a_queue_that_nobody_named() {
    let s = setup(&upto(5), 3, &[101]).await;
    s.play(PlayMode::Add).await.unwrap();
    assert_eq!((s.count(MOVE), s.count(REMOVE)), (0, 0));
}

impl Setup {
    /// The lock file of the queue, held as a process does that edits it.
    async fn held(&self) -> std::fs::File {
        self.c.clear_queue(self.room(), Some(0)).await.unwrap_err();
        let files = std::fs::read_dir(self.folder.path()).unwrap().map(|file| file.unwrap());
        let mut locks = files.filter(|f| f.file_name().to_string_lossy().starts_with("queue-"));
        let file = std::fs::File::options().write(true).open(locks.next().unwrap().path()).unwrap();
        file.try_lock().unwrap();
        file
    }

    fn source(&self) -> String {
        self.fake.state().primary(WORKSHOP).transport.uri.clone()
    }
}

#[tokio::test]
async fn the_last_press_wins() {
    for round in 0..20 {
        let s = setup(&upto(8), 1, &[101, 102]).await;
        // On a busy PC several timers can end together, and then say nothing about the order.
        let pressed = std::cell::Cell::new(0);
        let press = async |number: u32, wait: u64| {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            while pressed.get() != number {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            pressed.set(number + 1);
        };
        let jump = async |number: u32, index: u32, wait: u64| {
            press(number, wait).await;
            s.c.play_queue_position(s.room(), index, None).await.unwrap();
        };
        tokio::join!(jump(0, 2, 0), jump(1, 4, 3 + round % 7), jump(2, 6, 12 + round % 11));
        assert_eq!(s.at(), 6, "round {round}");

        // Kinds of music that take a different time to look up and to start.
        let play = async |number: u32, item: &str, wait: u64| {
            press(number, wait).await;
            s.c.play_item(s.room(), item.into(), PlayMode::Replace).await.unwrap();
        };
        tokio::join!(
            play(3, PLAYLIST, 0),
            play(4, "FV:2/1", 2 + round % 5),
            jump(5, 1, 9 + round % 9)
        );
        assert!(s.source().starts_with("x-rincon-queue:"), "round {round}: {}", s.source());
        tokio::join!(play(6, "FV:2/1", 0), jump(7, 0, 1), play(8, "FV:2/1", 9 + round % 9));
        assert!(s.source().starts_with("x-rincon-mp3radio:"), "round {round}: {}", s.source());
    }
}

#[tokio::test]
async fn a_removal_whose_answer_is_lost_is_followed_up() {
    let late = || Event::ActsLater(Duration::from_millis(60));
    // One of two copies.
    let s = setup(&[1, 2, 2, 3], 1, &[]).await;
    s.fake.at(REMOVE, 0, late());
    let id = s.update_id().await;
    s.c.remove_from_queue(s.room(), vec![1], id).await.unwrap();
    assert_eq!(s.songs(), [1, 2, 3]);
    s.fake.at("RemoveAllTracksFromQueue", 0, late());
    s.c.clear_queue(s.room(), None).await.unwrap();
    assert!(s.songs().is_empty());

    for mode in ["NORMAL", "SHUFFLE_NOREPEAT"] {
        let s = setup(&upto(10), 3, &[101, 102, 103]).await;
        s.set_mode(mode);
        s.fake.at(REMOVE, 0, late());
        s.play(PlayMode::Replace).await.unwrap();
        assert_eq!(sorted(&s.songs()), [101, 102, 103], "{mode}");
        assert_eq!((s.at(), s.state()), (0, "PLAYING"), "{mode}");
    }
    let s = setup(&upto(10), 3, &[101, 102, 103]).await;
    s.fake.at(REMOVE, 0, Event::Refuses(402));
    s.fake.at("RemoveAllTracksFromQueue", 0, Event::LosesAnswer);
    s.play(PlayMode::Replace).await.unwrap();
    assert_eq!(sorted(&s.songs()), [101, 102, 103]);
}

/// Nothing says whether the speaker will still act, so nobody is told to try again.
#[tokio::test]
async fn an_edit_without_any_answer_is_said_to_be_unknown() {
    let unknown = |result| {
        let told = told(result);
        assert!(told.contains("did not say whether"), "{told}");
        assert!(!told.to_lowercase().contains("try again"), "{told}");
        assert!(!told.contains("still in it"), "{told}");
        told
    };
    let s = setup(&upto(5), 3, &[101, 102]).await;
    s.fake.at(REMOVE, 0, Event::NeverArrives);
    let id = s.update_id().await;
    unknown(s.c.remove_from_queue(s.room(), vec![1], id).await);
    s.fake.at(ADD, 0, Event::NeverArrives);
    unknown(s.play(PlayMode::Add).await);
    s.fake.at(REMOVE, 0, Event::NeverArrives);
    unknown(s.play(PlayMode::Replace).await);

    let s = setup(&upto(5), 3, &[101, 102]).await;
    s.fake.at(ADD, 1, Event::NeverArrives);
    let told = unknown(s.play(PlayMode::Replace).await);
    assert!(told.contains("The old queue was cleared"), "{told}");
}

/// Another app's edit can leave the length that ours would have. Only the songs tell them apart.
#[tokio::test]
async fn somebody_elses_edit_is_not_taken_for_ours() {
    let s = setup(&upto(5), 3, &[]).await;
    s.fake.at(REMOVE, 0, Event::NeverArrives);
    s.fake.meanwhile("Browse", 2, |h| {
        let player = h.primary_mut(WORKSHOP);
        player.queue.pop();
        player.queue_update_id += 1;
    });
    let id = s.update_id().await;
    let told = told(s.c.remove_from_queue(s.room(), vec![1], id).await);
    assert!(told.contains("did not say whether"), "{told}");
    assert_eq!(s.songs(), upto(4));
}

#[tokio::test]
async fn a_move_whose_answer_is_lost_is_followed_up() {
    for (event, done) in [(Event::LosesAnswer, true), (Event::NeverArrives, false)] {
        let s = setup(&upto(5), 3, &[]).await;
        s.fake.at(MOVE, 0, event);
        let id = s.update_id().await;
        let result = s.c.move_in_queue(s.room(), 0, 2, 4, id).await;
        if done {
            result.unwrap();
            assert_eq!(s.songs(), [3, 4, 1, 2, 5]);
        } else {
            assert!(told(result).contains("did not say whether"));
            assert_eq!(s.songs(), upto(5));
        }
    }
}

/// Without the answer to one removal, nothing names the queue for the next.
#[tokio::test]
async fn a_removal_in_parts_ends_with_a_lost_answer() {
    let s = setup(&upto(6), 3, &[]).await;
    s.fake.at(REMOVE, 0, Event::LosesAnswer);
    let id = s.update_id().await;
    let told = told(s.c.remove_from_queue(s.room(), vec![0, 5], id).await);
    assert!(told.contains("Only some of the songs were removed"), "{told}");
    assert_eq!(s.songs(), upto(5));
}

#[tokio::test]
async fn play_next_stops_when_something_else_becomes_the_source() {
    for skip in 0..3 {
        let s = setup(&upto(10), 6, &[101, 102, 103]).await;
        s.fake.meanwhile(MOVE, skip, |h| {
            h.primary_mut(WORKSHOP).transport.uri = "x-sonosapi-stream:s1?sid=254".to_owned();
        });
        let result = s.play(PlayMode::Next).await;
        let queue = s.songs();
        let old: Vec<_> = queue.iter().copied().filter(|n| *n < 100).collect();
        assert_eq!(old, upto(10), "{skip}");
        if s.source().starts_with("x-sonosapi-stream:") {
            let told = told(result);
            assert!(told.contains("may not all play next"), "{skip}: {told}");
        }
    }
}

#[tokio::test]
async fn an_addition_is_complete_when_two_looks_agree() {
    let s = setup(&upto(5), 3, &[101, 102]).await;
    s.set_mode("NORMAL");
    s.fake.at(ADD, 0, Event::NeverArrives);
    // The speaker is slow, and the songs arrive one after the other. Two readings come before.
    for (skip, number) in [(2, 101), (3, 102)] {
        s.fake.meanwhile("Browse", skip, move |h| {
            let player = h.primary_mut(WORKSHOP);
            player.queue.push(song(number, " late"));
            player.queue_update_id += 1;
        });
    }
    s.play(PlayMode::Replace).await.unwrap();
    assert_eq!(s.songs(), [101, 102]);
}

#[tokio::test]
async fn a_queue_is_looked_at_again_before_it_is_cleared_another_way() {
    let s = setup(&upto(5), 3, &[101, 102]).await;
    s.fake.at(REMOVE, 0, Event::Refuses(402));
    s.fake.meanwhile(REMOVE, 0, another_added);
    let told = told(s.play(PlayMode::Replace).await);
    assert!(told.contains("the old songs are still in it"), "{told}");
    assert!(s.songs().contains(&77));
}

#[tokio::test]
async fn a_replaced_queue_is_not_returned_to_at_the_old_place() {
    let s = setup(&upto(5), 3, &(101..=105).collect::<Vec<_>>()).await;
    s.radio().await;
    s.play(PlayMode::Replace).await.unwrap();
    // Another app starts a station, before the poller saw the new queue.
    s.fake.state().primary_mut(WORKSHOP).transport.uri = "x-rincon-mp3radio://a".to_owned();
    s.back().await;
    assert_eq!(s.at(), 0);
}

/// Another app gives the lead of the group to another room, at every request of an edit.
#[tokio::test]
async fn an_edit_of_a_room_that_loses_the_lead_touches_no_other_queue() {
    for mode in [PlayMode::Next, PlayMode::Add, PlayMode::Replace] {
        for at in 0..30 {
            let fake = FakeHousehold::start().await;
            {
                let mut state = fake.state();
                let named = [WORKSHOP, BOATHOUSE];
                state.players.retain(|p| named.contains(&p.name.as_str()));
                let ids: Vec<_> = state.players.iter().map(|p| p.id.clone()).collect();
                state.groups.retain(|g| ids.contains(&g.coordinator));
                state.group(&named);
                let player = state.primary_mut(WORKSHOP);
                player.queue = (1..=6).map(|n| song(n, " old")).collect();
                player.transport.play_mode = "SHUFFLE_NOREPEAT".to_owned();
                state.entries.retain(|e| e.parent != PLAYLIST);
                state.entries.extend((101..=103).map(|n| Entry {
                    id: format!("{PLAYLIST}/{n}"),
                    parent: PLAYLIST.to_owned(),
                    ..song(n, " new")
                }));
            }
            let folder = tempfile::tempdir().unwrap();
            let c = controller(&fake, folder.path());
            let (from, to) = (fake.room(WORKSHOP), fake.room(BOATHOUSE));
            let room = RoomId(from.clone());
            c.get_queue(room.clone(), 0, 1).await.unwrap();
            fake.forget_requests();
            // The other room had a queue of its own before, which is not ours to touch.
            fake.meanwhile("*", at, move |h| {
                let led = h.player(&from).queue.clone();
                h.hand_over(&from, &to);
                h.player_mut(&to).queue = (1..=9).map(|n| song(n, " other")).collect();
                h.player_mut(&from).queue = led;
            });
            let result = c.play_item(room, PLAYLIST.into(), mode).await;
            if fake.requests().len() <= at {
                break;
            }
            let state = fake.state();
            let queue = &state.primary(BOATHOUSE).queue;
            let other: Vec<_> = queue.iter().map(|e| number(&e.title)).collect();
            assert_eq!(other, upto(9), "{mode:?} {at}: {result:?}");
        }
    }
}

#[tokio::test]
async fn an_edit_that_waited_goes_to_whoever_leads_then() {
    let fake = FakeHousehold::start().await;
    fake.state().group(&[WORKSHOP, BOATHOUSE]);
    let folder = tempfile::tempdir().unwrap();
    let s = Setup { c: controller(&fake, folder.path()), fake, folder };
    let held = s.held().await;
    let (from, to) = (s.fake.room(WORKSHOP), s.fake.room(BOATHOUSE));
    let (played, ()) = tokio::join!(s.play(PlayMode::Add), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        s.fake.state().hand_over(&from, &to);
        drop(held);
    });
    played.unwrap();
    assert_eq!(s.fake.state().primary(BOATHOUSE).queue.len(), 6);
}

/// Another process does not finish its edit.
#[tokio::test]
async fn nobody_waits_for_ever() {
    let s = setup(&upto(5), 3, &[101]).await;
    let before = s.c.capture_playback(s.room()).await.unwrap();
    let _held = s.held().await;
    let started = std::time::Instant::now();
    assert_eq!(s.play(PlayMode::Add).await, Err(Error::Busy));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(s.songs(), upto(5));
    // A room is put back all the same.
    s.fake.state().primary_mut(WORKSHOP).transport.track = 1;
    s.c.restore_playback(before).await.unwrap();
    assert_eq!(s.current(), "3 old 3");
}

#[tokio::test]
async fn a_room_is_put_back_on_its_song_during_an_edit() {
    for round in 0..20 {
        let s = setup(&upto(30), 15, &(101..=108).collect::<Vec<_>>()).await;
        s.fake.state().scatter = round + 1;
        let before = s.c.capture_playback(s.room()).await.unwrap();
        {
            let mut state = s.fake.state();
            let transport = &mut state.primary_mut(WORKSHOP).transport;
            (transport.uri, transport.track) = ("http://127.0.0.1:9/pc".to_owned(), 1);
        }
        let (_, back) = tokio::join!(s.play(PlayMode::Next), async {
            tokio::time::sleep(Duration::from_millis(5 + round)).await;
            s.c.restore_playback(before).await
        });
        back.unwrap();
        assert_eq!(s.current(), "15 old 15", "round {round}");
    }
}

/// The person pressed first, and the music was still on its way.
#[tokio::test]
async fn a_room_is_not_put_back_over_what_was_just_chosen() {
    let s = setup(&upto(12), 8, &(101..=112).collect::<Vec<_>>()).await;
    let before = s.c.capture_playback(s.room()).await.unwrap();
    s.fake.state().primary_mut(WORKSHOP).transport.uri = "http://127.0.0.1:9/pc".to_owned();
    let (played, back) = tokio::join!(s.play(PlayMode::Replace), async {
        tokio::time::sleep(Duration::from_millis(5)).await;
        s.c.restore_playback(before).await
    });
    played.unwrap();
    back.unwrap();
    assert_eq!((s.at(), s.state()), (0, "PLAYING"));
}

/// As on a full or protected disk: nothing can be written.
#[tokio::test]
async fn music_plays_without_a_data_folder() {
    let s = setup(&upto(5), 3, &[101, 102]).await;
    let file = s.folder.path().join("file");
    std::fs::write(&file, "").unwrap();
    let c = controller(&s.fake, &file.join("data"));
    let play = |item: &str| c.play_item(s.room(), item.into(), PlayMode::Replace);
    play("FV:2/1").await.unwrap();
    c.switch_source(s.room(), SourceChoice::Queue).await.unwrap();
    play(PLAYLIST).await.unwrap();
    assert_eq!(sorted(&s.songs()), [101, 102]);
    c.add_favorite(PLAYLIST.into()).await.unwrap();
    assert_eq!(s.favorites_named("Morning"), 1);
}

#[tokio::test]
async fn a_damaged_history_stops_neither_music_nor_favorites() {
    let s = setup(&upto(5), 3, &[101, 102]).await;
    std::fs::write(s.folder.path().join("history.json"), "{\"version\":1,\"pl").unwrap();
    s.radio().await;
    s.play(PlayMode::Next).await.unwrap();
    s.back().await;
    s.c.play_url(s.room(), "http://127.0.0.1:9/pc".into(), None).await.unwrap();
    s.play(PlayMode::Add).await.unwrap();
    assert_eq!(s.c.list_favorites().await.unwrap().len(), 1);
    s.c.add_favorite(PLAYLIST.into()).await.unwrap();
    assert_eq!(s.c.list_favorites().await.unwrap().len(), 2);
}
