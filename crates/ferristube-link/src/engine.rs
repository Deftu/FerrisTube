use std::collections::HashMap;
use std::mem::replace;
use std::net::SocketAddr;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use iroh::endpoint::{ConnectOptions, Connection, ConnectionError};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, sleep_until, timeout};

use crate::closing::Closing;
use crate::code::{MAX_ADDRESSES, PairingCode, SECRET, is_local};
use crate::command::Command;
use crate::device::{DeviceId, Status, clean_name};
use crate::door::{Door, ticket};
use crate::finding::{self, Marks};
use crate::handover::{HandoverId, HandoverProblem, Handovers, Step, failed};
use crate::link::Event;
use crate::message::{Abilities, Hello, Message};
use crate::nearby::{self, Found, MAX_NEARBY, random_name};
use crate::neighbourhood::{Heard, Neighbour, Neighbourhood, Notice};
use crate::network::{LINK, Network, PAIR, Route, address};
use crate::pairing::{Answer, CODE_LIFE, Identity, OpenCode, PairingProblem, Question, Talk};
use crate::peer::{Active, Pace, Peer};
use crate::places::Places;
use crate::playback::{Playback, Queue};
use crate::session::{Arrival, Outbox, greet, run};
use crate::sign_in::{Cookies, SignInId, SignInProblem, SignIns, ended};
use crate::store::{Removed, SavedDevice, SavedDevices, Store, key, save_devices};
use crate::wire::{unix_millis, unix_seconds};

pub const MAX_DEVICES: usize = 16;
const CALL: Duration = Duration::from_secs(20);
// How long two devices that called each other at once may take to both get through.
const AT_ONCE: Duration = Duration::from_secs(3);
const IGNORED: Duration = Duration::from_secs(60);
const OTHER_VERSION: Duration = Duration::from_secs(600);
const FIRST_CALL: Duration = Duration::from_secs(15);
const NO_NETWORK: Duration = Duration::from_secs(30);
// Of devices that were removed while they were away.
const MAX_REMOVED: usize = 16;
const DAY: u64 = 24 * 60 * 60;
// For so long it's kept in mind that a removed device has to be told.
const REMOVED: u64 = 30 * DAY;
// A device that was away for longer isn't looked for. One that only calls has to keep listening for that, which costs
// battery, so it gives up earlier.
const SOUGHT: u64 = 30 * DAY;
const SOUGHT_ALONE: u64 = 14 * DAY;
// While nobody looks at the app.
const SEARCH: Duration = Duration::from_secs(60);
// The marks are new then, and so is all that was kept of what others on the network have said.
const RENEW: Duration = Duration::from_secs(600);
const LOOKS_FOR_ALL: Duration = Duration::from_secs(600);
const FAREWELL: Duration = Duration::from_secs(60);
const NAMES: Duration = Duration::from_secs(60);
// In milliseconds. Below it, nothing is written.
const CLOCKS: u64 = 60 * 1000;
const SAME_PLACE: Duration = Duration::from_secs(1);
// The codes that TLS has in QUIC.
const TLS: Range<u64> = 0x100..0x200;

#[derive(Clone, Default)]
pub struct Local {
    pub playback: Option<Playback>,
    pub queue: Arc<Queue>,
}

// What the app wants.
pub enum Request {
    OpenPairing,
    EnterCode(PairingCode),
    PairWith(EndpointId),
    AnswerPairing(bool),
    StopPairing,
    Remove(EndpointId),
    Rename(String),
    Command(EndpointId, Command),
    Take(EndpointId),
    Offer(EndpointId),
    Ready(HandoverId),
    GiveUp(HandoverId),
    Stopped(HandoverId, Option<Playback>),
    AskToSignIn(EndpointId),
    AnswerSignIn(SignInId, bool),
    GiveSignIn(SignInId, Cookies),
    FinishSignIn(SignInId, bool),
    StopSignIn(SignInId, SignInProblem),
    Wake,
    Rest(bool),
    Unseen(bool),
    LookForAll,
    Close(oneshot::Sender<()>),
}

// What the connections report.
pub enum Inner {
    Accepted(Connection),
    // By a device that wants to be paired.
    Called { window: u64, connection: Connection },
    Moved { endpoint: EndpointId },
    // For the pairing with that number, or for finding paired devices.
    Heard { window: Option<u64>, heard: Heard },
    Greeted { peer: EndpointId, is_caller: bool, result: Result<Box<Arrival>, Option<Closing>> },
    Said { peer: EndpointId, number: u64, message: Message },
    Seen { peer: EndpointId, address: SocketAddr },
    Lost { peer: EndpointId, number: u64, reason: Option<Closing> },
    Compare { talk: u64, with: EndpointId, name: String, question: Question, answer: oneshot::Sender<Answer> },
    Identify { talk: u64, identity: oneshot::Sender<Identity> },
    Save { talk: u64, device: SavedDevice, saved: oneshot::Sender<bool> },
    // May be paired over there, but isn't here.
    Stray(Removed),
    // It knows now that it was removed.
    Told(EndpointId),
    PairingEnded { talk: u64, result: Result<(), PairingProblem> },
}

type Presence = Box<dyn Send + Sync>;

// Everything that lasts as long as the window. It has an identity of its own, which is gone with it.
struct Pairing {
    number: u64,
    network: Network,
    name: String,
    // Until it's used or too old.
    code: Option<Arc<OpenCode>>,
    nearby: Vec<Found>,
    presence: Option<Presence>,
    talk: Option<Talking>,
}

// The one device that this one is being paired with.
struct Talking {
    number: u64,
    with: EndpointId,
    is_caller: bool,
    answer: Option<oneshot::Sender<Answer>>,
    // From here on the usual identity is needed too.
    is_agreed: bool,
    // Saved here, but not certain to be saved on the other device yet.
    added: Option<EndpointId>,
}

pub struct Engine {
    store: Arc<dyn Store>,
    name: String,
    abilities: Abilities,
    route: Route,
    key: Option<SecretKey>,
    port: u16,
    network: Option<Network>,
    door: Arc<Door>,
    is_resting: bool,
    is_unseen: bool,
    // Since the last sign that a missing device may be back.
    searched_since: Instant,
    // Until then, also for those that have been away for long.
    looks_for_all: Option<Instant>,
    next_open: Option<Instant>,
    neighbourhood: Arc<dyn Neighbourhood>,
    // For the paired devices that are away.
    presence: Option<Presence>,
    joined: Instant,
    next_join: Option<Instant>,
    next_farewell: Instant,
    peers: HashMap<EndpointId, Peer>,
    places: Places,
    removed: Vec<Removed>,
    pairing: Option<Pairing>,
    // None until there is a key.
    handovers: Option<Handovers>,
    sign_ins: Option<SignIns>,
    counter: u64,
    local: watch::Receiver<Local>,
    // What the others were told last.
    told: Local,
    requests: Receiver<Request>,
    inner: Receiver<Inner>,
    inner_sender: Sender<Inner>,
    events: Sender<Event>,
    waiting_events: Vec<Event>,
    has_changed: bool,
}

