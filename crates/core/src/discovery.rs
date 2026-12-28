//! Finds speakers: an SSDP search from every IPv4 adapter, speakers added by address, and the
//! rooms found last time.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use async_trait::async_trait;
use socket2::SockRef;
use tokio::{
    net::{UdpSocket, lookup_host},
    sync::mpsc,
    task::JoinSet,
    time::{Instant, timeout_at},
};

use crate::{
    error::{Error, Result},
    loopback_only,
    store::{LastSystem, Store},
    topology::{SONOS_PORT, address_in_url},
    types::Settings,
};

/// The SSDP multicast group.
const SSDP_ADDRESS: SocketAddr =
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);

const SEARCH: &str = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\n\
    MAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";

/// Finds speakers. One answer is enough: a speaker lists all the others.
#[async_trait]
pub trait Discovery: Send + Sync {
    /// Addresses of speakers that may answer. Empty when none were found.
    async fn find(&self) -> Result<Vec<SocketAddr>>;
}

/// Always gives the same addresses. For tests.
#[derive(Debug, Clone, Default)]
pub struct StaticDiscovery(pub Vec<SocketAddr>);

#[async_trait]
impl Discovery for StaticDiscovery {
    async fn find(&self) -> Result<Vec<SocketAddr>> {
        Ok(self.0.clone())
    }
}

/// Speakers added by address, the last known rooms and a new search, all together.
pub struct NetworkDiscovery {
    store: Store,
    search: SsdpDiscovery,
}

impl NetworkDiscovery {
    pub fn new(store: Store) -> Self {
        Self::with_search(store, SsdpDiscovery::default())
    }

    pub fn with_search(store: Store, search: SsdpDiscovery) -> Self {
        Self { store, search }
    }
}

#[async_trait]
impl Discovery for NetworkDiscovery {
    async fn find(&self) -> Result<Vec<SocketAddr>> {
        // A damaged file must not stop the search. The commands that change it report it.
        let manual = self.store.read::<Settings>().unwrap_or_default().manual_speakers;
        let mut found = self.store.read::<LastSystem>().unwrap_or_default().addresses;
        for address in manual {
            match resolve(&address).await {
                Ok(addresses) => found.extend(addresses),
                Err(error) => tracing::warn!("a speaker added by address: {error}"),
            }
        }
        match self.search.find().await {
            Ok(addresses) => found.extend(addresses),
            Err(error) => tracing::warn!("the network search failed: {error}"),
        }
        found.retain(|a| allowed(a.ip()));
        found.sort_unstable();
        found.dedup();
        Ok(found)
    }
}

/// An SSDP search. It goes out from every IPv4 adapter, because Windows otherwise picks one, which
/// is often a virtual one that no speaker is on.
#[derive(Debug, Clone)]
pub struct SsdpDiscovery {
    target: SocketAddr,
    /// The longest to wait for a first answer.
    wait: Duration,
    /// How long to wait for more answers after the first.
    linger: Duration,
}

impl Default for SsdpDiscovery {
    fn default() -> Self {
        Self::at(SSDP_ADDRESS)
    }
}

impl SsdpDiscovery {
    /// Searches by asking `target` instead of the multicast group.
    pub fn at(target: SocketAddr) -> Self {
        Self { target, wait: Duration::from_secs(2), linger: Duration::from_millis(200) }
    }

    async fn sources(&self) -> Vec<Ipv4Addr> {
        if self.target.ip().is_loopback() { vec![Ipv4Addr::LOCALHOST] } else { adapters().await }
    }
}

#[async_trait]
impl Discovery for SsdpDiscovery {
    async fn find(&self) -> Result<Vec<SocketAddr>> {
        // Anything but 127.0.0.1 leaves this PC, which development builds must not do.
        if !allowed(self.target.ip()) {
            return Ok(Vec::new());
        }

        let (found, mut answers) = mpsc::channel(64);
        let mut searches = JoinSet::new();
        for source in self.sources().await {
            searches.spawn(search(source, self.target, found.clone()));
        }
        drop(found);

        let mut deadline = Instant::now() + self.wait;
        let mut speakers = Vec::new();
        while let Ok(Some(speaker)) = timeout_at(deadline, answers.recv()).await {
            if speakers.is_empty() {
                deadline = deadline.min(Instant::now() + self.linger);
            }
            if !speakers.contains(&speaker) {
                speakers.push(speaker);
            }
        }
        Ok(speakers)
    }
}

