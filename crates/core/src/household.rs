//! Sends requests to rooms. This is the only way commands reach a speaker: it finds the right
//! player, repairs a stale topology once, and enforces the limits on AI assistants.

use std::{
    borrow::Cow,
    net::SocketAddr,
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, Instant},
};

use tokio::{sync::Mutex, task::JoinSet};

use crate::{
    discovery::Discovery,
    error::{Error, Result},
    soap::{Args, Service, SoapClient, SoapError, SoapResponse},
    store::Store,
    topology::Topology,
    types::{AssistantSettings, PlayerId, RoomId, Settings},
};

/// How long a group command trusts the last read. A speaker that has since left a group would
/// otherwise let the command act on the old group without any error.
const TRUSTED_FOR: Duration = Duration::from_secs(5);

/// Who is giving the commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// A person, through the window, the tray or a hotkey.
    Person,
    /// An AI assistant. Volume is capped and bonding is refused.
    Assistant,
}

/// Where a request goes.
#[derive(Debug, Clone, Copy)]
pub enum To<'a> {
    /// The room's primary player: volume, sound, device settings, joining and leaving.
    Room(&'a RoomId),
    /// The coordinator of the group the room is in: playback, queue, group volume.
    Coordinator(&'a RoomId),
    /// One exact player, bonded or not.
    Player(&'a PlayerId),
    /// Any speaker that answers: household lists such as favorites and alarms.
    Any,
}

pub struct Household {
    soap: SoapClient,
    discovery: Arc<dyn Discovery>,
    store: Store,
    caller: Caller,
    topology: RwLock<Option<Arc<Topology>>>,
    read_at: RwLock<Option<Instant>>,
    refreshing: Mutex<()>,
}

impl Household {
    pub fn new(
        soap: SoapClient,
        discovery: Arc<dyn Discovery>,
        store: Store,
        caller: Caller,
    ) -> Self {
        Self {
            soap,
            discovery,
            store,
            caller,
            topology: RwLock::new(None),
            read_at: RwLock::new(None),
            refreshing: Mutex::new(()),
        }
    }

    /// The last known topology, read from the speakers on first use.
    pub async fn topology(&self) -> Result<Arc<Topology>> {
        match self.known() {
            Some(topology) => Ok(topology),
            None => self.refresh_since(None).await,
        }
    }

    /// Reads the topology now.
    pub async fn refresh(&self) -> Result<Arc<Topology>> {
        self.refresh_since(self.known()).await
    }

    /// Reads the topology from these speakers and keeps it.
    pub async fn read_from(&self, addresses: &[SocketAddr]) -> Result<Arc<Topology>> {
        let _guard = self.refreshing.lock().await;
        let topology = self.read_topology(addresses).await?;
        Ok(self.keep(topology))
    }

    /// Searches the network again, then reads the topology.
    pub async fn search(&self) -> Result<Arc<Topology>> {
        let mut addresses = self.discovery.find().await?;
        if let Some(known) = self.known() {
            addresses.extend(known.rooms().map(|r| r.primary().address));
        }
        addresses.sort_unstable();
        addresses.dedup();
        self.read_from(&addresses).await
    }

    /// The limits on an assistant, read now. `None` for a person.
    pub fn assistant_limits(&self) -> Result<Option<AssistantSettings>> {
        match self.caller {
            Caller::Person => Ok(None),
            Caller::Assistant => Ok(Some(self.store.read::<Settings>()?.assistant)),
        }
    }

    /// Sends one action. If the topology turns out to be stale, reads it again and retries once.
    pub async fn call(
        &self,
        to: To<'_>,
        service: Service,
        action: &str,
        args: Args<'_>,
    ) -> Result<SoapResponse> {
        let args = self.check_assistant(action, args, false)?;
        self.send(to, service, action, args).await
    }

    /// Like `call`, for writing back a level that was read from the speaker itself. A person set it,
    /// so the assistant's cap must not lower it. Never pass a level that a caller named.
    pub(crate) async fn put_back(
        &self,
        to: To<'_>,
        service: Service,
        action: &str,
        args: Args<'_>,
    ) -> Result<SoapResponse> {
        let args = self.check_assistant(action, args, true)?;
        self.send(to, service, action, args).await
    }

    async fn send(
        &self,
        to: To<'_>,
        service: Service,
        action: &str,
        args: Vec<(&str, Cow<'_, str>)>,
    ) -> Result<SoapResponse> {
        let args: Vec<(&str, &str)> = args.iter().map(|(n, v)| (*n, v.as_ref())).collect();
        let send = |address| self.soap.call(address, service, action, &args);

        let mut topology = self.topology().await?;
        let old = self
            .read_at
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none_or(|at| at.elapsed() >= TRUSTED_FOR);
        if old && matches!(to, To::Coordinator(_)) {
            // A failure here shows up again, and better explained, when the request is sent.
            topology = self.refresh().await.unwrap_or(topology);
        }
        let addresses = addresses(&topology, to);
        let mut failure = match &addresses {
            // The room may have appeared since the last read.
            Err(error) => error.clone(),
            Ok(addresses) => match first_connected(addresses, &send).await {
                Ok(response) => return Ok(response),
                Err(error) if means_stale(service, to, &error) => error.explain(service, action),
                Err(error) => return Err(error.explain(service, action)),
            },
        };

        let tried = addresses.unwrap_or_default();
        if let Ok(fresh) = self.refresh_since(Some(topology)).await
            && let Ok(now) = self::addresses(&fresh, to)
            && now != tried
        {
            match first_connected(&now, &send).await {
                Ok(response) => return Ok(response),
                Err(error) => failure = error.explain(service, action),
            }
        }
        Err(failure)
    }

    /// Reads a page such as `/xml/device_description.xml` from one player.
    /// Returns its content type and body.
    pub async fn get(&self, player: &PlayerId, path: &str) -> Result<(String, Vec<u8>)> {
        let address = self.topology().await?.player(player)?.address;
        self.soap.get(address, path).await.map_err(|e| match e {
            SoapError::Http(404) => Error::ItemNotFound,
            other => other.explain(Service::DeviceProperties, "read a page"),
        })
    }

    fn known(&self) -> Option<Arc<Topology>> {
        self.topology.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Callers that waited while another refresh replaced `seen` share its result.
    async fn refresh_since(&self, seen: Option<Arc<Topology>>) -> Result<Arc<Topology>> {
        let _guard = self.refreshing.lock().await;
        let known = self.known();
        if let Some(known) = &known
            && !seen.is_some_and(|seen| Arc::ptr_eq(&seen, known))
        {
            return Ok(known.clone());
        }

        let known: Vec<_> = known
            .iter()
            .flat_map(|t| t.rooms().map(|r| r.primary().address).collect::<Vec<_>>())
            .collect();
        let topology = match self.read_topology(&known).await {
            Ok(topology) => topology,
            Err(Error::UpnpDisabled) => return Err(Error::UpnpDisabled),
            Err(_) => self.read_topology(&self.discovery.find().await?).await?,
        };
        Ok(self.keep(topology))
    }

    fn keep(&self, topology: Topology) -> Arc<Topology> {
        let topology = Arc::new(topology);
        *self.topology.write().unwrap_or_else(PoisonError::into_inner) = Some(topology.clone());
        *self.read_at.write().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        topology
    }

    /// Asks every address at once and takes the first good answer.
    async fn read_topology(&self, addresses: &[SocketAddr]) -> Result<Topology> {
        let mut requests = JoinSet::new();
        for &address in addresses {
            let soap = self.soap.clone();
            requests.spawn(async move {
                let (service, action) = (Service::ZoneGroupTopology, "GetZoneGroupState");
                let answer = soap.call(address, service, action, &[]).await;
                answer
                    .map_err(|e| e.explain(service, action))
                    .and_then(|r| Topology::parse(r.text("ZoneGroupState")?)?.on_this_network())
            });
        }
        let mut failure = Error::NoSpeakers;
        while let Some(answer) = requests.join_next().await {
            match answer {
                Ok(Ok(topology)) => return Ok(topology),
                // The one failure the user can fix, so it wins over the others.
                Ok(Err(error)) if failure != Error::UpnpDisabled => failure = error,
                _ => {}
            }
        }
        Err(failure)
    }

    /// The assistant's limits live here, below every command, so no command can forget them.
    fn check_assistant<'a>(
        &self,
        action: &str,
        args: Args<'a>,
        was_set_before: bool,
    ) -> Result<Vec<(&'a str, Cow<'a, str>)>> {
        let borrowed = args.iter().map(|&(n, v)| (n, Cow::Borrowed(v)));
        if self.caller == Caller::Person {
            return Ok(borrowed.collect());
        }
        let refuse = |what: &str| Err(Error::AssistantNotAllowed(what.to_owned()));
        let limits =
            || -> Result<AssistantSettings> { Ok(self.store.read::<Settings>()?.assistant) };
        let volume_argument = match action {
            "AddBondedZones" | "RemoveBondedZones" | "AddHTSatellite" | "RemoveHTSatellite" => {
                return refuse("bond or separate speakers");
            }
            "SetZoneAttributes"
            | "SetLEDState"
            | "SetButtonLockState"
            | "SetAudioInputAttributes"
            | "SetLineInLevel"
            | "SetAutoplayRoomUUID"
            | "SetAutoplayLinkedZones"
            | "SetUseAutoplayVolume"
                if !limits()?.allow_room_setup =>
            {
                return refuse("change room setup");
            }
            // Each of these can raise the real loudness without naming a level. Assistants must
            // read the volume and set an absolute one.
            "SetRelativeVolume" | "SetRelativeGroupVolume" | "RampToVolume" => {
                return refuse("change the volume without naming a level");
            }
            "SetOutputFixed" => return refuse("change the output level"),
            "SetEQ" if args.contains(&("EQType", "VolumeScalingFactor")) => {
                return refuse("change the volume limit");
            }
            // LF and RF are the balance, in percent of the volume, which stays capped.
            "SetVolume"
                if args.contains(&("Channel", "LF")) || args.contains(&("Channel", "RF")) =>
            {
                return Ok(borrowed.collect());
            }
            "SetVolume" | "SetGroupVolume" => "DesiredVolume",
            "SetAutoplayVolume" | "CreateAlarm" | "UpdateAlarm" => "Volume",
            _ => return Ok(borrowed.collect()),
        };
        if was_set_before {
            return Ok(borrowed.collect());
        }
        let cap = limits()?.volume_cap;
        borrowed
            .map(|(name, value)| {
                if name != volume_argument {
                    return Ok((name, value));
                }
                let level: u8 = value
                    .parse()
                    .map_err(|_| Error::InvalidInput("The volume must be 0 to 100.".into()))?;
                Ok((name, Cow::Owned(level.min(cap).to_string())))
            })
            .collect()
    }
}

fn addresses(topology: &Topology, to: To<'_>) -> Result<Vec<SocketAddr>> {
    Ok(match to {
        To::Room(room) => vec![topology.room(room)?.primary().address],
        To::Coordinator(room) => vec![topology.group_of(room)?.coordinator().primary().address],
        To::Player(player) => vec![topology.player(player)?.address],
        To::Any => topology.rooms().map(|r| r.primary().address).collect(),
    })
}

/// Tries the next address only when a request never reached the one before it.
async fn first_connected<F, Fut>(
    addresses: &[SocketAddr],
    send: &F,
) -> Result<SoapResponse, SoapError>
where
    F: Fn(SocketAddr) -> Fut,
    Fut: Future<Output = Result<SoapResponse, SoapError>>,
{
    for &address in addresses {
        match send(address).await {
            Err(SoapError::NotConnected) => {}
            other => return other,
        }
    }
    Err(SoapError::NotConnected)
}

/// True for failures a changed topology explains, and that are safe to send again.
fn means_stale(service: Service, to: To<'_>, error: &SoapError) -> bool {
    match error {
        SoapError::NotConnected => true,
        // What a player answers to a group command when it does not lead the group.
        SoapError::Fault(701 | 712 | 800) => {
            matches!(to, To::Coordinator(_))
                && matches!(service, Service::AvTransport | Service::GroupRenderingControl)
        }
        _ => false,
    }
}