impl Engine {
    #[expect(clippy::too_many_arguments, reason = "everything the engine stands on, for one caller")]
    pub fn new(
        store: Arc<dyn Store>,
        saved: SavedDevices,
        places: Places,
        name: String,
        abilities: Abilities,
        route: Route,
        neighbourhood: Arc<dyn Neighbourhood>,
        is_resting: bool,
        local: watch::Receiver<Local>,
        requests: Receiver<Request>,
        events: Sender<Event>,
    ) -> Self {
        let (inner_sender, inner) = channel(64);
        let port = saved.port;
        let now = unix_seconds();
        let devices =
            saved.devices.into_iter().map(|it| SavedDevice { seen: if it.seen == 0 { now } else { it.seen }, ..it });
        let peers = devices.map(|it| (it.id, Peer::new(it, Duration::ZERO))).collect();
        let mut removed = saved.removed;
        removed.retain(|it| now.saturating_sub(it.at) < REMOVED);
        Self {
            store,
            name: clean_name(&name),
            abilities,
            route,
            key: None,
            port,
            network: None,
            door: Arc::default(),
            is_resting,
            is_unseen: false,
            searched_since: Instant::now(),
            looks_for_all: None,
            next_open: None,
            neighbourhood,
            presence: None,
            joined: Instant::now(),
            next_join: None,
            next_farewell: Instant::now(),
            peers,
            places,
            removed,
            pairing: None,
            handovers: None,
            sign_ins: None,
            counter: 0,
            local,
            told: Local::default(),
            requests,
            inner,
            inner_sender,
            events,
            waiting_events: Vec::new(),
            has_changed: true,
        }
    }

    pub async fn run(mut self) {
        let closed = loop {
            self.settle().await;
            self.tell().await;
            let deadline = self.deadline();
            tokio::select! {
                request = self.requests.recv() => match request {
                    None => break None,
                    Some(Request::Close(closed)) => break Some(closed),
                    Some(request) => self.on_request(request).await,
                },
                Some(inner) = self.inner.recv() => self.on_inner(inner).await,
                Ok(()) = self.local.changed() => self.on_local(),
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => self.on_time().await,
            }
        };
        for peer in self.peers.values() {
            if let Some(active) = &peer.active {
                Closing::Off.close(&active.connection);
            }
        }
        self.presence = None;
        if let Some(pairing) = self.pairing.take() {
            pairing.network.close().await;
        }
        if let Some(network) = self.network.take() {
            network.close().await;
        }
        if let Some(closed) = closed {
            let _ = closed.send(());
        }
    }

    fn deadline(&self) -> Option<Instant> {
        let calls = self.peers.values().filter(|_| self.network.is_some()).filter_map(|peer| peer.next_call);
        let code = self.pairing.as_ref().and_then(|pairing| pairing.code.as_ref()).map(|code| code.expires);
        let handover = self.handovers.as_ref().and_then(Handovers::deadline);
        let sign_in = self.sign_ins.as_ref().and_then(SignIns::deadline);
        let renewal = self.presence.as_ref().map(|_| self.joined + RENEW);
        let search = self
            .presence
            .as_ref()
            .filter(|_| self.is_unseen && !self.abilities.answers)
            .map(|_| self.searched_since + SEARCH);
        let all = self.looks_for_all.filter(|until| *until > Instant::now());
        calls
            .chain(renewal)
            .chain(search)
            .chain(all)
            .chain(code)
            .chain(handover)
            .chain(sign_in)
            .chain(self.next_open)
            .chain(self.next_join)
            .min()
    }

    async fn tell(&mut self) {
        if self.has_changed {
            self.has_changed = false;
            let mut devices: Vec<_> = self.peers.values().map(Peer::device).collect();
            devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
            self.waiting_events.push(Event::Devices(devices.into()));
        }
        for event in self.waiting_events.drain(..) {
            // Without a receiver nobody wants to know.
            let _ = self.events.send(event).await;
        }
    }

    // Listens only while there is someone to listen to.
    async fn settle(&mut self) {
        let is_pairing = self.pairing.as_ref().and_then(|pairing| pairing.talk.as_ref()).is_some_and(|it| it.is_agreed);
        if (self.peers.is_empty() || self.is_resting) && !is_pairing {
            self.next_open = None;
            self.presence = None;
            self.next_join = None;
            if let Some(network) = self.network.take() {
                tokio::spawn(network.close());
            }
            return;
        }
        if self.network.is_none() && self.next_open.is_none_or(|next| next <= Instant::now()) {
            self.next_open = None;
            if let Err(error) = self.open().await {
                log::warn!("devices can't be reached: {error:#}");
                self.next_open = Some(Instant::now() + NO_NETWORK);
            }
        }
        self.look_for_devices();
    }

    async fn open(&mut self) -> Result<()> {
        let key = match &self.key {
            Some(key) => key.clone(),
            None => {
                let store = self.store.clone();
                tokio::task::spawn_blocking(move || key(&*store)).await??
            }
        };
        self.handovers.get_or_insert_with(|| Handovers::new(key.public()));
        self.sign_ins.get_or_insert_with(|| SignIns::new(key.public()));
        self.key = Some(key.clone());
        self.admit();
        // A device that nobody calls has no use for a port that stays the same, by which strangers could know it again.
        let port = if self.abilities.answers { self.port } else { 0 };
        let door = Some(self.door.clone());
        let inner = self.inner_sender.clone();
        let network = Network::open(key, port, &self.route, LINK, door, Inner::Accepted, inner).await?;
        if self.port == 0 && self.abilities.answers {
            self.port = network.port().unwrap_or(0);
        }
        self.network = Some(network);
        Ok(())
    }

    // To call whenever the paired devices change.
    fn admit(&self) {
        let Some(own) = self.own() else { return };
        let paired = self.peers.values().map(|peer| (peer.saved.id, peer.saved.finding));
        let removed = self.removed.iter().map(|removed| (removed.id, removed.finding));
        let known = if self.abilities.answers { paired.chain(removed).collect() } else { Vec::new() };
        self.door.admit(own, known);
    }

