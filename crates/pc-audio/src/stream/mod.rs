//! Turns what an output plays into a web address a speaker can play.

mod server;
mod silence;
pub(crate) mod wav;

use std::{
    net::IpAddr,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use tokio::sync::broadcast;
use wtfsonos_core::{Error, Result, types::OutputId};

pub(crate) use server::{Content, Server, Sound};
use silence::Silence;

use crate::devices::{Capture, Devices};

/// Part of the address of every stream, by which a stream of ours is recognised on a speaker.
pub(crate) const PC_SOUND_PATH: &str = "/wtfsonos/pc-sound/";
/// How often captured sound is passed on.
const STEP: Duration = Duration::from_millis(10);
/// How long to wait before trying an output again that could not be opened.
const RETRY: Duration = Duration::from_secs(1);
/// About five seconds. A speaker further behind skips ahead.
const CHUNKS: usize = 512;

/// Opens streams. The engine's tests replace it.
#[async_trait]
pub(crate) trait Streams: Send + Sync {
    /// Streams what `output` plays, for `speaker` only.
    async fn open(&self, output: &OutputId, speaker: IpAddr) -> Result<Box<dyn Stream>>;
}

/// Ends when dropped.
pub(crate) trait Stream: Send + Sync {
    fn url(&self) -> &str;
    /// True once the speaker has asked for the sound.
    fn fetched(&self) -> bool;
    /// Continues with another output, without a break for the speaker.
    fn follow(&self, output: &OutputId);
}

pub(crate) struct LocalStreams(pub Arc<dyn Devices>);

#[async_trait]
impl Streams for LocalStreams {
    async fn open(&self, output: &OutputId, speaker: IpAddr) -> Result<Box<dyn Stream>> {
        let sound = broadcast::Sender::new(CHUNKS);
        let server =
            Server::start(PC_SOUND_PATH, vec![speaker], Content::Live(sound.clone())).await?;
        let shared =
            Arc::new(Shared { output: Mutex::new(output.clone()), stop: AtomicBool::new(false) });
        let (devices, for_thread) = (self.0.clone(), shared.clone());
        thread::Builder::new()
            .name("pc-sound".to_owned())
            .spawn(move || record(devices.as_ref(), &for_thread, &sound))
            .map_err(|e| Error::PcAudio(e.to_string()))?;
        Ok(Box::new(LocalStream { server, shared }))
    }
}

struct Shared {
    output: Mutex<OutputId>,
    stop: AtomicBool,
}

struct LocalStream {
    server: Server,
    shared: Arc<Shared>,
}

impl Stream for LocalStream {
    fn url(&self) -> &str {
        self.server.url()
    }
    fn fetched(&self) -> bool {
        self.server.fetched()
    }
    fn follow(&self, output: &OutputId) {
        self.shared.output.lock().unwrap_or_else(PoisonError::into_inner).clone_from(output);
    }
}

impl Drop for LocalStream {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Passes on what the output plays, and silence in every gap, also while the output is missing.
fn record(devices: &dyn Devices, shared: &Shared, stream: &Sound) {
    let mut silence = Silence::new(Instant::now());
    let mut current: Option<(OutputId, Box<dyn Capture>)> = None;
    let mut open_at = Instant::now();
    while !shared.stop.load(Ordering::Relaxed) {
        thread::sleep(STEP);
        let wanted = shared.output.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if current.as_ref().is_some_and(|(output, _)| *output != wanted) {
            current = None;
            open_at = Instant::now();
        }
        if current.is_none() && Instant::now() >= open_at {
            match devices.capture(&wanted) {
                Ok(capture) => current = Some((wanted, capture)),
                Err(error) => {
                    tracing::debug!("the output cannot be captured: {error}");
                    open_at = Instant::now() + RETRY;
                }
            }
        }

        let mut sound = Vec::new();
        if let Some((_, capture)) = &mut current
            && let Err(error) = capture.read(&mut sound)
        {
            tracing::debug!("the output stopped: {error}");
            current = None;
            open_at = Instant::now() + RETRY;
        }
        let now = Instant::now();
        if sound.is_empty() {
            sound.resize(silence.missing(now), 0);
        } else {
            silence.sound(now, sound.len());
        }
        if !sound.is_empty() {
            // Fails while no speaker is connected.
            let _ = stream.send(sound.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        time::timeout,
    };

    use super::*;
    use crate::{
        devices::{BYTES_PER_FRAME, FRAMES_PER_SECOND},
        testing::{FakeDevices, SPARE, SPEAKERS},
    };

    /// A speaker that plays what it gets.
    struct Listener(TcpStream);

    impl Listener {
        async fn connect(url: &str) -> Self {
            let (address, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
            let mut stream = TcpStream::connect(address).await.unwrap();
            stream.write_all(format!("GET /{path} HTTP/1.1\r\n\r\n").as_bytes()).await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(stream.read_u8().await.unwrap());
            }
            assert!(head.starts_with(b"HTTP/1.1 200"));
            let mut header = [0; wav::HEADER_BYTES];
            stream.read_exact(&mut header).await.unwrap();
            assert_eq!(&header[..4], b"RIFF");
            Self(stream)
        }

        /// The next samples. Fails when the stream stalls.
        async fn hear(&mut self, time: Duration) -> Vec<i16> {
            let frames = time.as_millis() as usize * FRAMES_PER_SECOND as usize / 1_000;
            let mut sound = vec![0; frames * BYTES_PER_FRAME];
            timeout(time * 3 + Duration::from_secs(1), self.0.read_exact(&mut sound))
                .await
                .expect("the stream stalled")
                .unwrap();
            sound.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect()
        }

        /// Reads on until a whole piece is sound, or silence.
        async fn wait_for(&mut self, audible: bool) {
            for _ in 0..200 {
                let sound = self.hear(Duration::from_millis(20)).await;
                if sound.iter().all(|s| (*s != 0) == audible) {
                    return;
                }
            }
            panic!("audible: {audible} was never heard");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_speaker_hears_the_output_and_silence_in_every_gap() {
        let devices = FakeDevices::default();
        let streams = LocalStreams(Arc::new(devices.clone()));
        let stream = streams.open(&SPARE.into(), Ipv4Addr::LOCALHOST.into()).await.unwrap();
        assert!(!stream.fetched());
        let mut speaker = Listener::connect(stream.url()).await;

        // Nothing plays yet, and the stream runs all the same, at the speed of the clock.
        let started = Instant::now();
        let sound = speaker.hear(Duration::from_millis(800)).await;
        assert!(sound.iter().all(|s| *s == 0));
        let took = started.elapsed();
        assert!(took > Duration::from_millis(500), "{took:?} is faster than the clock");
        assert!(stream.fetched());

        devices.play_on(Some(SPARE));
        speaker.wait_for(true).await;
        let sound = speaker.hear(Duration::from_millis(100)).await;
        assert!(sound.chunks_exact(2).all(|frame| frame[0] == frame[1]), "channels stay in step");
        devices.play_on(None);
        speaker.wait_for(false).await;

        // The output is unplugged, and comes back.
        devices.play_on(Some(SPARE));
        speaker.wait_for(true).await;
        devices.change(|d| d.outputs[0].active = false);
        speaker.wait_for(false).await;
        speaker.hear(Duration::from_millis(300)).await;
        devices.change(|d| d.outputs[0].active = true);
        speaker.wait_for(true).await;

        // The stream moves to another output on the same connection.
        devices.play_on(Some(SPEAKERS));
        speaker.wait_for(false).await;
        stream.follow(&SPEAKERS.into());
        speaker.wait_for(true).await;

        drop(stream);
        let mut rest = Vec::new();
        let ended = timeout(Duration::from_secs(2), speaker.0.read_to_end(&mut rest)).await;
        assert!(ended.is_ok(), "the stream ends with the session");
    }
}
