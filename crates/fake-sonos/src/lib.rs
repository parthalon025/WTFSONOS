//! A pretend Sonos household for tests. Every player is an HTTP server on its own port of
//! 127.0.0.1. Requests change shared state, are logged, and can be made to fail.
//!
//! It does not use `wtfsonos-core`, so a mistake there cannot hide behind the same mistake here.

mod server;
mod services;
mod state;

use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use tokio::{
    net::{TcpListener, UdpSocket},
    task::JoinHandle,
};

pub use state::{Alarm, Bond, Entry, Group, Household, Model, Player, Transport, Unlisted};

/// Names of the rooms in the standard household.
pub mod rooms {
    /// Arc Ultra with two Era 100 surrounds and a Sub. Has TV input.
    pub const CINEMA: &str = "Cinema";
    /// A stereo pair of Sonos Ones.
    pub const OBSERVATORY: &str = "Observatory";
    /// A Move 2, on battery.
    pub const GREENHOUSE: &str = "Greenhouse";
    /// A Five with line-in.
    pub const WORKSHOP: &str = "Workshop";
    /// A single Era 100. The same model as `LIGHTHOUSE`, so the two can be paired.
    pub const BOATHOUSE: &str = "Boathouse";
    pub const LIGHTHOUSE: &str = "Lighthouse";
}

/// How a player misbehaves until `heal` is called.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Refuses connections, as if unplugged. The others still list it.
    Offline,
    /// UPnP is switched off: control requests get an empty 403, pages still work.
    UpnpOff,
    /// Waits before it acts and answers.
    Slow(Duration),
    /// Closes the connection without answering, after acting.
    HangsUp,
    /// Answers with something that is not SOAP.
    Garbage,
    /// Answers one action with a UPnP error, this many times.
    Refuses { action: &'static str, code: u16, times: u32 },
}

/// What happens once, at one request. See [`FakeHousehold::at`].
pub enum Event {
    /// Another app does something just before the speaker acts.
    Meanwhile(Box<dyn FnOnce(&mut Household) + Send>),
    /// The speaker refuses with this UPnP error.
    Refuses(u16),
    /// The speaker acts, and its answer is lost.
    LosesAnswer,
    /// No answer comes, and the speaker acts only after this time.
    ActsLater(Duration),
    /// The request is lost on its way.
    NeverArrives,
}

/// An event, and how many requests with this action come before it.
struct Planned {
    action: &'static str,
    skip: usize,
    event: Event,
}

/// One control request, as a player received it. `args` leaves out `InstanceID`.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The room name of the player.
    pub room: String,
    pub player: String,
    pub service: String,
    pub action: String,
    pub args: Vec<(String, String)>,
}

impl Request {
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.args.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// True for requests that only read.
    pub fn reads(&self) -> bool {
        ["Get", "List", "Browse", "Check"].iter().any(|p| self.action.starts_with(p))
    }
}

#[derive(Default)]
struct Shared {
    household: Household,
    faults: HashMap<String, Fault>,
    planned: Vec<Planned>,
    requests: Vec<Request>,
}

/// The running household. Everything stops when it is dropped.
pub struct FakeHousehold {
    shared: Arc<Mutex<Shared>>,
    servers: Mutex<HashMap<String, JoinHandle<()>>>,
    ssdp: (SocketAddr, JoinHandle<()>),
}

impl FakeHousehold {
    /// Starts the standard household. See [`rooms`].
    pub async fn start() -> Self {
        let shared =
            Arc::new(Mutex::new(Shared { household: Household::standard(), ..Shared::default() }));
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("no free UDP port");
        let ssdp_address = socket.local_addr().expect("a bound socket has an address");
        let ssdp = tokio::spawn(server::answer_searches(socket, shared.clone()));
        let fake = Self { shared, servers: Mutex::default(), ssdp: (ssdp_address, ssdp) };
        let ids: Vec<_> = fake.state().players.iter().map(|p| p.id.clone()).collect();
        for id in ids {
            fake.listen(&id, 0).await;
        }
        fake
    }

