use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::{oneshot, watch};
use tokio::task::spawn_blocking;

use crate::code::PairingCode;
use crate::command::Command;
use crate::device::{Device, DeviceId};
use crate::engine::{Engine, Local, Request};
use crate::handover::{HandoverId, HandoverProblem};
use crate::message::Abilities;
use crate::nearby::Nearby;
use crate::neighbourhood::Neighbourhood;
use crate::network::Route;
use crate::pairing::PairingProblem;
use crate::places::Places;
use crate::playback::{LOUDEST, MAX_QUEUE, Playback, Queue, SPEEDS};
use crate::sign_in::{Cookies, SignInId, SignInProblem};
use crate::store::{Store, forget, load_devices};

const MAX_WAITING: usize = 256;

pub struct Settings {
    // How the others see this device.
    pub name: String,
    pub abilities: Abilities,
    // Addresses of the relays, the same on all devices. Without any, devices only meet on the same network.
    pub relays: Vec<String>,
    // The address of the one network to stay on. None is all of them.
    pub only_on: Option<Ipv4Addr>,
    pub neighbourhood: Arc<dyn Neighbourhood>,
    // It begins as after `Link::set_resting`.
    pub is_resting: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    // All paired devices, whenever something about one changes.
    Devices(Arc<[Device]>),
    // To show, until it has lasted that long.
    Code { code: PairingCode, lasts: Duration },
    CodeExpired,
    // The others whose pairing window is open, and what they see this device as. `is_searching` is false if this
    // network doesn't allow it.
    Nearby { name: Arc<str>, devices: Arc<[Nearby]>, is_searching: bool },
    // Another device has used the code, and `answer_pairing` says whether it may.
    ConfirmPairing { name: Arc<str> },
    // The same on the other device, which only has to wait.
    AwaitPairing { name: Arc<str> },
    // Both screens show the number, and `answer_pairing` says whether it's the same. It has six digits, with zeros
    // in front. The names are the random ones.
    ComparePairing { name: Arc<str>, number: u32 },
    // This and a failure also end what `open_pairing` began.
    Paired { id: DeviceId, name: Arc<str> },
    PairingFailed(PairingProblem),
    // The other device ended the pairing.
    RemovedBy { id: DeviceId, name: Arc<str> },
    // A change to the paired devices is lost when the app is closed. After a removal the person has to know.
    NotSaved,
    Command { from: DeviceId, command: Command },
    // This device is about to go on with that. The app gets it ready without a sound and calls `ready`, and only then the
    // other device stops. After some seconds it stops in any case. `GoOn` follows, or `HandoverFailed`.
    Prepare { handover: HandoverId, from: DeviceId, playback: Playback },
    // Another device takes over: stop, end the report of this view, then call `stopped`.
    Stop { handover: HandoverId, to: DeviceId },
    HandedOver { to: DeviceId },
    // The other device has stopped: play this from its `position_now`, unless it was paused.
    GoOn { from: DeviceId, playback: Playback, queue: Queue },
    // After `Stop`, playing may only go on by itself if `may_resume` is true. Otherwise the other device may be
    // playing already.
    HandoverFailed { with: DeviceId, problem: HandoverProblem, may_resume: bool },
    // Another device wants somebody to sign in for it here. `answer_sign_in` says whether that's right, which it only
    // is if the other screen shows the same number. It has six digits, with zeros in front.
    SignInAsked { id: SignInId, from: DeviceId, number: u32 },
    // The same on the device that asked.
    CompareSignIn { id: SignInId, with: DeviceId, number: u32 },
    // Both said yes. The device that was asked has to call `give_sign_in` or `stop_sign_in` now, and the other one waits.
    SignInAgreed { id: SignInId, with: DeviceId },
    // `finish_sign_in` says whether YouTube takes them.
    SignInArrived { id: SignInId, from: DeviceId, cookies: Cookies },
    // The other device has it, and this one has nothing of it any more.
    SignInDone { id: SignInId, with: DeviceId, is_accepted: bool },
    SignInEnded { id: SignInId, with: DeviceId, problem: SignInProblem },
}

// The link to the user's other devices. It listens and sends only while a device is paired or being paired.
pub struct Link {
    local: watch::Sender<Local>,
    requests: Sender<Request>,
}

impl Link {
    // Has to run on tokio. Fails if the list of paired devices can't be read, which `reset` solves.
    pub async fn start(store: Arc<dyn Store>, settings: Settings) -> Result<(Self, Receiver<Event>)> {
        let relays = settings.relays.iter().map(|relay| relay.parse()).collect::<Result<_, _>>();
        let route = Route { relays: relays.context("not the address of a relay")?, only_on: settings.only_on };
        let from = store.clone();
        let (saved, places) =
            spawn_blocking(move || anyhow::Ok((load_devices(&*from)?, Places::load(&*from)))).await??;
        let (local, local_receiver) = watch::channel(Local::default());
        let (requests, request_receiver) = channel(MAX_WAITING);
        let (events, event_receiver) = channel(MAX_WAITING);
        let engine = Engine::new(
            store,
            saved,
            places,
            settings.name,
            settings.abilities,
            route,
            settings.neighbourhood,
            settings.is_resting,
            local_receiver,
            request_receiver,
            events,
        );
        tokio::spawn(engine.run());
        Ok((Self { local, requests }, event_receiver))
    }