    // Tells the network about this device only while one of the paired ones is missing.
    fn look_for_devices(&mut self) {
        let is_any_missing = self.peers.values().any(|peer| peer.active.is_none() && self.is_sought(peer));
        let is_wanted = is_any_missing && !matches!(self.pace(), Pace::Unseen(_));
        let port = self.network.as_ref().and_then(Network::port).filter(|_| is_wanted);
        let (Some(port), Some(own)) = (port, self.own()) else {
            self.presence = None;
            self.next_join = None;
            return;
        };
        if self.joined.elapsed() >= RENEW {
            self.presence = None;
        }
        if self.presence.is_some() || self.next_join.is_some_and(|next| next > Instant::now()) {
            return;
        }
        let paired = self.peers.values().filter(|peer| self.is_sought(peer)).map(|peer| &peer.saved);
        let notice = self.abilities.answers.then(|| Notice { port, facts: finding::facts(own, paired) });
        self.presence = self.join(notice, None);
        self.joined = Instant::now();
        self.next_join = self.presence.is_none().then(|| Instant::now() + NO_NETWORK);
    }

    fn is_sought(&self, peer: &Peer) -> bool {
        let limit = if self.abilities.answers { SOUGHT } else { SOUGHT_ALONE };
        peer.active.is_some()
            || self.looks_for_all.is_some_and(|until| Instant::now() < until)
            || unix_seconds().saturating_sub(peer.saved.seen) < limit
    }

    fn pace(&self) -> Pace {
        if self.abilities.answers {
            Pace::Together
        } else if self.is_unseen && self.searched_since.elapsed() >= SEARCH {
            Pace::Unseen(self.searched_since)
        } else {
            Pace::Alone
        }
    }

    fn join(&self, notice: Option<Notice>, window: Option<u64>) -> Option<Presence> {
        let inner = self.inner_sender.clone();
        let hear = move |heard| {
            let _ = inner.blocking_send(Inner::Heard { window, heard });
        };
        let presence = self.neighbourhood.join(notice, Box::new(hear));
        presence.inspect_err(|error| log::warn!("devices nearby can't be found: {error:#}")).ok()
    }

    fn own(&self) -> Option<EndpointId> {
        self.key.as_ref().map(SecretKey::public)
    }

    async fn on_request(&mut self, request: Request) {
        match request {
            Request::OpenPairing => self.open_pairing(true).await,
            Request::EnterCode(code) => self.enter_code(code).await,
            Request::PairWith(id) => self.pair_with(id).await,
            Request::AnswerPairing(is_same) => {
                let talk = self.pairing.as_mut().and_then(|pairing| pairing.talk.as_mut());
                if let Some(answer) = talk.and_then(|talk| talk.answer.take()) {
                    let _ = answer.send(if is_same { Answer::Yes } else { Answer::No });
                }
            }
            Request::StopPairing => self.forget_pairing(),
            Request::Remove(id) => {
                if let Some(peer) = self.peers.get(&id) {
                    self.removed.retain(|removed| removed.id != id);
                    self.removed.insert(0, Removed::now(id, peer.saved.finding));
                    self.removed.truncate(MAX_REMOVED);
                }
                if self.forget(id) {
                    self.save().await;
                    self.forget_places(id).await;
                }
            }
            Request::Rename(name) => {
                self.name = clean_name(&name);
                self.send_all(&Message::Name { name: self.name.clone() });
            }
            Request::Command(id, command) => self.send(id, Message::Command { command }),
            Request::Take(id) => {
                let playback = self.playback_of(id);
                self.hand_over(id, |handovers, id| handovers.take(id, playback));
            }
            Request::Offer(id) => self.hand_over(id, Handovers::offer),
            Request::Ready(handover) => self.step(|it| it.on_ready(handover)),
            Request::GiveUp(handover) => self.step(|it| it.give_up(handover)),
            Request::Stopped(handover, playback) => {
                let queue = self.local.borrow().queue.clone();
                self.step(|handovers| handovers.on_stopped(handover, playback, &queue));
            }
            Request::AskToSignIn(id) => {
                let peer = self.peers.get(&id).filter(|peer| peer.active.is_some());
                let problem = match peer.map(|peer| peer.saved.abilities) {
                    None => Some(SignInProblem::NotConnected),
                    Some(None) => Some(SignInProblem::OtherVersion),
                    Some(Some(abilities)) => (!abilities.signs_in).then_some(SignInProblem::Unable),
                };
                match problem {
                    Some(problem) => self.do_steps(vec![ended(0, id, problem)]),
                    None => self.sign_in(|it| it.ask(id)),
                }
            }
            Request::AnswerSignIn(id, is_same) => self.sign_in(|it| it.answer(id, is_same)),
            Request::GiveSignIn(id, cookies) => self.sign_in(|it| it.give(id, cookies)),
            Request::FinishSignIn(id, is_accepted) => self.sign_in(|it| it.finish(id, is_accepted)),
            Request::StopSignIn(id, problem) => self.sign_in(|it| it.stop(id, problem)),
            Request::Wake => {
                if let Some(network) = &self.network {
                    let endpoint = network.endpoint.clone();
                    tokio::spawn(async move { endpoint.network_change().await });
                }
                // It may be another network, where the calls on their way lead nowhere and nobody has been heard yet.
                self.presence = None;
                self.next_open = None;
                self.searched_since = Instant::now();
                self.peers.values_mut().for_each(Peer::stop_calling);
                self.call_everyone(Duration::ZERO);
            }
            Request::Rest(is_resting) => self.set_resting(is_resting),
            Request::Unseen(is_unseen) => {
                if replace(&mut self.is_unseen, is_unseen) != is_unseen {
                    self.searched_since = Instant::now();
                    if !is_unseen {
                        self.call_everyone(Duration::ZERO);
                    }
                }
            }
            Request::LookForAll => {
                self.looks_for_all = Some(Instant::now() + LOOKS_FOR_ALL);
                self.presence = None;
                self.call_everyone(Duration::ZERO);
            }
            Request::Close(_) => {}
        }
    }

