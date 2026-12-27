//! Decides when a room plays the sound of this PC. Everything happens in [`Engine::tick`] and in
//! the commands, one at a time.

use std::{sync::Arc, time::Duration};

use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{Instant, MissedTickBehavior, interval},
};
use wtfsonos_core::{
    Error, ErrorKind, Result,
    store::{PcAudioRestore, Store},
    types::{OutputId, PcAudioRoute, PcAudioState, PcAudioStatus, RoomId, Settings},
};

use crate::{
    devices::Devices,
    restore,
    speaker::{Playing, Speaker},
    stream::{Stream, Streams},
};

const TICK: Duration = Duration::from_secs(1);
/// How long an output may be unused before the speaker is released.
const RELEASE: Duration = Duration::from_secs(60);
/// How often to ask the speaker whether it still plays our sound.
const CHECK: Duration = Duration::from_secs(10);
/// How long a speaker needs before "stopped" means anything.
const SETTLE: Duration = Duration::from_secs(25);
/// A speaker that has not asked for the sound by now cannot reach this PC.
const FETCH: Duration = Duration::from_secs(12);
/// How long to wait after a failure that may pass by itself.
const RETRY: Duration = Duration::from_secs(15);
/// A room that stops again this soon after a restart was stopped by a person.
const STOPPED_AGAIN: Duration = Duration::from_secs(90);
/// Ticks this far apart mean that the PC slept.
const SLEPT: Duration = Duration::from_secs(10);

const CANNOT_REACH: &str = "The speaker could not reach this PC. Allow WTFSONOS through Windows \
                            Firewall on private networks, then try again.";

pub(crate) enum Command {
    SetRoute(Option<PcAudioRoute>, Reply),
    SendNow(RoomId, Reply),
    Stop(Reply),
}
type Reply = oneshot::Sender<Result<PcAudioStatus>>;

pub(crate) struct Engine {
    speaker: Speaker,
    devices: Arc<dyn Devices>,
    streams: Arc<dyn Streams>,
    store: Store,
    status: watch::Sender<PcAudioStatus>,

    route: Option<PcAudioRoute>,
    /// "Send now" until it is stopped: the room, and the default output it follows.
    sending: Option<(RoomId, OutputId)>,
    session: Option<Session>,
    hold: Hold,
    /// The route's output is the Windows default.
    selected: bool,
    /// The route's output is selected or makes sound.
    in_use: bool,
    last_used: Option<Instant>,
    last_tick: Instant,
    /// Streaming stopped by itself and should go on, unless a person took the room meanwhile.
    resuming: bool,
    /// When to try to give a room its music back, if that is still to be done.
    give_back_at: Option<Instant>,
    /// It is too late to start music in the room again. Only the source is put back.
    quietly: bool,
}

/// One room playing our sound.
struct Session {
    room: RoomId,
    stream: Box<dyn Stream>,
    started: Instant,
    /// The speaker has asked for the sound.
    playing: bool,
    check_at: Instant,
    /// The speaker was last seen stopped, while the PC was silent.
    stopped: bool,
    /// The PC slept since the speaker was last seen playing.
    interrupted: bool,
    /// It continues one that stopped by itself.
    restarted: bool,
}

/// Why nothing is streamed although the output is in use.
#[derive(Debug, Clone, PartialEq)]
enum Hold {
    No,
    /// Until this time, after a failure that may pass by itself.
    Until(Instant, String),
    /// Until the output is chosen or used anew: a person wants something else in the room.
    Yielded,
    /// Until the output is chosen or used anew: trying again would not help.
    Failed(String),
}

impl Engine {
    pub fn new(
        speaker: Speaker,
        devices: Arc<dyn Devices>,
        streams: Arc<dyn Streams>,
        store: Store,
    ) -> Result<Self> {
        let route = store.read::<Settings>()?.pc_audio_route;
        // From a crash, or from closing the app while a room played.
        let left_over = store.read::<PcAudioRestore>()?.playback.is_some();
        let now = Instant::now();
        let engine = Self {
            speaker,
            devices,
            streams,
            store,
            status: watch::Sender::default(),
            route,
            sending: None,
            session: None,
            hold: Hold::No,
            selected: false,
            in_use: false,
            last_used: None,
            last_tick: now,
            resuming: false,
            give_back_at: left_over.then_some(now),
            quietly: left_over,
        };
        engine.publish(now);
        Ok(engine)
    }

