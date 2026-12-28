//! A short message over whatever a room is doing. A speaker with the clip service plays its own
//! chime and carries on by itself. For spoken text, and any other speaker, what the room was doing
//! is remembered and put back.

use std::{net::SocketAddr, time::Duration};

use reqwest::header;
use tokio::time::sleep;

use super::{
    queue,
    snapshot::{self, Left},
};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::Service,
    topology::Topology,
    types::{Announcement, RoomId},
};

/// Time for a speaker to fetch the clip and finish it.
const TAIL: Duration = Duration::from_millis(750);
const LONGEST: Duration = Duration::from_secs(60);
/// How long, in seconds, an announcement waits for others.
const LONGEST_WAIT: u64 = 120;
const TIMEOUT: Duration = Duration::from_secs(4);
/// The key community libraries send. The speaker wants one, and does not care whose.
const API_KEY: &str = "123e4567-e89b-12d3-a456-426655440000";

/// Where speakers offer to play clips. Only their built-in chime is confirmed on real speakers. A
/// clip of ours could be accepted and stay silent, so it is never sent this way.
struct ClipService {
    /// Scheme and port. None when it is not to be used.
    endpoint: Option<(&'static str, u16)>,
}

impl ClipService {
    fn on_speakers() -> Self {
        // Development builds may only reach 127.0.0.1, where nothing offers this.
        Self { endpoint: (!crate::loopback_only()).then_some(("https", 1443)) }
    }

    /// False when the speaker did not take the chime, so it is safe to play it another way. An error
    /// means it may be playing.
    async fn chime(&self, room: &RoomId, speaker: SocketAddr, volume: Option<u8>) -> Result<bool> {
        let Some((scheme, port)) = self.endpoint else { return Ok(false) };
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .connect_timeout(TIMEOUT / 2)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            // Speakers sign their own certificates. Nothing secret is sent.
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|e| Error::System(e.to_string()))?;
        let mut body = serde_json::json!({
            "name": "WTFSONOS announcement",
            "appId": crate::APP_ID,
            "clipType": "CHIME",
        });
        if let Some(volume) = volume {
            body["volume"] = volume.into();
        }
        let address = SocketAddr::new(speaker.ip(), port);
        let request = http
            .post(format!("{scheme}://{address}/api/v1/players/{room}/audioClip"))
            .header("X-Sonos-Api-Key", API_KEY)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
        match request.send().await {
            Ok(answer) => Ok(answer.status().is_success()),
            Err(error) if error.is_connect() => Ok(false),
            Err(error) if error.is_timeout() => Err(Error::TimedOut(TIMEOUT)),
            Err(_) => Err(Error::Unreachable),
        }
    }
}

/// How an announcement sounds in each room.
#[derive(Clone, Copy)]
struct Loudness {
    asked: Option<u8>,
    /// Set for assistants. It holds even when no level was asked for.
    cap: Option<u8>,
}

impl Loudness {
    /// The level to set, or none to leave the room as it is.
    async fn level(self, c: &SonosController, room: &RoomId) -> Result<Option<u8>> {
        Ok(match (self.asked, self.cap) {
            (asked, None) => asked,
            (Some(asked), Some(cap)) => Some(asked.min(cap)),
            (None, Some(cap)) => Some(snapshot::volume(c, room).await?.min(cap)),
        })
    }
}

pub async fn announce(
    c: &SonosController,
    rooms: Vec<RoomId>,
    announcement: Announcement,
    volume: Option<u8>,
) -> Result<()> {
    deliver(c, &ClipService::on_speakers(), rooms, announcement, volume).await
}

async fn deliver(
    c: &SonosController,
    service: &ClipService,
    mut rooms: Vec<RoomId>,
    announcement: Announcement,
    volume: Option<u8>,
) -> Result<()> {
    let invalid = |message: &str| Err(Error::InvalidInput(message.to_owned()));
    rooms.sort_unstable();
    rooms.dedup();
    if rooms.is_empty() {
        return invalid("Choose at least one room.");
    }
    if let Announcement::Text { text } = &announcement
        && !(1..=500).contains(&text.trim().chars().count())
    {
        return invalid("Enter a message of up to 500 characters.");
    }
    if volume.is_some_and(|v| v > 100) {
        return invalid("The volume must be 0 to 100.");
    }

    // One at a time: a second announcement would remember the first as what to go back to.
    let turn = super::turn(c, "announcements", super::limit(LONGEST_WAIT)).await;
    let _turn = turn.map_err(|_| Error::Announcing)?;
    let topology = c.household.refresh().await?;
    let addressed = speakers(&topology, &rooms)?;
    // The clip service does not go through `call`, so the cap is applied here.
    let cap = c.household.assistant_limits()?.map(|limits| limits.volume_cap);
    let loudness = Loudness { asked: volume, cap };

    let mut others = Vec::new();
    let mut outcome = Ok(());
    if announcement == Announcement::Chime {
        for room in &rooms {
            let speaker = topology.room(room)?.primary().address;
            // One room that fails must not silence the rest.
            let taken = match loudness.level(c, room).await {
                Ok(level) => service.chime(room, speaker, level).await,
                Err(error) => Err(error),
            };
            match taken {
                Ok(true) => {}
                Ok(false) => others.push(room.clone()),
                Err(error) => outcome = Err(error),
            }
        }
    } else {
        others = rooms;
    }
    if others.is_empty() {
        return outcome;
    }
    let clips = c.clips.as_ref().ok_or_else(|| Error::NotSupported("announcements".into()))?;
    let clip = clips.host(&announcement, &addressed).await?;
    let length = clip.duration.min(LONGEST) + TAIL;
    outcome.and(play_and_restore(c, &others, &clip.url, length, loudness).await)
}