    async fn on_inner(&mut self, inner: Inner) {
        match inner {
            Inner::Accepted(connection) => self.on_accepted(connection).await,
            Inner::Called { window, connection } => self.on_called(window, connection),
            Inner::Moved { endpoint } if self.own() == Some(endpoint) => {
                // Under new marks, as this may be another network.
                self.presence = None;
                self.searched_since = Instant::now();
                self.call_everyone(SAME_PLACE);
            }
            Inner::Moved { .. } => {}
            Inner::Heard { window: None, heard } => self.on_marks(heard),
            Inner::Heard { window: Some(window), heard } => self.on_nearby(window, heard),
            Inner::Greeted { peer, is_caller, result } => {
                if is_caller && let Some(peer) = self.peers.get_mut(&peer) {
                    peer.call = None;
                }
                match result {
                    Ok(arrival) => self.on_arrival(*arrival).await,
                    Err(reason) => self.on_no_greeting(peer, is_caller, reason).await,
                }
            }
            Inner::Said { peer, number, message } => {
                if self.is_current(peer, number) {
                    self.on_message(peer, message).await;
                }
            }
            Inner::Seen { peer, address } => {
                if self.peers.contains_key(&peer) {
                    self.note_place(peer, address).await;
                }
            }
            Inner::Lost { peer, number, reason } => {
                if self.is_current(peer, number) {
                    self.on_lost(peer, reason).await;
                }
            }
            Inner::Compare { talk, with, name, question, answer } => {
                self.on_compare(talk, with, &name, question, answer);
            }
            Inner::Identify { talk, identity } => {
                let Some(talk) = self.talk(talk) else { return };
                talk.is_agreed = true;
                self.next_open = None;
                self.settle().await;
                if let (Some(network), Some(key)) = (&self.network, &self.key) {
                    let port = network.port().unwrap_or(0);
                    let _ = identity.send(Identity { key: key.clone(), name: self.name.clone(), port });
                }
            }
            Inner::Save { talk, device, saved } => {
                if self.talk(talk).is_some() {
                    let _ = saved.send(self.add(device).await);
                }
            }
            Inner::Stray(stray) => {
                if !self.peers.contains_key(&stray.id) {
                    self.removed.insert(0, stray);
                    self.removed.truncate(MAX_REMOVED);
                    self.admit();
                    self.save().await;
                }
            }
            Inner::Told(id) => self.on_told(id).await,
            Inner::PairingEnded { talk, result } => self.on_pairing_ended(talk, result).await,
        }
    }

    async fn on_time(&mut self) {
        let now = Instant::now();
        if self.pairing.as_ref().and_then(|it| it.code.as_ref()).is_some_and(|code| code.expires <= now) {
            self.close_code();
            self.waiting_events.push(Event::CodeExpired);
        }
        self.step(|handovers| handovers.on_time(now));
        self.sign_in(|it| it.on_time(now));
        let due: Vec<_> = self
            .peers
            .values()
            .filter(|it| it.next_call.is_some_and(|next| next <= now))
            .map(|it| it.saved.id)
            .collect();
        for id in due {
            self.call(id);
        }
    }

    // The conversation with that number, if it's the one that counts.
    fn talk(&mut self, number: u64) -> Option<&mut Talking> {
        self.pairing.as_mut()?.talk.as_mut().filter(|talk| talk.number == number)
    }

    fn close_code(&mut self) {
        if let Some(code) = self.pairing.as_mut().and_then(|pairing| pairing.code.take()) {
            code.close();
        }
    }

    // A new code gets a new identity, which the notice for others nearby names too. Whoever only types a code doesn't need
    // to be found.
    async fn open_pairing(&mut self, is_found: bool) {
        if self.is_resting {
            self.waiting_events.push(Event::PairingFailed(PairingProblem::NoNetwork));
            return;
        }
        let name = self.pairing.as_ref().map_or_else(random_name, |pairing| pairing.name.clone());
        self.forget_pairing();
        if self.peers.len() >= MAX_DEVICES {
            self.waiting_events.push(Event::PairingFailed(PairingProblem::TooManyDevices));
            return;
        }
        self.counter += 1;
        let window = self.counter;
        let mut code = PairingCode { secret: rand::random(), addresses: Vec::new() };
        let report = move |connection| Inner::Called { window, connection };
        let network = Network::open(code.key(), 0, &self.route, PAIR, None, report, self.inner_sender.clone()).await;
        let network = match network {
            Ok(network) => network,
            Err(error) => {
                log::warn!("devices can't be paired: {error:#}");
                self.waiting_events.push(Event::PairingFailed(PairingProblem::NoNetwork));
                return;
            }
        };
        code.addresses = network.local_addresses();
        if code.addresses.is_empty() && self.route.relays.is_empty() {
            self.waiting_events.push(Event::PairingFailed(PairingProblem::NoNetwork));
            return;
        }
        let notice = || Some(Notice { port: network.port()?, facts: nearby::facts(&name, code.id()) });
        let notice = if self.abilities.answers { notice() } else { None };
        let presence = is_found.then(|| self.join(notice, Some(window))).flatten();
        self.pairing = Some(Pairing {
            number: window,
            network,
            name,
            code: Some(Arc::new(OpenCode::new(code.secret))),
            nearby: Vec::new(),
            presence,
            talk: None,
        });
        self.waiting_events.push(Event::Code { code, lasts: CODE_LIFE });
        self.tell_nearby();
    }

    async fn enter_code(&mut self, code: PairingCode) {
        if self.pairing.is_none() {
            self.open_pairing(false).await;
        }
        let Some(pairing) = &self.pairing else { return };
        let id = code.id();
        if pairing.network.endpoint.id() == id {
            self.end_pairing(PairingProblem::OwnCode);
            return;
        }
        self.start_talk(id, &code.addresses, Some(code.secret));
    }

    async fn pair_with(&mut self, id: EndpointId) {
        let nearby = self.pairing.as_ref().map(|pairing| pairing.nearby.as_slice()).unwrap_or_default();
        match nearby.iter().find(|found| found.device.id.0 == id).map(|found| found.addresses.clone()) {
            Some(addresses) => self.start_talk(id, &addresses, None),
            None => self.end_pairing(PairingProblem::NotReached),
        }
    }

    fn start_talk(&mut self, with: EndpointId, addresses: &[SocketAddr], secret: Option<[u8; SECRET]>) {
        let Some(pairing) = &mut self.pairing else { return };
        self.counter += 1;
        let number = self.counter;
        pairing.talk = Some(Talking { number, with, is_caller: true, answer: None, is_agreed: false, added: None });
        let own = pairing.network.endpoint.id();
        let endpoint = pairing.network.endpoint.clone();
        let address = address(with, addresses, &self.route.relays);
        let (name, random_name) = (self.name.clone(), pairing.name.clone());
        let inner = self.inner_sender.clone();
        tokio::spawn(async move {
            let problem = match timeout(CALL, endpoint.connect(address, PAIR)).await {
                Ok(Ok(connection)) => {
                    return Talk { own, connection, name, random_name, number, inner }.scan(secret).await;
                }
                Ok(Err(error)) if is_refused(&error) => PairingProblem::CodeRefused,
                _ => PairingProblem::NotReached,
            };
            let _ = inner.send(Inner::PairingEnded { talk: number, result: Err(problem) }).await;
        });
    }

