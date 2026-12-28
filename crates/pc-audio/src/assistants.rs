//! Lets the MCP server, which is another process of the same user, reach PC sound in the tray app.
//! One named pipe connection carries one request and one answer, each a line of JSON.

use std::{io, sync::Arc, time::Duration};

use async_trait::async_trait;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use wtfsonos_core::{
    APP_ID, Error, ErrorKind, ErrorReport, Result,
    types::{AudioOutput, PcAudioRoute, PcAudioStatus, RoomId},
};

use crate::PcAudio;

const LONGEST_LINE: u64 = 256 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Starting takes several requests to a speaker, and each may take a few seconds.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);
/// `ERROR_PIPE_BUSY`
const PIPE_BUSY: i32 = 231;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Request {
    Outputs,
    Status,
    SetRoute(Option<PcAudioRoute>),
    SendNow { room: RoomId, only_this_room: bool },
    Stop,
}

/// Pipes are shared by all users of a PC, so each user has an own name.
pub(crate) fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\{APP_ID}.pc-sound.{user}")
}

/// Windows lets other users read from this pipe at most, and never write a request to it. Other
/// computers are refused.
pub(crate) async fn serve(pc_audio: Arc<dyn PcAudio>, pipe: &str) -> Result<()> {
    let mut requests = JoinSet::new();
    // Fails if another program already took the name.
    let mut next = ServerOptions::new().first_pipe_instance(true).create(pipe).map_err(failed)?;
    loop {
        next.connect().await.map_err(failed)?;
        let current = next;
        next = ServerOptions::new().create(pipe).map_err(failed)?;
        while requests.try_join_next().is_some() {}
        requests.spawn(answer(current, pc_audio.clone()));
    }
}

async fn answer(mut pipe: NamedPipeServer, pc_audio: Arc<dyn PcAudio>) {
    let Ok(Ok(request)) = timeout(REQUEST_TIMEOUT, read_line(&mut pipe)).await else { return };
    let line = match serde_json::from_str(&request) {
        Ok(Request::Outputs) => to_line(&pc_audio.outputs().await),
        Ok(Request::Status) => to_line(&pc_audio.status().await),
        Ok(Request::SetRoute(route)) => to_line(&pc_audio.set_route(route).await),
        Ok(Request::SendNow { room, only_this_room }) => {
            to_line(&pc_audio.send_now(room, only_this_room).await)
        }
        Ok(Request::Stop) => to_line(&pc_audio.stop().await),
        // From another version of the program, after an update.
        Err(_) => to_line(&Err::<(), _>(restart_needed())),
    };
    if pipe.write_all(&line).await.is_ok() {
        // Closing a pipe discards what the other side has not read yet. It closes first.
        let _ = timeout(REQUEST_TIMEOUT, pipe.read_u8()).await;
    }
}

pub(crate) struct AppPcAudio(pub String);

impl AppPcAudio {
    async fn ask<T: DeserializeOwned>(&self, request: Request) -> Result<T> {
        let mut pipe = self.connect().await?;
        let talk = async {
            pipe.write_all(&to_line(&request)).await?;
            read_line(&mut pipe).await
        };
        let line = timeout(ANSWER_TIMEOUT, talk)
            .await
            .map_err(|_| Error::System("WTFSONOS did not answer".to_owned()))?
            // It was closed while it answered.
            .map_err(|_| Error::AppNotRunning)?;
        let answer: Result<T, ErrorReport> =
            serde_json::from_str(&line).map_err(|_| restart_needed())?;
        answer.map_err(from_report)
    }

    async fn connect(&self) -> Result<NamedPipeClient> {
        let started = Instant::now();
        loop {
            match ClientOptions::new().open(&self.0) {
                Ok(pipe) => return Ok(pipe),
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Error::AppNotRunning),
                Err(e)
                    if e.raw_os_error() == Some(PIPE_BUSY) && started.elapsed() < BUSY_TIMEOUT =>
                {
                    sleep(Duration::from_millis(20)).await;
                }
                Err(e) => return Err(failed(e)),
            }
        }
    }
}

#[async_trait]
impl PcAudio for AppPcAudio {
    async fn outputs(&self) -> Result<Vec<AudioOutput>> {
        self.ask(Request::Outputs).await
    }
    async fn status(&self) -> Result<PcAudioStatus> {
        self.ask(Request::Status).await
    }
    async fn set_route(&self, route: Option<PcAudioRoute>) -> Result<PcAudioStatus> {
        self.ask(Request::SetRoute(route)).await
    }
    async fn send_now(&self, room: RoomId, only_this_room: bool) -> Result<PcAudioStatus> {
        self.ask(Request::SendNow { room, only_this_room }).await
    }
    async fn stop(&self) -> Result<PcAudioStatus> {
        self.ask(Request::Stop).await
    }
}

fn to_line(value: &impl Serialize) -> Vec<u8> {
    // These types always serialize. An empty line would be reported by the other side.
    let mut line = serde_json::to_vec(value).unwrap_or_default();
    line.push(b'\n');
    line
}

