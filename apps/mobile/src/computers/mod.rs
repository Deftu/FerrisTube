mod page;
mod words;

use std::net::Ipv4Addr;
use std::sync::Arc;

use anyhow::Result;
use ferristube_backend::Backend;
use ferristube_backend::accounts::Accounts;
use ferristube_link::{
    Abilities, Cookies, Device, DeviceId, Event, Hear, Link, Neighbourhood, Notice, PairingCode,
    Settings as LinkSettings, SignInId, SignInProblem, Status, Store, SystemStore,
};
use ferristube_phone_sys::device_name;
use gpui::{App, Context, Entity, Global, SharedString, Task};
use tokio::sync::mpsc::Receiver;

pub use self::page::{ComputersPage, bind_keys};
use self::words::{explain_pairing, explain_sign_in, spaced};

// What the link stands on.
#[derive(Clone)]
pub struct Setup {
    pub store: Arc<dyn Store>,
    pub only_on: Option<Ipv4Addr>,
}

impl Global for Setup {}

impl Default for Setup {
    fn default() -> Self {
        Self { store: Arc::new(SystemStore), only_on: None }
    }
}

// Android only lets apps hear others on the network with a permission of its own. A code has the address in it, and
// after that each side knows where the other one was.
struct Alone;

impl Neighbourhood for Alone {
    fn join(&self, _: Notice, _: Hear) -> Result<Box<dyn Send + Sync>> {
        Ok(Box::new(()))
    }
}

// Adding a computer.
#[derive(Clone, Default, PartialEq)]
pub enum Pairing {
    #[default]
    None,
    Calling,
    // Somebody has to say yes over there.
    Await(SharedString),
    Failed(SharedString),
}

// A computer signs in for this phone.
#[derive(Clone, Default, PartialEq)]
pub enum Help {
    #[default]
    None,
    Asking,
    // The same number is on the computer, if it's the right one.
    Compare(SharedString),
    Await(SharedString),
    // Somebody signs in over there.
    Waiting,
    // It's here, and YouTube is asked about it.
    Checking,
    Ended(SharedString),
}

// The phone's link to the person's computers. Nothing listens until one is paired.
pub struct Computers {
    backend: Backend,
    accounts: Entity<Accounts>,
    setup: Setup,
    link: Option<Link>,
    // The list of paired computers can't be read.
    pub is_damaged: bool,
    all: Arc<[Device]>,
    pub pairing: Pairing,
    pub help: Help,
    // Whom the sign-in is asked of.
    helper: Option<DeviceId>,
    id: Option<SignInId>,
    // The screen stays on, or the phone would leave the network before the sign-in arrives.
    awake: Option<Task<()>>,
    run: Task<()>,
}