    fn on_called(&mut self, window: u64, connection: Connection) {
        let Some(pairing) = self.pairing.as_mut().filter(|pairing| pairing.number == window) else { return };
        // Both people clicked at the same moment. The device with the lower ID gets its way.
        let caller = connection.remote_id();
        if pairing.talk.as_ref().is_some_and(|talk| talk.is_caller && talk.with == caller) {
            if pairing.network.endpoint.id() < caller {
                Closing::Crossed.close(&connection);
                return;
            }
            pairing.talk = None;
        }
        self.counter += 1;
        let talk = Talk {
            own: pairing.network.endpoint.id(),
            connection,
            name: self.name.clone(),
            random_name: pairing.name.clone(),
            number: self.counter,
            inner: self.inner_sender.clone(),
        };
        tokio::spawn(talk.show(pairing.code.clone()));
    }

    // The first of those who called gets here, and the others are turned away.
    fn on_compare(
        &mut self,
        number: u64,
        with: EndpointId,
        name: &str,
        question: Question,
        answer: oneshot::Sender<Answer>,
    ) {
        let Some(pairing) = &mut self.pairing else { return };
        match &pairing.talk {
            None => {}
            Some(talk) if talk.number == number => {}
            // The same as in `on_called`, for a call that came in before this device made its own.
            Some(talk) if talk.with == with && talk.is_caller => {
                if pairing.network.endpoint.id() < with {
                    let _ = answer.send(Answer::Crossed);
                    return;
                }
                pairing.talk = None;
            }
            Some(_) => {
                let _ = answer.send(Answer::No);
                return;
            }
        }
        let talk = pairing.talk.get_or_insert(Talking {
            number,
            with,
            is_caller: false,
            answer: None,
            is_agreed: false,
            added: None,
        });
        let name = name.into();
        let event = match question {
            Question::IsIt => Event::ConfirmPairing { name },
            Question::IsSame(number) => Event::ComparePairing { name, number },
            Question::None => {
                let _ = answer.send(Answer::Yes);
                self.waiting_events.push(Event::AwaitPairing { name });
                return;
            }
        };
        talk.answer = Some(answer);
        pairing.presence = None;
        self.close_code();
        self.waiting_events.push(event);
    }

    fn on_nearby(&mut self, window: u64, heard: Heard) {
        let Some(pairing) = self.pairing.as_mut().filter(|pairing| pairing.number == window) else { return };
        match heard {
            Heard::Gone(notice) => pairing.nearby.retain(|found| found.notice != notice),
            Heard::Notice(neighbour) => {
                let Some(found) = nearby::read(local(neighbour)) else { return };
                if found.device.id.0 == pairing.network.endpoint.id() || found.addresses.is_empty() {
                    return;
                }
                pairing.nearby.retain(|it| it.notice != found.notice && it.device.id != found.device.id);
                if pairing.nearby.len() >= MAX_NEARBY {
                    return;
                }
                pairing.nearby.push(found);
                pairing.nearby.sort_by(|a, b| a.device.name.cmp(&b.device.name));
            }
        }
        self.tell_nearby();
    }

    fn tell_nearby(&mut self) {
        let Some(pairing) = &self.pairing else { return };
        self.waiting_events.push(Event::Nearby {
            name: pairing.name.as_str().into(),
            devices: pairing.nearby.iter().map(|found| found.device.clone()).collect(),
            is_searching: pairing.presence.is_some(),
        });
    }

    // One of the paired devices may be somewhere else now.
    fn on_marks(&mut self, heard: Heard) {
        let Heard::Notice(neighbour) = heard else { return };
        let Some(marks) = Marks::of(&neighbour) else { return };
        let neighbour = local(neighbour);
        let missing = self.peers.values().filter(|peer| peer.active.is_none() && peer.status == Status::Away);
        let found = missing.map(|peer| &peer.saved).find(|saved| marks.are_from(saved.id, &saved.finding));
        let Some(id) = found.map(|saved| saved.id) else { return self.say_farewell(&marks, &neighbour.addresses) };
        // If this device doesn't answer, the other one won't call at the same moment.
        let is_alone = !self.abilities.answers;
        if let Some(peer) = self.peers.get_mut(&id).filter(|peer| !peer.is_calling(&neighbour.addresses)) {
            peer.heard = neighbour.addresses;
            if peer.call.is_some() && !peer.may_interrupt() {
                return;
            }
            // The notice says that it's there now. A call on its way began before that, and may wait for long until it
            // asks again.
            peer.stop_calling();
            peer.call_soon(is_alone);
        }
    }

    // A device that was removed here and doesn't know it yet. One that can call finds out by itself.
    fn say_farewell(&mut self, marks: &Marks, addresses: &[SocketAddr]) {
        if self.abilities.answers || self.next_farewell > Instant::now() {
            return;
        }
        let Some(removed) = self.removed.iter().find(|it| marks.are_from(it.id, &it.finding)) else { return };
        let (Some(network), Some(own)) = (&self.network, self.own()) else { return };
        self.next_farewell = Instant::now() + FAREWELL;
        let (id, endpoint) = (removed.id, network.endpoint.clone());
        let ticket = ticket(&removed.finding, own, id, 0);
        let address = address(id, addresses, &self.route.relays);
        let hello = Hello::new(self.name.clone(), self.abilities);
        let inner = self.inner_sender.clone();
        tokio::spawn(async move {
            let Ok(Ok(connection)) = timeout(CALL, connect(&endpoint, address, ticket)).await else { return };
            let is_told = match greet(connection, own, hello, true).await {
                Ok(arrival) => {
                    Closing::NotPaired.close(&arrival.connection);
                    true
                }
                Err(reason) => reason == Some(Closing::NotPaired),
            };
            if is_told {
                let _ = inner.send(Inner::Told(id)).await;
            }
        });
    }

    async fn on_told(&mut self, id: EndpointId) {
        let count = self.removed.len();
        self.removed.retain(|removed| removed.id != id);
        if self.removed.len() != count {
            self.admit();
            self.save().await;
        }
    }