async fn read_line(pipe: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(pipe.take(LONGEST_LINE)).read_line(&mut line).await?;
    if line.ends_with('\n') { Ok(line) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

/// Turns a report back into the error it was made from. Only details that change nothing for the
/// reader, such as a number of seconds, are lost.
fn from_report(report: ErrorReport) -> Error {
    let plain = [
        Error::NoSpeakers,
        Error::RoomNotFound,
        Error::ItemNotFound,
        Error::UpnpDisabled,
        Error::TransitionUnavailable,
        Error::UnsupportedFormat,
        Error::Announcing,
        Error::NewerData,
        Error::AppNotRunning,
    ];
    if let Some(error) = plain.into_iter().find(|e| e.report() == report) {
        return error;
    }
    let detail = |empty: Error| {
        let whole = empty.to_string();
        let start = whole.trim_end_matches('.');
        let detail = report.message.strip_prefix(start).unwrap_or(&report.message);
        detail.trim_end_matches('.').to_owned()
    };
    match report.kind {
        ErrorKind::Unreachable => Error::Unreachable,
        ErrorKind::PcAudio => Error::PcAudio(detail(Error::PcAudio(String::new()))),
        ErrorKind::System => Error::System(detail(Error::System(String::new()))),
        _ => Error::InvalidInput(report.message),
    }
}

fn restart_needed() -> Error {
    Error::System("WTFSONOS was updated and must be restarted".to_owned())
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::System(error.to_string().trim_end_matches('.').to_owned())
}

#[cfg(test)]
mod tests {
    use wtfsonos_core::types::PcAudioState;

    use super::*;

    /// Answers with whatever it was given last.
    struct Scripted(Result<PcAudioStatus>);

    #[async_trait]
    impl PcAudio for Scripted {
        async fn outputs(&self) -> Result<Vec<AudioOutput>> {
            Ok(vec![AudioOutput {
                id: "one".into(),
                name: "Digital Output".to_owned(),
                is_default: false,
                active: true,
            }])
        }
        async fn status(&self) -> Result<PcAudioStatus> {
            self.0.clone()
        }
        async fn set_route(&self, route: Option<PcAudioRoute>) -> Result<PcAudioStatus> {
            Ok(PcAudioStatus { route, state: PcAudioState::Waiting })
        }
        async fn send_now(&self, room: RoomId, only: bool) -> Result<PcAudioStatus> {
            assert!(only);
            Ok(PcAudioStatus { route: None, state: PcAudioState::Streaming { room } })
        }
        async fn stop(&self) -> Result<PcAudioStatus> {
            Ok(PcAudioStatus::default())
        }
    }

    fn unique(name: &str) -> String {
        format!("{}.test-{name}-{}", pipe_name(), std::process::id())
    }

    #[tokio::test]
    async fn every_request_crosses_the_pipe() {
        let pipe = unique("requests");
        let app = Arc::new(Scripted(Ok(PcAudioStatus::default())));
        let client = AppPcAudio(pipe.clone());
        assert_eq!(client.status().await, Err(Error::AppNotRunning));

        let serving = tokio::spawn(async move { serve(app, &pipe).await });
        while client.status().await.is_err() {
            sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(client.outputs().await.unwrap()[0].name, "Digital Output");
        let route = PcAudioRoute {
            output: "one".into(),
            room: "A".into(),
            rename_output: true,
            only_this_room: true,
        };
        let status = client.set_route(Some(route.clone())).await.unwrap();
        assert_eq!((status.route, status.state), (Some(route), PcAudioState::Waiting));
        assert_eq!(client.set_route(None).await.unwrap().route, None);
        let status = client.send_now("B".into(), true).await.unwrap();
        assert_eq!(status.state, PcAudioState::Streaming { room: "B".into() });
        assert_eq!(client.stop().await.unwrap(), PcAudioStatus::default());

        let client = Arc::new(client);
        let mut at_once = JoinSet::new();
        for _ in 0..20 {
            let client = client.clone();
            at_once.spawn(async move { client.status().await });
        }
        assert!(at_once.join_all().await.iter().all(Result::is_ok));
        serving.abort();
        let _ = serving.await;
        assert_eq!(client.status().await, Err(Error::AppNotRunning));
    }

    #[tokio::test]
    async fn errors_arrive_as_they_were() {
        for (n, error) in [
            Error::RoomNotFound,
            Error::UpnpDisabled,
            Error::Unreachable,
            Error::PcAudio("that output is gone".to_owned()),
            Error::System("no".to_owned()),
            Error::InvalidInput("Not that.".to_owned()),
        ]
        .into_iter()
        .enumerate()
        {
            let pipe = unique(&format!("errors-{n}"));
            let client = AppPcAudio(pipe.clone());
            let app = Arc::new(Scripted(Err(error.clone())));
            let serving = tokio::spawn(async move { serve(app, &pipe).await });
            let answer = loop {
                match client.status().await {
                    Err(Error::AppNotRunning) => sleep(Duration::from_millis(5)).await,
                    answer => break answer,
                }
            };
            assert_eq!(answer, Err(error));
            serving.abort();
        }
    }

    #[tokio::test]
    async fn a_name_that_is_taken_is_an_error() {
        let pipe = unique("taken");
        let _other = ServerOptions::new().first_pipe_instance(true).create(&pipe).unwrap();
        let app = Arc::new(Scripted(Ok(PcAudioStatus::default())));
        assert!(serve(app, &pipe).await.is_err());
    }
}
