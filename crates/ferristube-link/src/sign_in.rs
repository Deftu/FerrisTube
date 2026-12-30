use std::collections::HashMap;
use std::fmt::{self, Debug, Formatter};
use std::time::Duration;

use blake3::derive_key;
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::device::DeviceId;
use crate::handover::Step;
use crate::link::Event;
use crate::message::Message;

// How long one device waits for the other one's next word.
const STEP: Duration = Duration::from_secs(10);
// For two people, or one with two screens, to look at the number.
const COMPARING: Duration = Duration::from_secs(120);
const SIGNING_IN: Duration = Duration::from_secs(300);
// The computer gives up first, so that the other device hears why.
const SLACK: Duration = Duration::from_secs(15);
// For handing it over and asking YouTube, also if the connection has to come back first.
const HANDING_OVER: Duration = Duration::from_secs(60);
// How long a device has to wait after so many questions that led to nothing. Each of them puts a window in front of
// somebody, and gives whoever passes on somebody else's question one more try at the same number.
const WAITS: [Duration; 6] = [
    Duration::ZERO,
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(1800),
    Duration::from_secs(3600),
];
// Where someone starts who was told no.
const REFUSED: usize = 2;
const NUMBERS: u64 = 1_000_000;
// Whatever else is in the message has to fit too.
const MAX_COOKIES: usize = 12 * 1024;

// A session with Google, made for the device that asked for it. Whoever has it is signed in.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cookies(String);

impl Cookies {
    // Nothing for what can't be the cookies of a website.
    pub fn new(header: String) -> Option<Self> {
        Some(Self(header)).filter(Self::is_valid)
    }

    pub fn into_header(self) -> String {
        self.0
    }

    pub(crate) fn is_valid(&self) -> bool {
        let is_shown = |byte: u8| byte == b' ' || byte.is_ascii_graphic();
        !self.0.is_empty() && self.0.len() <= MAX_COOKIES && self.0.bytes().all(is_shown)
    }
}

// They must not end up in a log.
impl Debug for Cookies {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("Cookies")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignInId(u64);

// Why a sign-in for another device came to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum SignInProblem {
    NotConnected,
    // The other device has an older version, which doesn't know about this.
    OtherVersion,
    // It isn't a computer.
    Unable,
    // It's already busy with one.
    Busy,
    // It was asked too often.
    TooSoon {
        seconds: u32,
    },
    // Somebody said no, or stopped it.
    Declined,
    TimedOut,
    // There's no browser on the computer that it can be done with.
    NoBrowser,
    // Nobody was signed in when the browser closed, or it didn't start.
    Failed,
    // From a newer version.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    // Gets the session.
    Asker,
    // Makes it, and has nothing of it afterwards.
    Helper,
}

enum Stage {
    // The asker's, until the other side has told its random part.
    Asking { random: [u8; 32] },
    // The helper's, until the other side has told what it committed to.
    Revealing { commitment: [u8; 32], random: [u8; 32] },
    // Both screens show the number.
    Comparing { is_own_yes: bool, is_their_yes: bool },
    // Somebody signs in, on the helper.
    SigningIn,
    // The helper keeps it until it knows that it arrived.
    Given(Cookies),
    // The asker asks YouTube about it.
    Checking,
}

struct SignIn {
    id: u64,
    peer: EndpointId,
    side: Side,
    stage: Stage,
    deadline: Instant,
}

#[derive(Default)]
struct Strikes {
    count: usize,
    until: Option<Instant>,
}

// One sign-in at a time that a computer does for another of the person's devices. Neither device decides alone: the
// number depends on the keys of both and on a random part of each, and nothing goes on before both have said yes.
pub struct SignIns {
    own: EndpointId,
    current: Option<SignIn>,
    strikes: HashMap<EndpointId, Strikes>,
    // The last one that arrived here, in case the other side didn't hear of it.
    arrived: Option<(EndpointId, u64, bool)>,
}