    async fn note_place(&mut self, id: EndpointId, address: SocketAddr) {
        let here = self.network.as_ref().and_then(Network::place);
        if !here.is_some_and(|here| self.places.note(id, here, address)) {
            return;
        }
        self.save_places().await;
    }

    async fn forget_places(&mut self, id: EndpointId) {
        if self.places.forget(id) {
            self.save_places().await;
        }
    }

    async fn save_places(&self) {
        let store = self.store.clone();
        let bytes = self.places.to_bytes();
        let saved = tokio::task::spawn_blocking(move || Places::save(&*store, &bytes?)).await;
        if let Err(error) = saved.map_err(Into::into).flatten() {
            log::warn!("where the paired devices are wasn't saved: {error:#}");
        }
    }

    fn playback_of(&self, id: EndpointId) -> Option<Playback> {
        self.peers.get(&id)?.playback.clone()
    }

    fn set_resting(&mut self, is_resting: bool) {
        if replace(&mut self.is_resting, is_resting) == is_resting {
            return;
        }
        self.next_open = None;
        self.searched_since = Instant::now();
        if !is_resting {
            return self.call_everyone(Duration::ZERO);
        }
        if self.pairing.as_ref().is_some_and(|pairing| pairing.talk.is_none()) {
            self.forget_pairing();
        }
        for id in self.peers.keys().copied().collect::<Vec<_>>() {
            self.lose_handover(id);
            self.sign_in(|it| it.on_lost(id));
            let Some(peer) = self.peers.get_mut(&id) else { continue };
            peer.stop_calling();
            peer.next_call = None;
            if let Some(active) = &peer.active {
                Closing::Off.close(&active.connection);
            }
            // Also one that needed an update or was ignored, as it gets its next call once this is over.
            if peer.active.is_some() || peer.status != Status::Away {
                peer.on_away(Status::Away);
                self.has_changed = true;
            }
        }
    }

    // Dropping the answer ends the conversation, if there is one.
    fn forget_pairing(&mut self) {
        self.close_code();
        if let Some(pairing) = self.pairing.take() {
            tokio::spawn(pairing.network.close());
        }
    }

    fn end_pairing(&mut self, problem: PairingProblem) {
        if self.pairing.is_none() {
            return;
        }
        self.forget_pairing();
        if problem != PairingProblem::Stopped {
            self.waiting_events.push(Event::PairingFailed(problem));
        }
    }

    async fn on_pairing_ended(&mut self, number: u64, result: Result<(), PairingProblem>) {
        let Some(talk) = self.talk(number) else {
            // One that called and never got as far as a question.
            if let Err(problem @ (PairingProblem::CodeRefused | PairingProblem::OtherVersion)) = result {
                self.end_pairing(problem);
            } else if self.pairing.as_ref().and_then(|it| it.code.as_ref()).is_some_and(|code| !code.is_open()) {
                self.close_code();
                self.waiting_events.push(Event::CodeExpired);
            }
            return;
        };
        let added = talk.added;
        match result {
            Ok(()) => {
                log::info!("a device was paired");
                self.forget_pairing();
                if let Some(peer) = added.and_then(|id| self.peers.get(&id)) {
                    let paired = Event::Paired { id: DeviceId(peer.saved.id), name: peer.name.clone() };
                    self.waiting_events.push(paired);
                }
            }
            // The other device's own call is on its way.
            Err(PairingProblem::Crossed) => {
                if let Some(pairing) = &mut self.pairing {
                    pairing.talk = None;
                }
            }
            Err(problem) => {
                log::info!("no device was paired: {problem:?}");
                if added.is_some_and(|id| self.forget(id)) {
                    self.save().await;
                }
                self.end_pairing(problem);
            }
        }
    }

    async fn add(&mut self, device: SavedDevice) -> bool {
        let id = device.id;
        // The one that scanned calls first. This is for when it doesn't.
        let talk = self.pairing.as_ref().and_then(|pairing| pairing.talk.as_ref());
        let first_call = if talk.is_some_and(|talk| talk.is_caller) { Duration::ZERO } else { FIRST_CALL };
        self.forget(id);
        self.removed.retain(|removed| removed.id != id);
        self.peers.insert(id, Peer::new(device, first_call));
        self.admit();
        self.presence = None;
        self.has_changed = true;
        if !self.save().await {
            self.forget(id);
            return false;
        }
        if let Some(talk) = self.pairing.as_mut().and_then(|pairing| pairing.talk.as_mut()) {
            talk.added = Some(id);
        }
        true
    }

    // From here on it's a stranger, and strangers are turned away.
    fn forget(&mut self, id: EndpointId) -> bool {
        self.lose_handover(id);
        self.sign_in(|it| it.forget(id));
        let Some(peer) = self.peers.remove(&id) else { return false };
        self.presence = None;
        self.admit();
        if let Some(active) = peer.active {
            Closing::NotPaired.close(&active.connection);
        }
        self.has_changed = true;
        true
    }

    async fn on_removed_by(&mut self, id: EndpointId) {
        let Some(name) = self.peers.get(&id).map(|peer| peer.name.clone()) else { return };
        log::info!("a paired device doesn't know this one any more");
        self.forget(id);
        self.save().await;
        self.forget_places(id).await;
        self.waiting_events.push(Event::RemovedBy { id: DeviceId(id), name });
    }

    async fn save(&mut self) -> bool {
        let devices = self.peers.values().map(|peer| peer.saved.clone()).collect();
        let saved = SavedDevices::new(self.port, devices, self.removed.clone());
        let store = self.store.clone();
        let result = tokio::task::spawn_blocking(move || save_devices(&*store, &saved)).await;
        let result = result.map_err(Into::into).flatten();
        if let Err(error) = &result {
            log::error!("the paired devices couldn't be saved: {error:#}");
            self.waiting_events.push(Event::NotSaved);
        }
        result.is_ok()
    }

    fn call_everyone(&mut self, wait: Duration) {
        for peer in self.peers.values_mut().filter(|peer| peer.active.is_none() && peer.status == Status::Away) {
            peer.call_soon(true);
            peer.call_in(wait);
        }
    }

