//! A web server for one piece of sound, on one address, for named speakers only.

use std::{
    io,
    net::{IpAddr, SocketAddr, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::broadcast::{self, error::RecvError},
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use wtfsonos_core::{Error, Result, loopback_only};

use super::wav;
use crate::devices::FRAMES_PER_SECOND;

const LONGEST_REQUEST: usize = 8 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// A speaker that takes nothing for this long is gone.
const SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// A speaker opens two at most: one to look at the header and one to play.
const MOST_CONNECTIONS: usize = 8;
/// A WAV file cannot be longer. It lasts six hours; then the speaker stops and is started again.
const ENDLESS: u32 = u32::MAX;

pub(crate) type Sound = broadcast::Sender<Arc<[u8]>>;

#[derive(Clone)]
pub(crate) enum Content {
    /// A WAV file that does not end, from the moment a speaker connects.
    Live(Sound),
    /// A finished WAV file.
    File(Arc<[u8]>),
}

/// Stops serving when dropped, and closes every connection.
pub(crate) struct Server {
    url: String,
    fetched: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl Server {
    /// `folder` starts and ends with a slash. The rest of the path cannot be guessed.
    pub async fn start(folder: &str, speakers: Vec<IpAddr>, content: Content) -> Result<Self> {
        let first = speakers.first().ok_or(Error::NoSpeakers)?;
        let listener = TcpListener::bind((address_towards(*first)?, 0)).await.map_err(network)?;
        Self::on(listener, folder, speakers, content)
    }

    fn on(
        listener: TcpListener,
        folder: &str,
        speakers: Vec<IpAddr>,
        content: Content,
    ) -> Result<Self> {
        let address = listener.local_addr().map_err(network)?;
        let path = format!("{folder}{}.wav", secret()?);
        let url = format!("http://{address}{path}");
        let fetched = Arc::new(AtomicBool::new(false));
        let served = Served { path, content, fetched: fetched.clone() };
        let task = tokio::spawn(accept(listener, speakers, Arc::new(served)));
        Ok(Self { url, fetched, task })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// True once a speaker has asked for the sound.
    pub fn fetched(&self) -> bool {
        self.fetched.load(Ordering::Relaxed)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Served {
    path: String,
    content: Content,
    fetched: Arc<AtomicBool>,
}

async fn accept(listener: TcpListener, speakers: Vec<IpAddr>, served: Arc<Served>) {
    let mut connections = JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        match listener.accept().await {
            Ok((stream, from)) => {
                if speakers.contains(&from.ip()) && connections.len() < MOST_CONNECTIONS {
                    connections.spawn(answer(stream, served.clone()));
                }
            }
            Err(error) => {
                tracing::warn!("PC sound cannot accept a connection: {error}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn answer(mut stream: TcpStream, served: Arc<Served>) {
    let Ok(Some(request)) = timeout(REQUEST_TIMEOUT, read_request(&mut stream)).await else {
        return;
    };
    // An error only means that the speaker hung up.
    let _ = respond(&mut stream, &request, &served).await;
    let _ = stream.shutdown().await;
}

/// The request up to the empty line. Speakers send no body.
async fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        if request.len() > LONGEST_REQUEST || stream.read_buf(&mut request).await.ok()? == 0 {
            return None;
        }
    }
    String::from_utf8(request).ok()
}

async fn respond(stream: &mut TcpStream, request: &str, served: &Served) -> io::Result<()> {
    let mut words = request.lines().next().unwrap_or_default().split(' ');
    let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    if path != served.path {
        return stream.write_all(&head("404 Not Found", 0)).await;
    }
    if method != "GET" && method != "HEAD" {
        return stream.write_all(&head("405 Method Not Allowed", 0)).await;
    }
    let length = match &served.content {
        Content::Live(_) => ENDLESS as usize,
        Content::File(file) => file.len(),
    };
    // Listen first, so that nothing is missed while the head is sent.
    let live = match &served.content {
        Content::Live(sound) => Some(sound.subscribe()),
        Content::File(_) => None,
    };
    send(stream, &head("200 OK", length)).await?;
    if method == "HEAD" {
        return Ok(());
    }
    served.fetched.store(true, Ordering::Relaxed);
    match (live, &served.content) {
        (Some(sound), _) => send_live(stream, sound, length).await,
        (None, Content::File(file)) => send(stream, file).await,
        (None, Content::Live(_)) => Ok(()),
    }
}

/// Sends sound as it is made, exactly `length` bytes at most.
async fn send_live(
    stream: &mut TcpStream,
    mut sound: broadcast::Receiver<Arc<[u8]>>,
    length: usize,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let header = wav::header(2, FRAMES_PER_SECOND, ENDLESS - 36);
    send(stream, &header).await?;
    let mut left = length - header.len();
    while left > 0 {
        match sound.recv().await {
            Ok(chunk) => {
                let chunk = &chunk[..chunk.len().min(left)];
                send(stream, chunk).await?;
                left -= chunk.len();
            }
            // The speaker was slow. Skipping whole chunks keeps the delay short.
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => break,
        }
    }
    Ok(())
}

async fn send(stream: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    timeout(SEND_TIMEOUT, stream.write_all(bytes)).await?
}

fn head(status: &str, length: usize) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nServer: WTFSONOS\r\nContent-Type: audio/wav\r\n\
         Content-Length: {length}\r\nCache-Control: no-store\r\n\
         TransferMode.dlna.org: Streaming\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

/// This PC's address on the network that leads to a speaker. Sends nothing.
fn address_towards(speaker: IpAddr) -> Result<IpAddr> {
    if loopback_only() && !speaker.is_loopback() {
        return Err(Error::NotSupported("PC sound during development".to_owned()));
    }
    let any = if speaker.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(any).map_err(network)?;
    socket.connect(SocketAddr::new(speaker, 1400)).map_err(|_| Error::Unreachable)?;
    Ok(socket.local_addr().map_err(network)?.ip())
}

fn secret() -> Result<String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(network)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn network(error: impl std::fmt::Display) -> Error {
    Error::PcAudio(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    async fn request(server: &Server, request: &str) -> Vec<u8> {
        let address = server.url.strip_prefix("http://").unwrap().split('/').next().unwrap();
        let mut stream = TcpStream::connect(address).await.unwrap();
        // A refused connection may already be closed.
        let _ = stream.write_all(request.as_bytes()).await;
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        answer
    }

    fn path(server: &Server) -> String {
        format!("/{}", server.url.splitn(4, '/').nth(3).unwrap())
    }

    async fn file(speakers: Vec<IpAddr>) -> Server {
        Server::start("/clip/", speakers, Content::File(Arc::from(*b"sound"))).await.unwrap()
    }

    #[tokio::test]
    async fn a_file_is_served_only_at_its_secret_path() {
        let server = file(vec![HERE]).await;
        assert!(!server.fetched());
        let path = path(&server);
        assert!(path.starts_with("/clip/") && path.len() > 32 + "/clip/".len());

        let wrong = request(&server, "GET /clip/ HTTP/1.1\r\n\r\n").await;
        assert!(wrong.starts_with(b"HTTP/1.1 404"));
        let post = request(&server, &format!("POST {path} HTTP/1.1\r\n\r\n")).await;
        assert!(post.starts_with(b"HTTP/1.1 405"));
        let head =
            String::from_utf8(request(&server, &format!("HEAD {path} HTTP/1.1\r\n\r\n")).await);
        assert!(head.unwrap().ends_with("\r\n\r\n"));
        assert!(!server.fetched(), "none of these took the sound");

        let answer =
            String::from_utf8(request(&server, &format!("GET {path} HTTP/1.1\r\n\r\n")).await);
        let answer = answer.unwrap();
        assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("Content-Length: 5\r\n"));
        assert!(answer.ends_with("\r\n\r\nsound"));
        assert!(server.fetched());
    }

    #[tokio::test]
    async fn other_addresses_get_no_answer() {
        let known = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));
        let listener = TcpListener::bind((HERE, 0)).await.unwrap();
        let sound = Content::File(Arc::from(*b"sound"));
        let server = Server::on(listener, "/clip/", vec![known], sound).unwrap();
        let ask = format!("GET {} HTTP/1.1\r\n\r\n", path(&server));
        assert!(request(&server, &ask).await.is_empty());
        assert!(!server.fetched());
    }

    #[tokio::test]
    async fn dropping_the_server_ends_the_stream() {
        let (sound, _) = broadcast::channel(8);
        let live = Content::Live(sound.clone());
        let server = Server::start("/live/", vec![HERE], live).await.unwrap();
        let ask = format!("GET {} HTTP/1.1\r\n\r\n", path(&server));
        let reading = async { request(&server, &ask).await };
        let feeding = async {
            while !server.fetched() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            sound.send(Arc::from([7; 400])).unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            server.task.abort();
        };
        let (answer, ()) = tokio::join!(reading, feeding);
        let body = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert_eq!(&answer[body..body + 4], b"RIFF");
        assert_eq!(answer[body + wav::HEADER_BYTES..], [7; 400]);
        assert!(String::from_utf8_lossy(&answer[..body]).contains("Content-Length: 4294967295"));
    }

    #[test]
    fn addresses_outside_this_pc_are_refused_in_tests() {
        assert!(loopback_only());
        assert!(address_towards(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))).is_err());
    }
}