impl Computers {
    pub fn new(accounts: Entity<Accounts>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            accounts,
            setup: cx.default_global::<Setup>().clone(),
            link: None,
            is_damaged: false,
            all: Arc::new([]),
            pairing: Pairing::None,
            help: Help::None,
            helper: None,
            id: None,
            awake: None,
            run: Task::ready(()),
        };
        this.connect(cx);
        this
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let settings = LinkSettings {
            name: device_name(),
            // Videos can't be sent here yet, and nobody signs in on a phone for others.
            abilities: Abilities { plays: false, signs_in: false },
            relays: Vec::new(),
            only_on: self.setup.only_on,
            neighbourhood: Arc::new(Alone),
        };
        let store = self.setup.store.clone();
        let link = self.backend.run(async move { Link::start(store, settings).await });
        self.run = cx.spawn(async move |this, cx| {
            let link: Result<(Link, Receiver<Event>)> = link.await;
            let mut events = match link {
                Ok((link, events)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.link = Some(link);
                        cx.notify();
                    });
                    events
                }
                Err(error) => {
                    log::error!("the paired computers didn't load: {error:#}");
                    let _ = this.update(cx, |this, cx| {
                        this.is_damaged = true;
                        cx.notify();
                    });
                    return;
                }
            };
            while let Some(event) = events.recv().await {
                if this.update(cx, |this, cx| this.on_event(event, cx)).is_err() {
                    break;
                }
            }
        });
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let is_ours = |id: &SignInId| self.id == Some(*id);
        match event {
            Event::Devices(all) => self.all = all,
            Event::AwaitPairing { name } if self.pairing != Pairing::None => {
                self.pairing = Pairing::Await(name.to_string().into());
            }
            Event::Paired { .. } => self.pairing = Pairing::None,
            Event::PairingFailed(problem) if self.pairing != Pairing::None => {
                self.pairing = Pairing::Failed(explain_pairing(problem).into());
            }
            Event::CompareSignIn { id, with, number } if self.help == Help::Asking && self.helper == Some(with) => {
                self.id = Some(id);
                self.help = Help::Compare(spaced(number));
            }
            Event::SignInAgreed { id, .. } if is_ours(&id) => self.help = Help::Waiting,
            Event::SignInArrived { id, cookies, .. } if is_ours(&id) => self.take(id, cookies, cx),
            Event::SignInEnded { id, with, problem } => {
                let is_asked = self.id.is_none() && self.help == Help::Asking && self.helper == Some(with);
                if is_ours(&id) || is_asked {
                    self.end(explain_sign_in(problem, &self.helper_name()));
                }
            }
            _ => {}
        }
        cx.notify();
    }

    // From here on it's this phone's own session, like one from Google's page.
    fn take(&mut self, id: SignInId, cookies: Cookies, cx: &mut Context<Self>) {
        self.help = Help::Checking;
        let this = cx.weak_entity();
        let then = move |is_accepted: bool, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if this.id != Some(id) {
                    return;
                }
                if let Some(link) = &this.link {
                    link.finish_sign_in(id, is_accepted);
                }
                this.end("YouTube said no. Try again.".into());
                if is_accepted {
                    this.help = Help::None;
                }
                cx.notify();
            });
        };
        self.accounts.update(cx, |accounts, cx| accounts.accept(cookies.into_header(), then, cx));
    }

    fn end(&mut self, text: SharedString) {
        self.help = Help::Ended(text);
        self.id = None;
        self.awake = None;
    }

    pub fn all(&self) -> &[Device] {
        &self.all
    }

    pub fn helper_name(&self) -> SharedString {
        let helper = self.all.iter().find(|device| Some(device.id) == self.helper);
        helper.map_or_else(|| "The computer".into(), |device| device.name.to_string().into())
    }

    // Returns false for what can't be a code.
    pub fn enter_code(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let (Some(link), Some(code)) = (&self.link, PairingCode::parse(text)) else { return false };
        link.enter_code(code);
        self.pairing = Pairing::Calling;
        cx.notify();
        true
    }

    pub fn stop_pairing(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.link.as_ref().filter(|_| self.pairing != Pairing::None) {
            link.stop_pairing();
        }
        self.pairing = Pairing::None;
        cx.notify();
    }

    pub fn remove(&mut self, device: DeviceId) {
        if let Some(link) = &self.link {
            link.remove(device);
        }
    }

    pub fn ask(&mut self, device: DeviceId, cx: &mut Context<Self>) {
        let Some(link) = &self.link else { return };
        if self.id.is_some() || self.help == Help::Asking {
            return;
        }
        link.ask_to_sign_in(device);
        self.helper = Some(device);
        self.help = Help::Asking;
        let guard = cx.prevent_idle_sleep("A computer signs in for this phone");
        self.awake = Some(cx.spawn(async move |_, _| {
            // Held until this task is dropped.
            let _guard = guard.await;
            std::future::pending::<()>().await;
        }));
        cx.notify();
    }

    pub fn agree(&mut self, cx: &mut Context<Self>) {
        if let (Help::Compare(number), Some(id), Some(link)) = (&self.help, self.id, &self.link) {
            link.answer_sign_in(id, true);
            self.help = Help::Await(number.clone());
            cx.notify();
        }
    }

    // The person leaves it, at whatever point it is.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let (Some(id), Some(link)) = (self.id.take(), &self.link) {
            link.stop_sign_in(id, SignInProblem::Declined);
        }
        self.help = Help::None;
        self.helper = None;
        self.awake = None;
        cx.notify();
    }

    // The app is on the screen again, perhaps in another network.
    pub fn wake(&self) {
        if let Some(link) = self.link.as_ref().filter(|_| !self.all.is_empty()) {
            link.wake();
        }
    }

    // For a list that can't be read any more.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        let store = self.setup.store.clone();
        let reset = self.backend.run_blocking(move || Link::reset(&*store));
        self.run = cx.spawn(async move |this, cx| {
            let reset = reset.await;
            let _ = this.update(cx, |this, cx| match reset {
                Ok(()) => {
                    this.is_damaged = false;
                    // Its task takes the place of this one, which is over.
                    this.connect(cx);
                    cx.notify();
                }
                Err(error) => log::error!("the paired computers weren't reset: {error:#}"),
            });
        });
    }
}

pub fn is_connected(device: &Device) -> bool {
    device.status == Status::Connected
}