impl SignIns {
    pub fn new(own: EndpointId) -> Self {
        Self { own, current: None, strikes: HashMap::new(), arrived: None }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.current.as_ref().map(|it| it.deadline)
    }

    pub fn ask(&mut self, peer: EndpointId) -> Vec<Step> {
        let id = rand::random();
        if self.current.is_some() {
            return vec![ended(id, peer, SignInProblem::Busy)];
        }
        let random: [u8; 32] = rand::random();
        self.begin(id, peer, Side::Asker, Stage::Asking { random }, STEP);
        vec![Step::Send(peer, Message::SignInAsk { request: id, commitment: commit(&random) })]
    }

    fn begin(&mut self, id: u64, peer: EndpointId, side: Side, stage: Stage, time: Duration) {
        self.current = Some(SignIn { id, peer, side, stage, deadline: Instant::now() + time });
    }

    // The one that `peer` talks about, if there is one.
    fn find(&mut self, peer: EndpointId, id: u64) -> Option<&mut SignIn> {
        self.current.as_mut().filter(|it| it.peer == peer && it.id == id)
    }

    pub fn on_ask(&mut self, peer: EndpointId, id: u64, commitment: [u8; 32]) -> Vec<Step> {
        let refuse = |why| vec![Step::Send(peer, Message::SignInEnd { request: id, problem: why })];
        let wait = self.strikes.get(&peer).and_then(|strikes| strikes.until);
        let wait = wait.map(|until| until.saturating_duration_since(Instant::now())).unwrap_or_default();
        if !wait.is_zero() {
            let seconds = u32::try_from(wait.as_secs() + 1).unwrap_or(u32::MAX);
            return refuse(SignInProblem::TooSoon { seconds });
        }
        if self.current.is_some() {
            return refuse(SignInProblem::Busy);
        }
        let random: [u8; 32] = rand::random();
        self.begin(id, peer, Side::Helper, Stage::Revealing { commitment, random }, STEP);
        vec![Step::Send(peer, Message::SignInShow { request: id, random })]
    }

    pub fn on_show(&mut self, peer: EndpointId, id: u64, theirs: [u8; 32]) -> Vec<Step> {
        let own = self.own;
        let Some(it) = self.find(peer, id) else { return Vec::new() };
        let Stage::Asking { random } = it.stage else { return Vec::new() };
        it.stage = Stage::Comparing { is_own_yes: false, is_their_yes: false };
        it.deadline = Instant::now() + COMPARING + SLACK;
        let number = number(peer, own, id, &theirs, &random);
        vec![
            Step::Send(peer, Message::SignInReveal { request: id, random }),
            Step::Tell(Event::CompareSignIn { id: SignInId(id), with: DeviceId(peer), number }),
        ]
    }

    pub fn on_reveal(&mut self, peer: EndpointId, id: u64, theirs: [u8; 32]) -> Vec<Step> {
        let own = self.own;
        let Some(it) = self.find(peer, id) else { return over(peer, id) };
        let Stage::Revealing { commitment, random } = it.stage else { return Vec::new() };
        if commit(&theirs) != commitment {
            return self.end(SignInProblem::Failed);
        }
        it.stage = Stage::Comparing { is_own_yes: false, is_their_yes: false };
        it.deadline = Instant::now() + COMPARING;
        let number = number(own, peer, id, &random, &theirs);
        vec![Step::Tell(Event::SignInAsked { id: SignInId(id), from: DeviceId(peer), number })]
    }

    // What the person here says about the number.
    pub fn answer(&mut self, id: SignInId, is_same: bool) -> Vec<Step> {
        let Some(it) = self.current.as_mut().filter(|it| it.id == id.0) else { return Vec::new() };
        let Stage::Comparing { is_own_yes, .. } = &mut it.stage else { return Vec::new() };
        if !is_same {
            return self.stop(id, SignInProblem::Declined);
        }
        *is_own_yes = true;
        let peer = it.peer;
        let mut steps = vec![Step::Send(peer, Message::SignInAgree { request: id.0 })];
        steps.extend(self.go_on());
        steps
    }