    // Forgets all devices and gives this one a new identity. The link must not be running.
    pub fn reset(store: &dyn Store) -> Result<()> {
        forget(store)
    }

    // To call whenever something about it changes, but not just because time passes.
    pub fn set_playback(&self, playback: Option<Playback>) {
        let playback = playback.map(|it| Playback {
            speed: it.speed.clamp(*SPEEDS.start(), *SPEEDS.end()),
            volume: it.volume.min(LOUDEST),
            ..it
        });
        self.local.send_modify(|local| local.playback = playback);
    }

    pub fn set_queue(&self, mut queue: Queue) {
        queue.videos.truncate(MAX_QUEUE);
        queue.current = queue.current.filter(|&current| current < queue.videos.len());
        queue.next = queue.next.min(queue.videos.len());
        self.local.send_modify(|local| local.queue = Arc::new(queue));
    }

    // Shows a new code, and looks for others nearby that do the same. While it does already, it only makes a new code.
    pub fn open_pairing(&self) {
        self.request(Request::OpenPairing);
    }

    pub fn enter_code(&self, code: PairingCode) {
        self.request(Request::EnterCode(code));
    }

    // One from `Event::Nearby`.
    pub fn pair_with(&self, nearby: DeviceId) {
        self.request(Request::PairWith(nearby.0));
    }

    pub fn answer_pairing(&self, is_same_number: bool) {
        self.request(Request::AnswerPairing(is_same_number));
    }

    // To call when the person closes the window, whatever it shows.
    pub fn stop_pairing(&self) {
        self.request(Request::StopPairing);
    }

    pub fn remove(&self, device: DeviceId) {
        self.request(Request::Remove(device.0));
    }

    pub fn rename(&self, name: String) {
        self.request(Request::Rename(name));
    }

    // Does nothing while the device is away.
    pub fn command(&self, device: DeviceId, command: Command) {
        self.request(Request::Command(device.0, command));
    }

    // Goes on here with what the other device has open.
    pub fn take_over(&self, device: DeviceId) {
        self.request(Request::Take(device.0));
    }

    // Goes on there with what this device has open.
    pub fn hand_over(&self, device: DeviceId) {
        self.request(Request::Offer(device.0));
    }

    // The answer to `Event::Prepare`.
    pub fn ready(&self, handover: HandoverId) {
        self.request(Request::Ready(handover));
    }

    // Also an answer to it. The video stays where it is, and no event follows.
    pub fn give_up(&self, handover: HandoverId) {
        self.request(Request::GiveUp(handover));
    }

    // The answer to `Event::Stop`: where it stopped, or None if nothing was open any more.
    pub fn stopped(&self, handover: HandoverId, playback: Option<Playback>) {
        self.request(Request::Stopped(handover, playback));
    }

    // For a session of its own, which the other device makes. Whatever happens comes as an event.
    pub fn ask_to_sign_in(&self, device: DeviceId) {
        self.request(Request::AskToSignIn(device.0));
    }

    pub fn answer_sign_in(&self, id: SignInId, is_same_number: bool) {
        self.request(Request::AnswerSignIn(id, is_same_number));
    }

    pub fn give_sign_in(&self, id: SignInId, cookies: Cookies) {
        self.request(Request::GiveSignIn(id, cookies));
    }

    pub fn finish_sign_in(&self, id: SignInId, is_accepted: bool) {
        self.request(Request::FinishSignIn(id, is_accepted));
    }

    // On either side, at any time. No event follows.
    pub fn stop_sign_in(&self, id: SignInId, problem: SignInProblem) {
        self.request(Request::StopSignIn(id, problem));
    }

    // To call after sleep or when the network changed, on systems where only the app hears of it.
    pub fn wake(&self) {
        self.request(Request::Wake);
    }

    // While it rests, nothing is open and nothing is sent, and all other devices count as away. Looking for a new one ends
    // too, but not a pairing that both sides have begun.
    pub fn set_resting(&self, is_resting: bool) {
        self.request(Request::Rest(is_resting));
    }

    // Nobody looks at the app. Connections stay, but a device that is missing is only looked for a short while, and then
    // called ever more rarely.
    pub fn set_unseen(&self, is_unseen: bool) {
        self.request(Request::Unseen(is_unseen));
    }

    // For some minutes, it also looks for the devices that have been away for long. To call when the person looks at the
    // list of them.
    pub fn look_for_all(&self) {
        self.request(Request::LookForAll);
    }

    // Tells the others. Just dropping the link does too, but nobody can wait for it.
    pub async fn close(self) {
        let (closed, is_closed) = oneshot::channel();
        if self.requests.send(Request::Close(closed)).await.is_ok() {
            let _ = is_closed.await;
        }
    }

    fn request(&self, request: Request) {
        if self.requests.try_send(request).is_err() {
            log::warn!("the device link doesn't answer");
        }
    }
}