/// Those that may fetch the clip: the rooms, and whoever leads their groups.
fn speakers(topology: &Topology, rooms: &[RoomId]) -> Result<Vec<SocketAddr>> {
    let mut speakers = Vec::new();
    for room in rooms {
        speakers.push(topology.room(room)?.primary().address);
        speakers.push(topology.group_of(room)?.coordinator().primary().address);
    }
    speakers.sort_unstable();
    speakers.dedup();
    Ok(speakers)
}

/// Who does what for the length of the clip.
#[derive(Default)]
struct Cast {
    /// Are given the clip to play.
    sources: Vec<RoomId>,
    /// Hear it: the rooms that were asked for.
    listeners: Vec<RoomId>,
    /// Step out of a group so that they do not.
    bystanders: Vec<RoomId>,
}

impl Cast {
    /// A group led by a wanted room plays it as one. Wanted rooms of another group step out and
    /// play it themselves.
    fn new(topology: &Topology, wanted: &[RoomId]) -> Self {
        let mut cast = Self::default();
        for group in &topology.groups {
            let (asked, rest): (Vec<_>, Vec<_>) =
                group.rooms.iter().map(|r| &r.id).partition(|id| wanted.contains(id));
            let lead = &group.coordinator().id;
            if asked.contains(&lead) {
                cast.sources.push(lead.clone());
                cast.bystanders.extend(rest.into_iter().cloned());
            } else {
                cast.sources.extend(asked.iter().copied().cloned());
            }
            cast.listeners.extend(asked.into_iter().cloned());
        }
        cast
    }
}

async fn play_and_restore(
    c: &SonosController,
    rooms: &[RoomId],
    url: &str,
    length: Duration,
    loudness: Loudness,
) -> Result<()> {
    let topology = c.household.refresh().await?;
    let mut outcome = Ok(());
    // Everything is remembered before anything changes. A room that does not answer is left out.
    let mut snapshots = Vec::new();
    let mut answering = Vec::new();
    for room in rooms {
        match snapshot::capture_playback(c, room.clone()).await {
            Ok(snapshot) => {
                snapshots.push(snapshot);
                answering.push(room.clone());
            }
            Err(error) => outcome = Err(error),
        }
    }
    let mut cast = Cast::new(&topology, &answering);
    let mut leaving = Vec::new();
    for room in std::mem::take(&mut cast.bystanders) {
        match snapshot::capture_playback(c, room.clone()).await {
            Ok(snapshot) => {
                snapshots.push(snapshot);
                leaving.push(room);
            }
            Err(error) => outcome = Err(error),
        }
    }
    cast.bystanders = leaving;

    outcome = outcome.and(perform(c, &cast, url, length, loudness).await);
    // Leaders first, so that those who rejoin find them as they were.
    snapshots.sort_by_key(|s| s.coordinator != s.room);
    for snapshot in snapshots {
        let lead = format!("x-rincon:{}", snapshot.coordinator);
        let left = if cast.sources.contains(&snapshot.room) {
            Left::With(url)
        } else if cast.bystanders.contains(&snapshot.room) {
            Left::Silent
        } else {
            Left::With(&lead)
        };
        outcome = outcome.and(snapshot::restore(c, &snapshot, left).await);
    }
    outcome
}

async fn perform(
    c: &SonosController,
    cast: &Cast,
    url: &str,
    length: Duration,
    loudness: Loudness,
) -> Result<()> {
    for room in &cast.bystanders {
        let action = "BecomeCoordinatorOfStandaloneGroup";
        c.household.call(To::Room(room), Service::AvTransport, action, &[]).await?;
    }
    let mut outcome = Ok(());
    for room in &cast.listeners {
        outcome = outcome.and(make_audible(c, room, loudness).await);
    }
    // Without the right level a room must not play it at all.
    outcome?;
    let mut outcome = Ok(());
    let mut started = false;
    for room in &cast.sources {
        match start_clip(c, room, url).await {
            Ok(()) => started = true,
            Err(error) => outcome = Err(error),
        }
    }
    if started {
        sleep(length).await;
    }
    outcome
}

async fn make_audible(c: &SonosController, room: &RoomId, loudness: Loudness) -> Result<()> {
    if let Some(level) = loudness.level(c, room).await? {
        snapshot::set_volume(c, room, level).await?;
    }
    snapshot::set_mute(c, room, false).await
}