    pub fn on_agree(&mut self, peer: EndpointId, id: u64) -> Vec<Step> {
        let Some(it) = self.find(peer, id) else { return over(peer, id) };
        // Later it only means that the other side is still there.
        let Stage::Comparing { is_their_yes, .. } = &mut it.stage else { return Vec::new() };
        *is_their_yes = true;
        self.go_on()
    }

    fn go_on(&mut self) -> Vec<Step> {
        let Some(it) = &mut self.current else { return Vec::new() };
        if !matches!(it.stage, Stage::Comparing { is_own_yes: true, is_their_yes: true }) {
            return Vec::new();
        }
        it.stage = Stage::SigningIn;
        it.deadline = Instant::now() + SIGNING_IN + if it.side == Side::Asker { SLACK } else { Duration::ZERO };
        self.strikes.remove(&it.peer);
        vec![Step::Tell(Event::SignInAgreed { id: SignInId(it.id), with: DeviceId(it.peer) })]
    }

    // On the helper, once somebody has signed in.
    pub fn give(&mut self, id: SignInId, cookies: Cookies) -> Vec<Step> {
        let is_right =
            |it: &&mut SignIn| it.id == id.0 && it.side == Side::Helper && matches!(it.stage, Stage::SigningIn);
        let Some(it) = self.current.as_mut().filter(is_right) else { return Vec::new() };
        it.stage = Stage::Given(cookies.clone());
        it.deadline = Instant::now() + HANDING_OVER;
        vec![Step::Send(it.peer, Message::SignInGive { request: id.0, cookies })]
    }

    pub fn on_give(&mut self, peer: EndpointId, id: u64, cookies: Cookies) -> Vec<Step> {
        if let Some((_, _, is_accepted)) = self.arrived.filter(|(from, last, _)| *from == peer && *last == id) {
            return vec![Step::Send(peer, Message::SignInDone { request: id, is_accepted })];
        }
        // Nobody here is waiting for it any more, or ever was.
        let Some(it) = self.find(peer, id) else { return over(peer, id) };
        if it.side != Side::Asker || !matches!(it.stage, Stage::SigningIn) {
            return Vec::new();
        }
        it.stage = Stage::Checking;
        it.deadline = Instant::now() + HANDING_OVER;
        vec![Step::Tell(Event::SignInArrived { id: SignInId(id), from: DeviceId(peer), cookies })]
    }

    // On the asker, once YouTube has answered.
    pub fn finish(&mut self, id: SignInId, is_accepted: bool) -> Vec<Step> {
        let is_right = |it: &mut SignIn| it.id == id.0 && matches!(it.stage, Stage::Checking);
        let Some(it) = self.current.take_if(is_right) else { return Vec::new() };
        self.arrived = Some((it.peer, id.0, is_accepted));
        vec![Step::Send(it.peer, Message::SignInDone { request: id.0, is_accepted })]
    }

    pub fn on_done(&mut self, peer: EndpointId, id: u64, is_accepted: bool) -> Vec<Step> {
        let is_right = |it: &mut SignIn| it.peer == peer && it.id == id && matches!(it.stage, Stage::Given(_));
        match self.current.take_if(is_right) {
            Some(_) => vec![Step::Tell(Event::SignInDone { id: SignInId(id), with: DeviceId(peer), is_accepted })],
            None => Vec::new(),
        }
    }

    // The person here stopped it, or it didn't work. The app knows that already.
    pub fn stop(&mut self, id: SignInId, problem: SignInProblem) -> Vec<Step> {
        let Some(it) = self.current.take_if(|it| it.id == id.0) else { return Vec::new() };
        let is_refused = problem == SignInProblem::Declined;
        self.strike(&it, is_refused);
        vec![Step::Send(it.peer, Message::SignInEnd { request: it.id, problem })]
    }

    pub fn on_end(&mut self, peer: EndpointId, id: u64, problem: SignInProblem) -> Vec<Step> {
        let Some(it) = self.current.take_if(|it| it.peer == peer && it.id == id) else { return Vec::new() };
        self.strike(&it, false);
        vec![ended(it.id, peer, problem)]
    }