    fn call(&mut self, id: EndpointId) {
        let is_sought = self.peers.get(&id).is_some_and(|peer| self.is_sought(peer));
        let (Some(network), Some(own), Some(peer)) = (&self.network, self.own(), self.peers.get_mut(&id)) else {
            return;
        };
        peer.next_call = None;
        if peer.call.is_some() || peer.active.is_some() || !peer.answers() || !is_sought {
            return;
        }
        if peer.status == Status::Ignored {
            peer.status = Status::Away;
            self.has_changed = true;
        }
        let endpoint = network.endpoint.clone();
        let known = self.places.of(id, network.place(), &peer.heard, &peer.saved.addresses);
        peer.called_at = Instant::now();
        let address = address(id, &known, &self.route.relays);
        let ticket = ticket(&peer.saved.finding, own, id, peer.clock());
        let hello = Hello::new(self.name.clone(), self.abilities);
        let inner = self.inner_sender.clone();
        let call = tokio::spawn(async move {
            let result = match timeout(CALL, connect(&endpoint, address, ticket)).await {
                Ok(Ok(connection)) => greet(connection, own, hello, true).await.map(Box::new),
                _ => Err(None),
            };
            let _ = inner.send(Inner::Greeted { peer: id, is_caller: true, result }).await;
        });
        peer.call = Some(call.abort_handle());
    }

    async fn on_accepted(&mut self, connection: Connection) {
        let Some(own) = self.own() else { return };
        let id = connection.remote_id();
        let hello = Hello::new(self.name.clone(), self.abilities);
        let inner = self.inner_sender.clone();
        match self.peers.get(&id) {
            None => {
                Closing::NotPaired.close(&connection);
                self.on_told(id).await;
            }
            Some(peer) if peer.status == Status::Ignored => Closing::Ignored.close(&connection),
            Some(_) => {
                tokio::spawn(async move {
                    let result = greet(connection, own, hello, false).await.map(Box::new);
                    let _ = inner.send(Inner::Greeted { peer: id, is_caller: false, result }).await;
                });
            }
        }
    }

    async fn on_arrival(&mut self, arrival: Arrival) {
        let id = arrival.peer;
        // Things may have changed since it was let in.
        let Some(peer) = self.peers.get_mut(&id) else {
            Closing::NotPaired.close(&arrival.connection);
            return;
        };
        if peer.status == Status::Ignored {
            Closing::Ignored.close(&arrival.connection);
            return;
        }
        // If only one of the two ever calls, both can't have called at once.
        let can_cross = self.abilities.answers && arrival.abilities.is_none_or(|abilities| abilities.answers);
        let is_spare = peer.active.as_ref().is_some_and(|active| match arrival.turn {
            // Only one of the two decides, so that they can't pick different ones. A later connection means that the
            // other side has lost the one before, unless both called at once.
            None => can_cross && active.since.elapsed() < AT_ONCE && active.connection.close_reason().is_none(),
            Some(turn) => turn <= active.turn,
        });
        if is_spare {
            Closing::Spare.close(&arrival.connection);
            return;
        }
        let last_turn = peer.active.as_ref().map_or(0, |active| active.turn);
        let turn = arrival.turn.unwrap_or_else(|| unix_millis().max(last_turn + 1));
        let welcome = arrival.turn.is_none().then_some(turn);
        self.counter += 1;
        let number = self.counter;
        let outbox = Arc::new(Outbox::default());
        let connection = arrival.connection.clone();
        let active = Active { number, turn, since: Instant::now(), connection, outbox: outbox.clone() };
        peer.next_call = None;
        peer.status = Status::Connected;
        log::info!("connected to a paired device");
        let now = unix_seconds();
        let is_new_day = now.saturating_sub(peer.saved.seen) >= DAY;
        if is_new_day {
            peer.saved.seen = now;
        }
        let is_other_clock = peer.saved.clock.abs_diff(arrival.clock) >= CLOCKS;
        if is_other_clock {
            peer.saved.clock = arrival.clock;
        }
        let is_changed = peer.saved.abilities != arrival.abilities || is_new_day || is_other_clock;
        peer.saved.abilities = arrival.abilities;
        peer.playback = None;
        let earlier = peer.active.replace(active);
        if let Some(earlier) = earlier {
            Closing::Spare.close(&earlier.connection);
            self.lose_handover(id);
            self.sign_in(|it| it.on_lost(id));
        }
        self.has_changed = true;
        // What it is told is what all are told. If the app has said something newer, that follows for everyone.
        self.send(id, Message::State { playback: self.told.playback.clone() });
        self.send(id, Message::Queue { queue: (*self.told.queue).clone() });
        let name = arrival.name.clone();
        run(arrival, number, welcome, outbox, self.inner_sender.clone());
        self.sign_in(|it| it.on_connected(id));
        if is_changed {
            self.save().await;
        }
        self.rename(id, &name).await;
    }

    async fn on_no_greeting(&mut self, id: EndpointId, is_caller: bool, reason: Option<Closing>) {
        let pace = self.pace();
        let Some(peer) = self.peers.get_mut(&id) else { return };
        if peer.active.is_some() {
            return;
        }
        match reason {
            // Also from one that called, only to say so.
            Some(Closing::NotPaired) => self.on_removed_by(id).await,
            Some(Closing::OtherVersion) => {
                peer.on_away(Status::OtherVersion);
                peer.call_in(OTHER_VERSION);
                self.has_changed = true;
            }
            Some(Closing::Ignored) => peer.call_in(IGNORED),
            _ if is_caller => peer.call_later(pace),
            _ => {}
        }
    }

    async fn on_lost(&mut self, id: EndpointId, reason: Option<Closing>) {
        self.lose_handover(id);
        self.sign_in(|it| it.on_lost(id));
        let Some(peer) = self.peers.get_mut(&id) else { return };
        match reason {
            Some(reason) => log::info!("a paired device has gone: {reason:?}"),
            None => log::info!("a paired device has gone"),
        }
        peer.on_away(Status::Away);
        // It was there until now.
        let is_new_day = unix_seconds().saturating_sub(peer.saved.seen) >= DAY;
        if is_new_day {
            peer.saved.seen = unix_seconds();
        }
        self.searched_since = Instant::now();
        self.has_changed = true;
        match reason {
            Some(Closing::NotPaired) => self.on_removed_by(id).await,
            // This side ended it. The other one is let in again after a while.
            Some(Closing::TooLarge | Closing::TooMuch) => {
                peer.status = Status::Ignored;
                peer.call_in(IGNORED);
            }
            Some(Closing::Ignored) => peer.call_in(IGNORED),
            // It was closed over there and calls when it's opened again.
            Some(Closing::Off) => peer.call_in(IGNORED),
            _ => peer.call_soon(!self.abilities.answers),
        }
        if is_new_day {
            self.save().await;
        }
    }