    /// The state, to arrange a test or to check a result. Do not hold it across an `await`.
    pub fn state(&self) -> StateGuard<'_> {
        StateGuard(lock(&self.shared))
    }

    /// The id of a room, which is the id of its primary player.
    pub fn room(&self, name: &str) -> String {
        self.state().primary(name).id.clone()
    }

    /// Where one room answers.
    pub fn address(&self, room: &str) -> SocketAddr {
        self.state().primary(room).address
    }

    /// Addresses of all primary players, to inject into discovery.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        self.state().players.iter().filter(|p| p.is_primary()).map(|p| p.address).collect()
    }

    /// Answers `M-SEARCH` sent straight to it, in place of the SSDP multicast address.
    pub fn ssdp_address(&self) -> SocketAddr {
        self.ssdp.0
    }

    /// Every control request so far, topology reads left out.
    pub fn requests(&self) -> Vec<Request> {
        let is_topology = |r: &&Request| r.action != "GetZoneGroupState";
        lock(&self.shared).requests.iter().filter(is_topology).cloned().collect()
    }

    /// The requests that change something, in order.
    pub fn commands(&self) -> Vec<Request> {
        self.requests().into_iter().filter(|r| !r.reads()).collect()
    }

    /// How often any player was asked for the topology.
    pub fn topology_reads(&self) -> usize {
        lock(&self.shared).requests.iter().filter(|r| r.action == "GetZoneGroupState").count()
    }

    pub fn forget_requests(&self) {
        lock(&self.shared).requests.clear();
    }

    /// Makes the primary player of a room misbehave. One fault at a time per room.
    pub async fn break_room(&self, room: &str, fault: Fault) {
        let id = self.room(room);
        if fault == Fault::Offline {
            self.stop(&id).await;
        }
        lock(&self.shared).faults.insert(id, fault);
    }

    /// Plans an event for one request from now on, after `skip` others with the same action. The
    /// action `*` is any request but a read of the topology.
    pub fn at(&self, action: &'static str, skip: usize, event: Event) {
        lock(&self.shared).planned.push(Planned { action, skip, event });
    }

    /// Plans something that another app does just before the speaker acts on such a request.
    pub fn meanwhile(
        &self,
        action: &'static str,
        skip: usize,
        change: impl FnOnce(&mut Household) + Send + 'static,
    ) {
        self.at(action, skip, Event::Meanwhile(Box::new(change)));
    }

    /// Makes every room misbehave the same way.
    pub async fn break_all(&self, fault: &Fault) {
        let primaries = |h: &Household| -> Vec<String> {
            h.players.iter().filter(|p| p.is_primary()).map(|p| p.name.clone()).collect()
        };
        let rooms = primaries(&self.state());
        for room in rooms {
            self.break_room(&room, fault.clone()).await;
        }
    }

    /// Ends a room's fault. An offline player comes back on its old port.
    pub async fn heal(&self, room: &str) {
        let (id, port) = (self.room(room), self.address(room).port());
        if lock(&self.shared).faults.remove(&id) == Some(Fault::Offline) {
            self.listen(&id, port).await;
        }
    }

    /// Gives a room a new address, as a router does after a restart.
    pub async fn move_room(&self, room: &str) {
        let id = self.room(room);
        self.stop(&id).await;
        self.listen(&id, 0).await;
    }

    /// Returns once the port is closed.
    async fn stop(&self, id: &str) {
        let server = self.lock_servers().remove(id);
        if let Some(server) = server {
            server.abort();
            let _ = server.await;
        }
    }

    async fn listen(&self, id: &str, port: u16) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .expect("no free port on 127.0.0.1");
        let address = listener.local_addr().expect("a bound socket has an address");
        self.state().player_mut(id).address = address;
        let server = tokio::spawn(server::serve(listener, id.to_owned(), self.shared.clone()));
        self.lock_servers().insert(id.to_owned(), server);
    }

    fn lock_servers(&self) -> MutexGuard<'_, HashMap<String, JoinHandle<()>>> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for FakeHousehold {
    fn drop(&mut self) {
        self.ssdp.1.abort();
        for server in self.lock_servers().values() {
            server.abort();
        }
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Access to the [`Household`] while the fake is paused.
pub struct StateGuard<'a>(MutexGuard<'a, Shared>);

impl std::ops::Deref for StateGuard<'_> {
    type Target = Household;
    fn deref(&self) -> &Household {
        &self.0.household
    }
}

impl std::ops::DerefMut for StateGuard<'_> {
    fn deref_mut(&mut self) -> &mut Household {
        &mut self.0.household
    }
}