async fn start_clip(c: &SonosController, room: &RoomId, url: &str) -> Result<()> {
    queue::set_source(c, To::Room(room), url, "").await?;
    queue::start(c, To::Room(room)).await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as StdMutex};

    use async_trait::async_trait;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use wtfsonos_fake::{FakeHousehold, rooms::*};

    use super::*;
    use crate::{
        Caller, ControllerConfig,
        clips::{ClipHost, HostedClip},
        discovery::StaticDiscovery,
        store::Store,
    };

    const URL: &str = "http://127.0.0.1:9/clip.wav";

    struct Clips;

    #[async_trait]
    impl ClipHost for Clips {
        async fn host(&self, _: &Announcement, _: &[SocketAddr]) -> Result<HostedClip> {
            let duration = Duration::from_millis(10);
            Ok(HostedClip { url: URL.to_owned(), duration, guard: Box::new(()) })
        }
    }

    /// A clip service that answers every request with `status` and keeps what it was sent.
    async fn clip_service(status: u16) -> (ClipService, Arc<StdMutex<Vec<String>>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(StdMutex::new(Vec::new()));
        let kept = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut bytes = Vec::new();
                while !String::from_utf8_lossy(&bytes).ends_with('}') {
                    if stream.read_buf(&mut bytes).await.unwrap() == 0 {
                        break;
                    }
                }
                kept.lock().unwrap().push(String::from_utf8_lossy(&bytes).into_owned());
                let answer = format!(
                    "HTTP/1.1 {status} x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        (ClipService { endpoint: Some(("http", port)) }, requests)
    }

    async fn setup(caller: Caller) -> (FakeHousehold, SonosController, tempfile::TempDir) {
        let fake = FakeHousehold::start().await;
        let folder = tempfile::tempdir().unwrap();
        let controller = SonosController::new(ControllerConfig {
            caller,
            store: Store::new(folder.path()),
            discovery: Arc::new(StaticDiscovery(fake.addresses())),
            clips: Some(Arc::new(Clips)),
            timeout: Duration::from_secs(2),
        })
        .unwrap();
        (fake, controller, folder)
    }

    async fn announce_in(
        fake: &FakeHousehold,
        controller: &SonosController,
        service: &ClipService,
        volume: Option<u8>,
    ) -> Result<()> {
        let room = RoomId(fake.room(WORKSHOP));
        deliver(controller, service, vec![room], Announcement::Chime, volume).await
    }

    #[tokio::test]
    async fn spoken_text_never_depends_on_the_clip_service() {
        let (fake, controller, _folder) = setup(Caller::Person).await;
        let (service, requests) = clip_service(200).await;
        let room = RoomId(fake.room(WORKSHOP));
        let text = Announcement::Text { text: "Dinner".to_owned() };
        deliver(&controller, &service, vec![room], text, None).await.unwrap();

        assert!(requests.lock().unwrap().is_empty());
        assert!(fake.commands().iter().any(|r| r.arg("CurrentURI") == Some(URL)));
        assert!(fake.state().primary(WORKSHOP).plays_queue());
    }

    #[tokio::test]
    async fn a_speaker_with_the_clip_service_is_not_interrupted() {
        let (fake, controller, _folder) = setup(Caller::Person).await;
        let (service, requests) = clip_service(200).await;
        announce_in(&fake, &controller, &service, Some(35)).await.unwrap();

        let request = requests.lock().unwrap().remove(0);
        let room = fake.room(WORKSHOP);
        assert!(request.starts_with(&format!("POST /api/v1/players/{room}/audioClip ")));
        assert!(request.contains("\"clipType\":\"CHIME\""), "{request}");
        assert!(request.contains("\"volume\":35"), "{request}");
        assert!(fake.commands().is_empty());
    }

    #[tokio::test]
    async fn a_refused_chime_is_played_the_other_way() {
        let (fake, controller, _folder) = setup(Caller::Person).await;
        let (service, requests) = clip_service(404).await;
        announce_in(&fake, &controller, &service, None).await.unwrap();

        assert_eq!(requests.lock().unwrap().len(), 1);
        let sent = fake.commands();
        assert!(sent.iter().any(|r| r.arg("CurrentURI") == Some(URL)));
        assert!(fake.state().primary(WORKSHOP).plays_queue());
    }

    #[tokio::test]
    async fn an_assistant_cannot_announce_above_the_cap() {
        let (fake, controller, _folder) = setup(Caller::Assistant).await;
        let (service, requests) = clip_service(200).await;
        announce_in(&fake, &controller, &service, Some(90)).await.unwrap();
        fake.state().primary_mut(WORKSHOP).volume = 80;
        announce_in(&fake, &controller, &service, None).await.unwrap();

        for request in requests.lock().unwrap().iter() {
            assert!(request.contains("\"volume\":60"), "{request}");
        }
    }

    #[tokio::test]
    async fn without_the_clip_service_nothing_is_asked_of_it() {
        let service = ClipService::on_speakers();
        assert!(service.endpoint.is_none(), "tests must not reach port 1443");
    }
}