    fn is_current(&self, id: EndpointId, number: u64) -> bool {
        self.peers.get(&id).and_then(|peer| peer.active.as_ref()).is_some_and(|active| active.number == number)
    }

    fn send(&mut self, id: EndpointId, message: Message) {
        let Some(active) = self.peers.get(&id).and_then(|peer| peer.active.as_ref()) else { return };
        if !active.outbox.push(message) {
            Closing::Broken.close(&active.connection);
        }
    }

    fn send_all(&mut self, message: &Message) {
        let connected: Vec<_> = self.peers.values().filter(|it| it.active.is_some()).map(|it| it.saved.id).collect();
        for id in connected {
            self.send(id, message.clone());
        }
    }

    async fn rename(&mut self, id: EndpointId, name: &str) {
        let name = clean_name(name);
        let Some(peer) = self.peers.get_mut(&id).filter(|peer| peer.saved.name != name) else { return };
        peer.name = name.as_str().into();
        peer.saved.name = name;
        self.has_changed = true;
        // It's saved along with whatever is next, if it changes all the time.
        if peer.renamed.is_none_or(|renamed| renamed.elapsed() >= NAMES) {
            peer.renamed = Some(Instant::now());
            self.save().await;
        }
    }

    async fn on_message(&mut self, id: EndpointId, message: Message) {
        match message {
            Message::Name { name } => self.rename(id, &name).await,
            Message::State { playback } => {
                let Some(peer) = self.peers.get_mut(&id) else { return };
                peer.playback = playback;
                self.has_changed = true;
            }
            Message::Queue { queue } => {
                let Some(peer) = self.peers.get_mut(&id) else { return };
                peer.queue = Arc::new(queue);
                self.has_changed = true;
            }
            Message::Command { command } => {
                self.waiting_events.push(Event::Command { from: DeviceId(id), command });
            }
            // An older version doesn't know that nothing can play here, and would stop its video for that.
            Message::Offer { handover } if !self.abilities.plays => self.send(id, Message::Decline { handover }),
            Message::Offer { handover } => {
                let Some(peer) = self.peers.get_mut(&id) else { return };
                if !peer.offers.take(1.0) {
                    return self.send(id, Message::Decline { handover });
                }
                let playback = self.playback_of(id);
                self.step(|it| it.on_offer(id, handover, playback));
            }
            Message::Ask { handover } => {
                let has_video = self.local.borrow().playback.is_some();
                self.step(|it| it.on_ask(id, handover, has_video));
            }
            Message::Give { handover, playback, queue } => {
                self.step(|it| it.on_give(id, handover, playback, queue));
            }
            Message::Took { handover } => self.step(|it| it.on_took(id, handover)),
            Message::Decline { handover } => self.step(|it| it.on_decline(id, handover)),
            Message::SignInAsk { request, commitment } => {
                if self.abilities.signs_in {
                    self.sign_in(|it| it.on_ask(id, request, commitment));
                } else {
                    self.send(id, Message::SignInEnd { request, problem: SignInProblem::Unable });
                }
            }
            Message::SignInShow { request, random } => self.sign_in(|it| it.on_show(id, request, random)),
            Message::SignInReveal { request, random } => self.sign_in(|it| it.on_reveal(id, request, random)),
            Message::SignInAgree { request } => self.sign_in(|it| it.on_agree(id, request)),
            Message::SignInGive { request, cookies } => self.sign_in(|it| it.on_give(id, request, cookies)),
            Message::SignInDone { request, is_accepted } => self.sign_in(|it| it.on_done(id, request, is_accepted)),
            Message::SignInEnd { request, problem } => self.sign_in(|it| it.on_end(id, request, problem)),
            Message::Unknown => {}
        }
    }

    fn on_local(&mut self) {
        let local = self.local.borrow_and_update().clone();
        if !Playback::is_expected(self.told.playback.as_ref(), local.playback.as_ref()) {
            self.send_all(&Message::State { playback: local.playback.clone() });
            self.told.playback = local.playback;
        }
        if self.told.queue != local.queue {
            self.send_all(&Message::Queue { queue: (*local.queue).clone() });
            self.told.queue = local.queue;
        }
    }

    fn hand_over(&mut self, id: EndpointId, start: impl FnOnce(&mut Handovers, EndpointId) -> Vec<Step>) {
        let is_connected = self.peers.get(&id).is_some_and(|peer| peer.active.is_some());
        if is_connected {
            self.step(|handovers| start(handovers, id));
        } else if let Step::Tell(event) = failed(id, HandoverProblem::NotConnected, true) {
            self.waiting_events.push(event);
        }
    }

    fn lose_handover(&mut self, id: EndpointId) {
        self.step(|handovers| handovers.on_lost(id));
    }

    fn step(&mut self, step: impl FnOnce(&mut Handovers) -> Vec<Step>) {
        if let Some(handovers) = &mut self.handovers {
            let steps = step(handovers);
            self.do_steps(steps);
        }
    }

    fn sign_in(&mut self, step: impl FnOnce(&mut SignIns) -> Vec<Step>) {
        if let Some(sign_ins) = &mut self.sign_ins {
            let steps = step(sign_ins);
            self.do_steps(steps);
        }
    }

    fn do_steps(&mut self, steps: Vec<Step>) {
        for step in steps {
            match step {
                Step::Send(id, message) => self.send(id, message),
                Step::Tell(event) => self.waiting_events.push(event),
            }
        }
    }
}

async fn connect(endpoint: &Endpoint, address: EndpointAddr, ticket: Vec<u8>) -> Result<Connection> {
    let options = ConnectOptions::new().with_additional_alpns(vec![ticket]);
    Ok(endpoint.connect_with_opts(address, LINK, options).await?.await?)
}

// Only the addresses on this device's own networks. A notice could name any.
fn local(neighbour: Neighbour) -> Neighbour {
    let mut addresses = neighbour.addresses;
    addresses.retain(|address| is_local(address.ip()));
    addresses.sort_by_key(SocketAddr::is_ipv6);
    addresses.truncate(MAX_ADDRESSES);
    Neighbour { addresses, ..neighbour }
}

// Whether something answered that isn't the device with the code.
fn is_refused(error: &iroh::endpoint::ConnectError) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = source {
        let code = match error.downcast_ref() {
            Some(ConnectionError::ConnectionClosed(close)) => Some(close.error_code),
            Some(ConnectionError::TransportError(error)) => Some(error.code),
            _ => None,
        };
        if let Some(code) = code {
            return TLS.contains(&u64::from(code));
        }
        source = error.source();
    }
    false
}
