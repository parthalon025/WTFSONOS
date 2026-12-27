//! Short sounds for announcements, served to the speakers that play them.

use std::{net::SocketAddr, sync::Arc};

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use wtfsonos_core::{
    Error, Result,
    clips::{ClipHost, HostedClip},
    types::Announcement,
};

use crate::stream::{Content, Server, wav};

pub(crate) const CLIP_PATH: &str = "/wtfsonos/clip/";
/// About a minute of speech.
const LONGEST_TEXT: usize = 1_000;

/// Speaks a text and returns a WAV file.
pub(crate) type Voice = fn(&str) -> Result<Vec<u8>>;

pub(crate) struct LocalClips(pub Voice);

#[async_trait]
impl ClipHost for LocalClips {
    async fn host(
        &self,
        announcement: &Announcement,
        speakers: &[SocketAddr],
    ) -> Result<HostedClip> {
        let file = match announcement {
            Announcement::Chime => chime(),
            Announcement::Text { text } => {
                let (text, voice) = (text.trim().to_owned(), self.0);
                if text.is_empty() {
                    return Err(Error::InvalidInput("The announcement is empty.".to_owned()));
                }
                if text.chars().count() > LONGEST_TEXT {
                    let message = format!("An announcement can have {LONGEST_TEXT} characters.");
                    return Err(Error::InvalidInput(message));
                }
                spawn_blocking(move || voice(&text))
                    .await
                    .map_err(|e| Error::System(e.to_string()))??
            }
        };
        let duration = wav::duration(&file)
            .ok_or_else(|| Error::System("the Windows voice made no sound".to_owned()))?;
        let speakers = speakers.iter().map(SocketAddr::ip).collect();
        let file = Content::File(Arc::from(file));
        let server = Server::start(CLIP_PATH, speakers, file).await?;
        Ok(HostedClip { url: server.url().to_owned(), duration, guard: Box::new(server) })
    }
}

/// Two soft bell notes, the second one lower.
fn chime() -> Vec<u8> {
    const RATE: u32 = 44_100;
    const SECONDS: f32 = 1.6;
    // Start in seconds, and pitch in hertz.
    const NOTES: [(f32, f32); 2] = [(0.0, 880.0), (0.45, 659.26)];

    let samples = (RATE as f32 * SECONDS) as u32;
    let data = (0..samples).flat_map(|n| {
        let time = n as f32 / RATE as f32;
        let level: f32 = NOTES
            .iter()
            .filter(|(start, _)| time >= *start)
            .map(|(start, pitch)| {
                let time = time - start;
                // The short rise avoids a click.
                let loudness = (time / 0.005).min(1.0) * (-4.5 * time).exp();
                let wave = |multiple: f32| (std::f32::consts::TAU * pitch * multiple * time).sin();
                loudness * (wave(1.0) + 0.25 * wave(2.0))
            })
            .sum();
        let fade_out = ((SECONDS - time) / 0.05).min(1.0);
        ((level * fade_out * 0.35 * f32::from(i16::MAX)) as i16).to_le_bytes()
    });
    let mut file = wav::header(1, RATE, samples * 2).to_vec();
    file.extend(data);
    file
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    use super::*;

    const SPEAKER: &str = "127.0.0.1:1400";

    fn voice(text: &str) -> Result<Vec<u8>> {
        let mut file = wav::header(1, 1_000, 2_000).to_vec();
        file.extend(text.bytes().cycle().take(2_000));
        Ok(file)
    }

    #[test]
    fn the_chime_is_audible_and_never_clips() {
        let file = chime();
        assert_eq!(wav::duration(&file), Some(Duration::from_millis(1_600)));
        let samples: Vec<i16> = file[wav::HEADER_BYTES..]
            .chunks_exact(2)
            .map(|s| i16::from_le_bytes([s[0], s[1]]))
            .collect();
        let loudest = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((8_000..32_000).contains(&loudest), "{loudest}");
        assert!(samples[0].abs() < 100 && samples.last().unwrap().abs() < 100, "no clicks");
    }

    #[tokio::test]
    async fn a_clip_is_served_until_it_is_dropped() {
        let clips = LocalClips(voice);
        let text = Announcement::Text { text: " Dinner ".to_owned() };
        let clip = clips.host(&text, &[SPEAKER.parse().unwrap()]).await.unwrap();
        assert_eq!(clip.duration, Duration::from_secs(1));

        let (address, path) = clip.url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(format!("GET /{path} HTTP/1.1\r\n\r\n").as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(answer.ends_with(&voice("Dinner").unwrap()));

        let address = address.to_owned();
        drop(clip);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(TcpStream::connect(address).await.is_err());
    }

    #[tokio::test]
    async fn bad_announcements_are_refused() {
        let clips = LocalClips(voice);
        for text in ["  ".to_owned(), "a".repeat(LONGEST_TEXT + 1)] {
            let text = Announcement::Text { text };
            let result = clips.host(&text, &[SPEAKER.parse().unwrap()]).await;
            assert!(matches!(result, Err(Error::InvalidInput(_))));
        }
        assert!(clips.host(&Announcement::Chime, &[]).await.is_err());
    }
}
