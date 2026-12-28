//! Decides when a room plays the sound of this PC. Everything happens in [`Engine::tick`] and in
//! the commands, one at a time.

use std::{sync::Arc, time::Duration};

use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{Instant, MissedTickBehavior, interval},
};
use wtfsonos_core::{
    Error, ErrorKind, Result,
    store::{PcAudioRestore, Store, TakenRoom},
    types::{OutputId, PcAudioRoute, PcAudioState, PcAudioStatus, RoomId, Settings},
};

use crate::{
    devices::Devices,
    restore,
    speaker::{Playing, Speaker, queue_of},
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
/// How long to wait for a room that has left the household, or an output that was unplugged. It may
/// come back, or never.
const GONE: Duration = Duration::from_secs(300);
/// How often to look whether the output still has its room's name. Some sound drivers put their own
/// back whenever the default output changes.
const KEEP_NAME: Duration = Duration::from_secs(5);
/// An announcement is over about then.
const CLIP: Duration = Duration::from_secs(3);
/// A room that stops again this soon after a restart was stopped by a person.
const STOPPED_AGAIN: Duration = Duration::from_secs(90);
/// Ticks this far apart mean that the PC slept.
const SLEPT: Duration = Duration::from_secs(10);

const CANNOT_REACH: &str = "The speaker could not reach this PC. Allow WTFSONOS through Windows \
                            Firewall on private networks, then try again.";

pub(crate) enum Command {
    SetRoute(Option<PcAudioRoute>, Reply),
    SendNow(RoomId, bool, Reply),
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
    /// "Send now" until it is stopped. It follows the default output.
    sending: Option<Target>,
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
    /// When to try to give rooms their music back, if that is still to be done.
    give_back_at: Option<Instant>,
    /// It is too late to start music again in the room of the last session. Only the source is put
    /// back.
    quietly: bool,
    /// When to look whether the route's output has its room's name, and give it again. A driver may
    /// take it away, and so does an uninstall that keeps the settings.
    rename_at: Option<Instant>,
}

/// What should play where.
#[derive(Clone)]
struct Target {
    room: RoomId,
    /// Take the room out of its group while it plays.
    only: bool,
    output: OutputId,
}

/// One room playing our sound.
struct Session {
    room: RoomId,
    only: bool,
    /// The room that led the group when it started, and was told to play.
    leader: RoomId,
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

impl Session {
    fn fits(&self, target: &Target) -> bool {
        self.room == target.room && self.only == target.only
    }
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
        // From a crash, or from closing the app while a room played. Hours may have passed.
        let saved = store.read::<PcAudioRestore>()?;
        let named = route.as_ref().is_some_and(|r| r.rename_output);
        let left_over = !saved.rooms.is_empty();
        if left_over {
            restore::forget(&store, |saved| saved.rooms.iter_mut().for_each(|r| r.quietly = true))?;
        }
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
            quietly: false,
            rename_at: named.then_some(now),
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
            Command::SendNow(room, only, reply) => (self.send_now(room, only).await, reply),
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
            name = match self.speaker.0.name(&route.room).await {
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
            (Some(old), Some(new)) => {
                (&old.output, &old.room, old.only_this_room)
                    == (&new.output, &new.room, new.only_this_room)
            }
            _ => false,
        };
        let named = route.as_ref().is_some_and(|r| r.rename_output);
        self.route = route;
        self.rename_at = named.then(|| Instant::now() + KEEP_NAME);
        self.hold = Hold::No;
        if !same_target {
            (self.selected, self.in_use, self.last_used) = (false, false, None);
            if self.sending.is_none() {
                self.release().await;
            }
        }
        renamed
    }

    async fn send_now(&mut self, room: RoomId, only: bool) -> Result<()> {
        let output = self.devices.default_output()?;
        let output =
            output.ok_or_else(|| Error::PcAudio("this PC has no sound output".to_owned()))?;
        let target = Target { room, only, output };
        if self.session.as_ref().is_some_and(|s| !s.fits(&target)) {
            self.release().await;
        }
        self.resuming = false;
        if let Some(session) = &self.session {
            session.stream.follow(&target.output);
        } else {
            let hold = self.hold.clone();
            if let Err(error) = self.begin(&target).await {
                // Only this wish failed. What was playing before it goes on at the next tick.
                self.hold = hold;
                return Err(error);
            }
        }
        self.sending = Some(target);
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
        if self.session.as_ref().is_some_and(|s| !target.as_ref().is_some_and(|t| s.fits(t))) {
            self.release().await;
        }
        if let Some(target) = target {
            if self.session.is_some() {
                self.watch(now, &target).await;
            } else if self.may_start(now)
                && let Err(error) = self.begin(&target).await
            {
                tracing::warn!("PC sound did not start: {error}");
            }
        } else {
            self.resuming = false;
            if !matches!(self.hold, Hold::Failed(_)) {
                self.hold = Hold::No;
            }
        }
        if self.give_back_at.is_some_and(|at| Instant::now() >= at) {
            match &self.session {
                // Rooms from before that did not answer.
                Some(session) => {
                    let leader = session.leader.clone();
                    self.give_back(Some(&leader)).await;
                }
                None if !self.resuming => self.give_back(None).await,
                None => {}
            }
        }
        if self.rename_at.is_some_and(|at| Instant::now() >= at) {
            self.rename_again().await;
        }
        self.last_tick = Instant::now();
        self.publish(self.last_tick);
    }

    /// Needs the name of the room, which may not be known before the network is there, and the output,
    /// which may be unplugged.
    async fn rename_again(&mut self) {
        self.rename_at = None;
        let Some(route) = self.route.as_ref().filter(|route| route.rename_output) else { return };
        // Any other name than the old one is the room's, or one that a person chose since.
        let named = self.store.read::<PcAudioRestore>().is_ok_and(|saved| {
            saved.renamed_output.is_some_and(|renamed| {
                renamed.output == route.output
                    && self
                        .devices
                        .name(&route.output)
                        .is_ok_and(|now| now != renamed.original_name)
            })
        });
        let renamed = match named {
            true => Ok(()),
            false => match self.speaker.0.name(&route.room).await {
                Ok(name) => {
                    restore::rename_output(self.devices.as_ref(), &self.store, &route.output, &name)
                }
                Err(error) => Err(error),
            },
        };
        let next = match renamed {
            Ok(()) => KEEP_NAME,
            Err(error) => {
                tracing::warn!("the output did not get the name of its room again: {error}");
                GONE
            }
        };
        self.rename_at = Some(Instant::now() + next);
    }

    fn notice_sleep(&mut self) {
        if self.last_tick.elapsed() > SLEPT
            && let Some(session) = &mut self.session
        {
            session.interrupted = true;
        }
    }

    fn look_at_outputs(&mut self, now: Instant) {
        if let Some(sending) = &mut self.sending
            && let Ok(Some(default)) = self.devices.default_output()
        {
            sending.output = default;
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
    fn target(&self, now: Instant) -> Option<Target> {
        self.sending.clone().or_else(|| {
            let route = self.route.as_ref()?;
            let used = self.last_used.is_some_and(|at| now - at < RELEASE);
            used.then(|| Target {
                room: route.room.clone(),
                only: route.only_this_room,
                output: route.output.clone(),
            })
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
    async fn begin(&mut self, target: &Target) -> Result<()> {
        let room = target.room.clone();
        self.status.send_modify(|s| s.state = PcAudioState::Starting { room });
        let mut asked = false;
        let result = self.try_begin(target, &mut asked).await;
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
    async fn try_begin(&mut self, target: &Target, asked: &mut bool) -> Result<()> {
        let room = &target.room;
        let mut now = self.speaker.now(room).await?;
        match Playing::from(&now) {
            Playing::Other if self.resuming => {
                self.yield_room(&now.room);
                return Ok(());
            }
            // Neither a source to go back to nor something to interrupt.
            Playing::Clip => return Err(Error::Announcing),
            _ => {}
        }
        let mut way_back = if target.only { self.speaker.way_back(room).await? } else { None };
        if way_back.is_some() && matches!(Playing::from(&now), Playing::Ours { .. }) {
            // The rest of the group must not go on with a stream that has ended.
            self.give_back(None).await;
            now = self.speaker.now(room).await?;
            way_back = self.speaker.way_back(room).await?;
        }
        let stepping_out = way_back.is_some();
        let leader = if stepping_out { room.clone() } else { now.room.clone() };
        self.give_back(Some(&leader)).await;
        let heard_in = if stepping_out {
            vec![room.clone()]
        } else {
            self.speaker.0.group(room).await.unwrap_or_else(|_| vec![room.clone()])
        };

        let saved = self.store.read::<PcAudioRestore>()?.rooms;
        let known = saved.iter().any(|taken| taken.before.room == leader);
        let before = match (way_back, Playing::from(&now)) {
            (Some(way_back), _) => Some(way_back),
            // While a room holds an old stream of ours, what it played before is already saved.
            (None, Playing::Ours { .. }) if known => None,
            // Nobody knows what it played, but our address must not stay.
            (None, Playing::Ours { .. }) => Some(queue_of(now)),
            (None, _) => Some(now),
        };
        if before.is_some() {
            self.quietly = false;
        }
        restore::forget(&self.store, |saved| {
            if let Some(before) = before.clone() {
                saved.rooms.retain(|taken| taken.before.room != leader);
                saved.rooms.push(TakenRoom { before, heard_in, quietly: false });
            } else if let Some(taken) = saved.rooms.iter_mut().find(|t| t.before.room == leader) {
                taken.heard_in = heard_in;
            }
        })?;
        let address = self.speaker.0.address(&leader).await?;
        let stream = self.streams.open(&target.output, address).await?;

        *asked = true;
        self.give_back_at = Some(Instant::now());
        if stepping_out {
            self.speaker.0.leave_group(room.clone()).await?;
        }
        let played = self.speaker.0.play_url(leader.clone(), stream.url().to_owned()).await;
        if let (Err(_), true, Some(before)) = (&played, stepping_out, before) {
            // Out of its group and silent, the room would look like one a person has separated.
            match self.speaker.0.restore_playback(before).await {
                Ok(()) => self.forget_room(&leader),
                Err(error) => tracing::warn!("the room did not join its group again: {error}"),
            }
        }
        played?;
        let started = Instant::now();
        self.hold = Hold::No;
        self.session = Some(Session {
            room: room.clone(),
            only: target.only,
            leader,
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
    async fn watch(&mut self, now: Instant, target: &Target) {
        let Target { room, output, .. } = target;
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
            Playing::Other => self.yield_room(&snapshot.room),
            // The announcement puts our stream back itself.
            Playing::Clip => {
                if let Some(session) = &mut self.session {
                    session.check_at = now + CLIP;
                }
            }
            _ if interrupted => self.restart(target).await,
            Playing::Ours { stopped: false } => {}
            _ if age < SETTLE => {}
            _ if restarted && age < STOPPED_AGAIN => {
                self.sending = None;
                self.release().await;
                self.hold = Hold::Yielded;
            }
            // While the PC is silent nothing is lost, and a person may have paused the room.
            _ if audible() => self.restart(target).await,
            _ => session.stopped = true,
        }
    }

    /// A new stream, because the address of this PC may have changed too.
    async fn restart(&mut self, target: &Target) {
        self.quietly |= self.session.take().is_some_and(|s| s.interrupted);
        self.resuming = true;
        if let Err(error) = self.begin(target).await {
            tracing::warn!("PC sound did not start again: {error}");
        }
    }

    /// Leaves the room, whose group `leader` leads now, to a person who started something else in it.
    fn yield_room(&mut self, leader: &RoomId) {
        if let Some(session) = self.session.take() {
            self.forget_room(&session.leader);
        }
        self.sending = None;
        self.resuming = false;
        self.quietly = false;
        self.hold = Hold::Yielded;
        self.forget_room(leader);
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
        self.give_back(None).await;
    }

    /// Puts back what the rooms were playing, unless a person has chosen something since. A room
    /// that cannot be reached is tried again later. `except` plays our sound now.
    async fn give_back(&mut self, except: Option<&RoomId>) {
        self.give_back_at = None;
        let rooms = match self.store.read::<PcAudioRestore>() {
            Ok(saved) => saved.rooms,
            Err(error) => return tracing::warn!("what the rooms were playing is lost: {error}"),
        };
        for mut taken in rooms {
            let room = taken.before.room.clone();
            if Some(&room) == except {
                continue;
            }
            taken.quietly |= self.quietly && except.is_none();
            match self.speaker.give_back(&taken).await {
                Err(error) if error.may_pass() => {
                    let wait = if error == Error::RoomNotFound { GONE } else { RETRY };
                    let at = Instant::now() + wait;
                    self.give_back_at = Some(self.give_back_at.map_or(at, |other| other.min(at)));
                    // Music that starts by itself later on would only surprise.
                    self.change_saved(|saved| {
                        let rooms = saved.rooms.iter_mut();
                        rooms.filter(|t| t.before.room == room).for_each(|t| t.quietly = true);
                    });
                    continue;
                }
                Err(error) => tracing::warn!("the room did not take its music back: {error}"),
                Ok(()) => {}
            }
            self.forget_room(&room);
        }
        if except.is_none() {
            self.quietly = false;
        }
    }

    fn forget_room(&self, room: &RoomId) {
        self.change_saved(|saved| saved.rooms.retain(|taken| taken.before.room != *room));
    }

    fn change_saved(&self, change: impl FnOnce(&mut PcAudioRestore)) {
        if let Err(error) = restore::forget(&self.store, change) {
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
mod household_tests;
#[cfg(test)]
mod tests;