    fn end(&mut self, problem: SignInProblem) -> Vec<Step> {
        let Some(it) = self.current.take() else { return Vec::new() };
        self.strike(&it, false);
        vec![Step::Send(it.peer, Message::SignInEnd { request: it.id, problem }), ended(it.id, it.peer, problem)]
    }

    // Only for questions that somebody here had to answer, or that broke off before.
    fn strike(&mut self, it: &SignIn, is_refused: bool) {
        let is_question = matches!(it.stage, Stage::Revealing { .. } | Stage::Comparing { .. });
        if it.side != Side::Helper || !is_question {
            return;
        }
        let strikes = self.strikes.entry(it.peer).or_default();
        strikes.count = (strikes.count + 1).max(if is_refused { REFUSED } else { 0 }).min(WAITS.len() - 1);
        strikes.until = Some(Instant::now() + WAITS[strikes.count]);
    }

    pub fn on_time(&mut self, now: Instant) -> Vec<Step> {
        if self.current.as_ref().is_some_and(|it| it.deadline <= now) {
            self.end(SignInProblem::TimedOut)
        } else {
            Vec::new()
        }
    }

    // While somebody signs in on the computer, a phone may sleep or show another app, and comes back.
    pub fn on_lost(&mut self, peer: EndpointId) -> Vec<Step> {
        let is_over = |it: &mut SignIn| {
            it.peer == peer
                && matches!(it.stage, Stage::Asking { .. } | Stage::Revealing { .. } | Stage::Comparing { .. })
        };
        let Some(it) = self.current.take_if(is_over) else { return Vec::new() };
        self.strike(&it, false);
        vec![ended(it.id, peer, SignInProblem::NotConnected)]
    }

    pub fn on_connected(&mut self, peer: EndpointId) -> Vec<Step> {
        let Some(it) = self.current.as_ref().filter(|it| it.peer == peer) else { return Vec::new() };
        match &it.stage {
            Stage::Given(cookies) => {
                vec![Step::Send(peer, Message::SignInGive { request: it.id, cookies: cookies.clone() })]
            }
            // If the other side has stopped meanwhile, it says so.
            Stage::SigningIn => vec![Step::Send(peer, Message::SignInAgree { request: it.id })],
            _ => Vec::new(),
        }
    }

    // The device isn't paired any more.
    pub fn forget(&mut self, peer: EndpointId) -> Vec<Step> {
        self.strikes.remove(&peer);
        self.arrived.take_if(|(from, ..)| *from == peer);
        match self.current.take_if(|it| it.peer == peer) {
            Some(it) => vec![ended(it.id, peer, SignInProblem::NotConnected)],
            None => Vec::new(),
        }
    }
}

pub fn ended(id: u64, with: EndpointId, problem: SignInProblem) -> Step {
    Step::Tell(Event::SignInEnded { id: SignInId(id), with: DeviceId(with), problem })
}

fn over(peer: EndpointId, id: u64) -> Vec<Step> {
    vec![Step::Send(peer, Message::SignInEnd { request: id, problem: SignInProblem::Declined })]
}

fn commit(random: &[u8; 32]) -> [u8; 32] {
    derive_key("ferristube link 1 sign-in commitment", random)
}

// The connection proves who is on each end. So whoever sits between two devices and talks to both gets two numbers.
fn number(helper: EndpointId, asker: EndpointId, id: u64, shown: &[u8; 32], revealed: &[u8; 32]) -> u32 {
    let parts = [helper.as_bytes().as_slice(), asker.as_bytes(), &id.to_be_bytes(), shown, revealed].concat();
    let hash = derive_key("ferristube link 1 sign-in number", &parts);
    let (start, _) = hash.split_first_chunk().expect("a hash has 32 bytes");
    u32::try_from(u64::from_be_bytes(*start) % NUMBERS).expect("it has six digits")
}