/// Sends the search from one adapter and passes on each speaker that answers. An adapter that
/// cannot send is skipped.
async fn search(source: Ipv4Addr, target: SocketAddr, found: mpsc::Sender<SocketAddr>) {
    let Ok(socket) = UdpSocket::bind((source, 0)).await else { return };
    if target.ip().is_multicast() {
        let options = SockRef::from(&socket);
        if options.set_multicast_if_v4(&source).is_err() {
            return;
        }
        let _ = options.set_multicast_ttl_v4(4);
    }
    // Twice, because UDP may lose one.
    for _ in 0..2 {
        if socket.send_to(SEARCH.as_bytes(), target).await.is_err() {
            return;
        }
    }
    let mut buffer = [0; 2048];
    let mut failures = 0;
    while failures < 5 {
        match socket.recv_from(&mut buffer).await {
            Ok((length, from)) => {
                let reply = String::from_utf8_lossy(&buffer[..length]);
                if let Some(speaker) = speaker_in(&reply, from)
                    && found.send(speaker).await.is_err()
                {
                    return;
                }
            }
            // Windows reports a refused datagram as an error on the next read.
            Err(_) => failures += 1,
        }
    }
}

/// The speaker named by a search answer. Only the sender itself is believed.
fn speaker_in(reply: &str, from: SocketAddr) -> Option<SocketAddr> {
    if !reply.starts_with("HTTP/1.1 200") || !reply.contains("ZonePlayer") {
        return None;
    }
    let location = reply
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(name, value)| name.eq_ignore_ascii_case("location").then_some(value.trim()))?;
    address_in_url(location).filter(|speaker| speaker.ip() == from.ip())
}

/// The IPv4 addresses of this PC, one for each adapter: what its own name resolves to.
async fn adapters() -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    if let Ok(name) = std::env::var("COMPUTERNAME")
        && let Ok(addresses) = lookup_host((name.as_str(), 0)).await
    {
        found.extend(addresses.filter_map(|a| match a.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
            _ => None,
        }));
    }
    if found.is_empty() {
        // Windows then picks the adapter.
        found.push(Ipv4Addr::UNSPECIFIED);
    }
    found
}

fn allowed(ip: IpAddr) -> bool {
    !loopback_only() || ip.is_loopback()
}

/// Turns "host" or "host:port" into addresses.
pub(crate) async fn resolve(address: &str) -> Result<Vec<SocketAddr>> {
    let invalid = || Error::InvalidInput("Enter a speaker's address or host name.".to_owned());
    let address = address.trim();
    let mut addresses = if let Ok(exact) = address.parse() {
        vec![exact]
    } else if let Ok(ip) = address.parse() {
        vec![SocketAddr::new(ip, SONOS_PORT)]
    } else {
        let (host, port) = match address.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| invalid())?),
            None => (address, SONOS_PORT),
        };
        let named = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_');
        if host.is_empty() || !host.chars().all(named) {
            return Err(invalid());
        }
        // Looking a name up asks the network, which development builds must not do.
        if loopback_only() && host != "localhost" {
            return Err(Error::Unreachable);
        }
        let found = lookup_host((host, port)).await.map_err(|_| Error::Unreachable)?;
        found.filter(SocketAddr::is_ipv4).collect()
    };
    addresses.retain(|a| allowed(a.ip()));
    if addresses.is_empty() {
        return Err(Error::Unreachable);
    }
    Ok(addresses)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_answer_counts_only_for_its_sender() {
        let reply = "HTTP/1.1 200 OK\r\nLocation: http://192.0.2.7:1400/xml/device_description.xml\r\n\
                     ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";
        let sender = |text: &str| text.parse::<SocketAddr>().unwrap();
        let speaker = Some(sender("192.0.2.7:1400"));
        assert_eq!(speaker_in(reply, sender("192.0.2.7:1900")), speaker);
        assert_eq!(speaker_in(reply, sender("192.0.2.8:1900")), None);
        assert_eq!(speaker_in("NOTIFY * HTTP/1.1", sender("192.0.2.7:1900")), None);
    }

    #[tokio::test]
    async fn an_address_may_leave_out_the_port_and_nothing_else_may_be_smuggled_in() {
        let only = |a: &str| a.parse::<SocketAddr>().unwrap();
        assert_eq!(resolve(" 127.0.0.1 ").await.unwrap(), [only("127.0.0.1:1400")]);
        assert_eq!(resolve("127.0.0.1:5000").await.unwrap(), [only("127.0.0.1:5000")]);
        for bad in ["", "a b", "speaker/path", "user@host", "host:notaport"] {
            assert!(matches!(resolve(bad).await, Err(Error::InvalidInput(_))), "{bad}");
        }
        // Development builds reach nothing outside this PC.
        assert_eq!(resolve("192.0.2.1").await, Err(Error::Unreachable));
        assert_eq!(resolve("speaker.example").await, Err(Error::Unreachable));
    }
}
