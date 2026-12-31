mod page;
mod permission;
mod play_sheet;
mod presence;
mod remote;
mod tvs;
mod words;

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use ferristube_backend::Backend;
use ferristube_backend::accounts::Accounts;
use ferristube_backend::devices::{Ahead, Choice, JustTold, Titles, start_link};
pub use ferristube_backend::devices::{Setup, is_connected};
use ferristube_cast::TvId;
use ferristube_link::{
    Abilities, Cookies, Device, DeviceId, Event, Hear, Link, Mdns, Nearby, Neighbourhood, Notice, PairingCode,
    SignInId, SignInProblem, SystemStore,
};
use ferristube_phone_sys::{Hearing, device_name};
use gpui::{App, Context, Entity, SharedString, Subscription, Task};

pub use self::page::{ComputersPage, bind_keys};
use self::permission::Permission;
pub use self::permission::{NEEDS_NETWORK, settings_entry};
pub use self::play_sheet::{PlaySheet, show_tvs};
use self::presence::Presence;
use self::remote::Moving;
pub use self::remote::{ComputerEvent, Elsewhere, Way};
use self::tvs::Tvs;
pub use self::tvs::{IdleTv, Linking, TvFinders};
use self::words::{explain_pairing, explain_sign_in, spaced};
use crate::video::Video;

// Where a video can play instead of on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Computer(DeviceId),
    Tv(TvId),
}

// The phone's Wi-Fi passes over what is meant for all devices, unless somebody listens.
struct AroundPhone;

impl Neighbourhood for AroundPhone {
    fn join(&self, notice: Option<Notice>, hear: Hear) -> Result<Box<dyn Send + Sync>> {
        let hearing = Hearing::start();
        Ok(Box::new((Mdns.join(notice, hear)?, hearing)))
    }
}

pub fn usual_setup() -> Setup {
    Setup { store: Arc::new(SystemStore), neighbourhood: Arc::new(AroundPhone), only_on: None }
}

// Adding a computer.
#[derive(Clone, Default, PartialEq)]
pub enum Pairing {
    #[default]
    None,
    Calling,
    // The same number is on the computer that was picked from those nearby, if it's the right one.
    Compare {
        name: SharedString,
        number: SharedString,
    },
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

// The phone's link to the person's computers and TVs. Nothing listens until one is paired.
pub struct Computers {
    backend: Backend,
    accounts: Entity<Accounts>,
    setup: Setup,
    link: Option<Link>,
    // The list of paired computers can't be read.
    pub is_damaged: bool,
    all: Arc<[Device]>,
    pub pairing: Pairing,
    // Those that wait to be paired on this network, while the person looks for one.
    nearby: Arc<[Nearby]>,
    looks_around: bool,
    // The one that was picked, and that one once it's paired. It says for another moment that it's nearby.
    picked: Option<DeviceId>,
    paired: Option<DeviceId>,
    pub help: Help,
    // Whom the sign-in is asked of.
    helper: Option<DeviceId>,
    id: Option<SignInId>,
    // The screen stays on, or the phone would leave the network before the sign-in arrives.
    awake: Option<Task<()>>,
    presence: Presence,
    permission: Permission,
    choice: Choice,
    titles: Titles<Rc<Video>>,
    just_told: JustTold<Target>,
    moving: Option<Moving>,
    ahead: Option<(Entity<Ahead>, Subscription)>,
    pub tvs: Tvs,
    run: Task<()>,
}

impl Computers {
    pub fn new(accounts: Entity<Accounts>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            accounts,
            setup: cx.try_global::<Setup>().cloned().unwrap_or_else(usual_setup),
            link: None,
            is_damaged: false,
            all: Arc::new([]),
            pairing: Pairing::None,
            nearby: Arc::new([]),
            looks_around: false,
            picked: None,
            paired: None,
            help: Help::None,
            helper: None,
            id: None,
            awake: None,
            presence: Presence::new(cx),
            permission: Permission::new(cx),
            choice: Choice::default(),
            titles: Titles::default(),
            just_told: JustTold::default(),
            moving: None,
            ahead: None,
            tvs: Tvs::default(),
            run: Task::ready(()),
        };
        this.connect(cx);
        this.connect_tvs(cx);
        this
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        // It comes into the networks of strangers, so it never says that it's there. Nobody signs in here for others, and
        // the volume belongs to the phone's own buttons.
        let abilities = Abilities { plays: true, signs_in: false, answers: false, has_volume: false };
        let on_start = |this: &mut Self, link: Option<Link>, cx: &mut Context<Self>| {
            this.is_damaged = link.is_none();
            this.link = link;
            this.settle_presence();
            cx.notify();
        };
        self.run = start_link(&self.backend, &self.setup, device_name(), abilities, on_start, Self::on_event, cx);
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let is_ours = |id: &SignInId| self.id == Some(*id);
        match event {
            Event::Devices(all) => {
                self.all = all;
                self.follow_devices(cx);
            }
            Event::Nearby { devices, .. } => {
                self.nearby = devices.iter().filter(|nearby| Some(nearby.id) != self.paired).cloned().collect();
            }
            Event::ComparePairing { name, number } if self.pairing != Pairing::None => {
                self.pairing = Pairing::Compare { name: name.to_string().into(), number: spaced(number) };
            }
            Event::AwaitPairing { name } if self.pairing != Pairing::None => {
                self.pairing = Pairing::Await(name.to_string().into());
            }
            Event::Paired { .. } => {
                self.pairing = Pairing::None;
                self.paired = self.picked.take();
                self.end_looking();
            }
            Event::PairingFailed(problem) if self.pairing != Pairing::None => {
                self.pairing = Pairing::Failed(explain_pairing(problem).into());
                self.end_looking();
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
            event => self.on_playing_event(event, cx),
        }
        self.settle_presence();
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
}

impl Computers {
    // Computers whose window for it is open appear in `nearby` from now on, until `stop_pairing`.
    pub fn look_around(&mut self) {
        self.looks_around = true;
        self.settle_presence();
    }

    // The person looks at the list of them.
    pub fn look_for_all(&self) {
        if let Some(link) = &self.link {
            link.look_for_all();
        }
    }

    pub fn nearby(&self) -> &[Nearby] {
        &self.nearby
    }

    pub fn pair_with(&mut self, nearby: DeviceId, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.pair_with(nearby);
            self.picked = Some(nearby);
            self.pairing = Pairing::Calling;
            cx.notify();
        }
    }
}

impl Computers {
    // Whether the computer shows the same number.
    pub fn answer_pairing(&mut self, is_same_number: bool, cx: &mut Context<Self>) {
        let (Pairing::Compare { name, .. }, Some(link)) = (&self.pairing, &self.link) else { return };
        link.answer_pairing(is_same_number);
        self.pairing = if is_same_number { Pairing::Await(name.clone()) } else { Pairing::None };
        cx.notify();
    }

    pub fn stop_pairing(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.stop_pairing();
        }
        self.pairing = Pairing::None;
        self.looks_around = false;
        self.end_looking();
        self.settle_presence();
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
        self.settle_presence();
        cx.notify();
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