    pub fn status(&self) -> watch::Receiver<PcAudioStatus> {
        self.status.subscribe()
    }

    /// Runs until every sender of commands is gone, then releases the speaker.
    pub async fn run(mut self, mut commands: mpsc::Receiver<Command>) {
        let mut ticks = interval(TICK);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                command = commands.recv() => match command {
                    Some(command) => self.obey(command).await,
                    None => break,
                },
                _ = ticks.tick() => self.tick().await,
            }
        }
        self.release().await;
    }

    async fn obey(&mut self, command: Command) {
        self.notice_sleep();
        let (result, reply) = match command {
            Command::SetRoute(route, reply) => (self.set_route(route).await, reply),
            Command::SendNow(room, reply) => (self.send_now(room).await, reply),
            Command::Stop(reply) => {
                self.stop().await;
                (Ok(()), reply)
            }
        };
        self.last_tick = Instant::now();
        self.publish(self.last_tick);
        // The caller may have gone away.
        let _ = reply.send(result.map(|()| self.status.borrow().clone()));
    }

    async fn set_route(&mut self, route: Option<PcAudioRoute>) -> Result<()> {
        let mut name = None;
        if let Some(route) = &route {
            let outputs = self.devices.outputs()?;
            if !outputs.iter().any(|o| o.id == route.output && o.active) {
                return Err(Error::PcAudio("that output is switched off or unplugged".to_owned()));
            }
            name = match self.speaker.name(&route.room).await {
                Ok(name) => Some(name).filter(|_| route.rename_output),
                Err(error) if route.rename_output || error == Error::RoomNotFound => {
                    return Err(error);
                }
                // The room may only be switched off now.
                Err(_) => None,
            };
        }
        let (devices, store) = (self.devices.as_ref(), &self.store);
        let renamed = match (&route, name) {
            (Some(route), Some(name)) => {
                restore::rename_output(devices, store, &route.output, &name)
            }
            _ => restore::restore_name(devices, store),
        };
        // An output that is gone must not keep the user from undoing the route.
        if route.is_some() {
            renamed.clone()?;
        }
        store.update::<Settings>(|settings| {
            settings.pc_audio_route.clone_from(&route);
            Ok(())
        })?;
        let same_target = match (&self.route, &route) {
            (Some(old), Some(new)) => old.output == new.output && old.room == new.room,
            _ => false,
        };
        self.route = route;
        self.hold = Hold::No;
        if !same_target {
            (self.selected, self.in_use, self.last_used) = (false, false, None);
            if self.sending.is_none() {
                self.release().await;
            }
        }
        renamed
    }

    async fn send_now(&mut self, room: RoomId) -> Result<()> {
        let output = self.devices.default_output()?;
        let output =
            output.ok_or_else(|| Error::PcAudio("this PC has no sound output".to_owned()))?;
        if self.session.as_ref().is_some_and(|s| s.room != room) {
            self.release().await;
        }
        self.resuming = false;
        match &self.session {
            Some(session) => session.stream.follow(&output),
            None => self.begin(&room, &output).await?,
        }
        self.sending = Some((room, output));
        Ok(())
    }

    async fn stop(&mut self) {
        self.sending = None;
        self.release().await;
        // Otherwise an output that is still selected would start again at once.
        self.hold = Hold::Yielded;
    }

    /// Looks at the output and the speaker, and does what is due.
    async fn tick(&mut self) {
        let now = Instant::now();
        self.notice_sleep();
        self.look_at_outputs(now);

        let target = self.target(now);
        let room = target.as_ref().map(|(room, _)| room);
        if self.session.as_ref().is_some_and(|s| Some(&s.room) != room) {
            self.release().await;
        }
        if let Some((room, output)) = target {
            if self.session.is_some() {
                self.watch(now, &room, &output).await;
            } else if self.may_start(now)
                && let Err(error) = self.begin(&room, &output).await
            {
                tracing::warn!("PC sound did not start: {error}");
            }
        } else {
            self.resuming = false;
            if !matches!(self.hold, Hold::Failed(_)) {
                self.hold = Hold::No;
            }
        }
        if self.session.is_none()
            && !self.resuming
            && self.give_back_at.is_some_and(|at| Instant::now() >= at)
        {
            self.give_back().await;
        }
        self.last_tick = Instant::now();
        self.publish(self.last_tick);
    }

    fn notice_sleep(&mut self) {
        if self.last_tick.elapsed() > SLEPT
            && let Some(session) = &mut self.session
        {
            session.interrupted = true;
        }
    }

    fn look_at_outputs(&mut self, now: Instant) {
        if let Some((_, output)) = &mut self.sending
            && let Ok(Some(default)) = self.devices.default_output()
        {
            *output = default;
        }
        let Some(route) = &self.route else { return };
        let was_selected = self.selected;
        self.in_use = match self.devices.usage(&route.output) {
            Ok(usage) => {
                self.selected = usage.selected;
                usage.selected || usage.audible()
            }
            // Unplugged, or Windows sound is just starting again.
            Err(_) => false,
        };
        if self.in_use {
            let unused = self.last_used.is_none_or(|at| now - at >= RELEASE);
            if unused || (self.selected && !was_selected) {
                self.hold = Hold::No;
                self.resuming = false;
            }
            self.last_used = Some(now);
        }
    }

    /// What should play now: "send now" first, then the route while its output is in use.
    fn target(&self, now: Instant) -> Option<(RoomId, OutputId)> {
        self.sending.clone().or_else(|| {
            let route = self.route.as_ref()?;
            let used = self.last_used.is_some_and(|at| now - at < RELEASE);
            used.then(|| (route.room.clone(), route.output.clone()))
        })
    }

    fn may_start(&self, now: Instant) -> bool {
        match &self.hold {
            Hold::No => true,
            Hold::Until(at, _) => now >= *at,
            Hold::Yielded | Hold::Failed(_) => false,
        }
    }

    /// Starts streaming to a room, and first saves what the room was playing.
    async fn begin(&mut self, room: &RoomId, output: &OutputId) -> Result<()> {
        self.status.send_modify(|s| s.state = PcAudioState::Starting { room: room.clone() });
        let mut asked = false;
        let result = self.try_begin(room, output, &mut asked).await;
        if let Err(error) = &result {
            let report = error.report();
            let message = format!("{} {}", report.message, report.next_step);
            // Asking again for what a speaker refuses would keep interrupting what else it plays.
            self.hold = if asked && report.kind != ErrorKind::Unreachable {
                self.resuming = false;
                Hold::Failed(message)
            } else {
                Hold::Until(Instant::now() + RETRY, message)
            };
        }
        result
    }

    /// `asked` tells whether the speaker may have changed what it plays.
    async fn try_begin(
        &mut self,
        room: &RoomId,
        output: &OutputId,
        asked: &mut bool,
    ) -> Result<()> {
        let now = self.speaker.now(room).await?;
        let playing = Playing::from(&now);
        if self.resuming && playing == Playing::Other {
            self.yield_room();
            return Ok(());
        }
        let leader = now.room.clone();
        let saved = self.store.read::<PcAudioRestore>()?.playback;
        if saved.is_some_and(|saved| saved.room != leader) {
            self.give_back().await;
        }
        // While a room holds an old stream of ours, what it played before is already saved.
        if !matches!(playing, Playing::Ours { .. }) {
            restore::forget(&self.store, |saved| saved.playback = Some(now))?;
            self.quietly = false;
        }
        let address = self.speaker.address(&leader).await?;
        let stream = self.streams.open(output, address).await?;

        *asked = true;
        self.give_back_at = Some(Instant::now());
        let (url, title) = (stream.url().to_owned(), Some("PC sound".to_owned()));
        self.speaker.0.play_url(leader, url, title).await?;
        let started = Instant::now();
        self.hold = Hold::No;
        self.session = Some(Session {
            room: room.clone(),
            stream,
            started,
            playing: false,
            check_at: started + CHECK,
            stopped: false,
            interrupted: false,
            restarted: std::mem::take(&mut self.resuming),
        });
        Ok(())
    }

    /// Follows the running session: its output, the first request, and what the speaker does.
    async fn watch(&mut self, now: Instant, room: &RoomId, output: &OutputId) {
        let Some(session) = &mut self.session else { return };
        session.stream.follow(output);
        if !session.playing {
            session.playing = session.stream.fetched();
            if !session.playing && !session.interrupted && now - session.started > FETCH {
                self.sending = None;
                self.release().await;
                self.hold = Hold::Failed(CANNOT_REACH.to_owned());
                return;
            }
        }
        let audible = || self.devices.usage(output).is_ok_and(|usage| usage.audible());
        let due = now >= session.check_at || session.interrupted || (session.stopped && audible());
        if !due {
            return;
        }
        session.check_at = now + CHECK;
        session.stopped = false;
        let (interrupted, restarted) = (session.interrupted, session.restarted);
        let age = now - session.started;

        // No answer means nothing: after sleep the network comes back late. Ask again later.
        let Ok(snapshot) = self.speaker.now(room).await else { return };
        match Playing::from(&snapshot) {
            Playing::Other => self.yield_room(),
            _ if interrupted => self.restart(room, output).await,
            Playing::Ours { stopped: false } => {}
            _ if age < SETTLE => {}
            _ if restarted && age < STOPPED_AGAIN => {
                self.sending = None;
                self.release().await;
                self.hold = Hold::Yielded;
            }
            // While the PC is silent nothing is lost, and a person may have paused the room.
            _ if audible() => self.restart(room, output).await,
            _ => session.stopped = true,
        }
    }

    /// A new stream, because the address of this PC may have changed too.
    async fn restart(&mut self, room: &RoomId, output: &OutputId) {
        self.quietly |= self.session.take().is_some_and(|s| s.interrupted);
        self.resuming = true;
        if let Err(error) = self.begin(room, output).await {
            tracing::warn!("PC sound did not start again: {error}");
        }
    }

    /// Leaves the room to a person who started something else in it.
    fn yield_room(&mut self) {
        self.session = None;
        self.sending = None;
        self.resuming = false;
        self.hold = Hold::Yielded;
        self.forget_playback();
    }

    /// Ends the session and puts back what the room was playing.
    async fn release(&mut self) {
        self.resuming = false;
        // The stream ends last, so that a room which is silent now was stopped by a person.
        let Some(session) = self.session.take() else { return };
        self.quietly |= session.interrupted;
        if session.playing
            && let Ok(now) = self.speaker.now(&session.room).await
        {
            self.quietly |= Playing::from(&now) == Playing::Ours { stopped: true };
        }
        self.give_back().await;
    }

    /// Puts back what the room was playing, unless a person has chosen something since.
    async fn give_back(&mut self) {
        let playback = match self.store.read::<PcAudioRestore>() {
            Ok(saved) => saved.playback,
            Err(error) => {
                tracing::warn!("what the room was playing is lost: {error}");
                None
            }
        };
        if let Some(saved) = playback {
            let result = self.speaker.give_back(saved, self.quietly).await;
            if let Err(error) = result {
                if error.kind() == ErrorKind::Unreachable {
                    self.give_back_at = Some(Instant::now() + RETRY);
                    self.quietly = true;
                    return;
                }
                tracing::warn!("the room did not take its music back: {error}");
            }
        }
        self.forget_playback();
    }

    fn forget_playback(&mut self) {
        self.give_back_at = None;
        self.quietly = false;
        if let Err(error) = restore::forget(&self.store, |saved| saved.playback = None) {
            tracing::warn!("{error}");
        }
    }

    fn publish(&self, now: Instant) {
        let state = match (&self.session, &self.hold) {
            (Some(Session { room, playing: false, .. }), _) => {
                PcAudioState::Starting { room: room.clone() }
            }
            (Some(Session { room, .. }), _) => {
                let idle = self.last_used.map_or(Duration::ZERO, |at| now - at);
                if self.sending.is_some() || self.in_use {
                    PcAudioState::Streaming { room: room.clone() }
                } else {
                    let seconds = RELEASE.saturating_sub(idle).as_secs_f64().ceil() as u32;
                    PcAudioState::Releasing { room: room.clone(), seconds }
                }
            }
            (None, Hold::Until(_, message) | Hold::Failed(message)) => {
                PcAudioState::Failed { message: message.clone() }
            }
            (None, _) if self.route.is_some() => PcAudioState::Waiting,
            (None, _) => PcAudioState::Off,
        };
        let status = PcAudioStatus { route: self.route.clone(), state };
        self.status.send_if_modified(|current| {
            let changed = *current != status;
            *current = status;
            changed
        });
    }
}

#[cfg(test)]
mod tests;
