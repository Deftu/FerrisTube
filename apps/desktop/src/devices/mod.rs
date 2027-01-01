mod bar;
mod help;
mod help_window;
mod pairing;
mod qr;
mod remote;
mod tv_window;
mod tvs;
mod window;

use std::rc::Rc;
use std::sync::Arc;

pub use ferristube_backend::devices::Setup;
use ferristube_backend::devices::{
    Ahead, AheadEvent, Choice, JustTold, Prepared, Titles, can_play, is_connected, last_seen, start_link,
};
use ferristube_cast::{Command as TvCommand, Start, TvId};
use ferristube_link::{
    Abilities, Command, Device, DeviceId, Event, HandoverId, HandoverProblem, Link, Mdns, Playback, Queue, Status,
    SystemStore, Video,
};
use ferristube_streamer::Cover;
use gethostname::gethostname;
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, ImageSource, SharedString, Subscription, Task};
use log::Level;

pub use self::bar::DeviceBar;
use self::help::Help;
pub use self::help::profile_for_others;
pub use self::help_window::HelpWindow;
pub use self::pairing::Stage;
pub use self::tv_window::TvWindow;
use self::tvs::Tvs;
pub use self::tvs::{Again, Elsewhere, Target, TvSearch};
pub use self::window::PairingWindow;
use crate::backend::{Backend, unless_offline};
use crate::cards::VideoCard;
use crate::queue::Facts;
use crate::settings::Settings;
use crate::streamer::{covers, is_title_covered, without_handles};

const NO_NAME: &str = "The other device";
const HIDDEN_NAME: &str = "the other device";

struct Shared(Entity<Devices>);

impl Global for Shared {}

pub fn usual_setup() -> Setup {
    Setup { store: Arc::new(SystemStore), neighbourhood: Arc::new(Mdns), only_on: None }
}

pub enum DeviceEvent {
    Notice(SharedString),
    // Someone wants to pair a device, wherever that button is.
    Pair,
    // Another device wants to be signed in from here.
    Help,
    Command(Command),
    // It plays on another device, and is about to go on here.
    Prepare { handover: HandoverId, playback: Playback },
    Stop(HandoverId),
    // Without a queue, the one here stays.
    GoOn { playback: Playback, queue: Option<Queue> },
    // The other device has it now, or it's still here.
    Settled { may_resume: bool },
    // To link a TV, or to rename one.
    Link(Option<TvId>),
    // Someone wants to go on there with what is open here.
    Cast(TvId),
    // The TV is waiting for the video.
    TvReady,
    // The first unlisted video is about to go to a TV. `Devices::send_unlisted` is the answer to a yes.
    Unlisted(Again),
}

// A line in a list of devices.
pub struct Row {
    pub id: Target,
    pub name: SharedString,
    pub state: SharedString,
    pub is_connected: bool,
    pub can_play: bool,
}

// The app's one link to the person's other devices and TVs. Nothing listens until a device is paired.
pub struct Devices {
    backend: Backend,
    setup: Setup,
    link: Option<Link>,
    start: Task<()>,
    // The list of paired devices can't be read.
    is_damaged: bool,
    all: Arc<[Device]>,
    stage: Stage,
    help: Help,
    choice: Choice,
    titles: Titles<Rc<Facts>>,
    ahead: Option<(Entity<Ahead>, Subscription)>,
    tvs: Tvs,
    // The person last did something with what plays there, and nothing has played here since.
    has_keys: bool,
    just_told: JustTold<Target>,
}

impl EventEmitter<DeviceEvent> for Devices {}

impl Devices {
    pub fn start(setup: Setup, cx: &mut App) {
        let devices = cx.new(|cx| {
            let mut this = Self {
                backend: cx.global::<Backend>().clone(),
                setup,
                link: None,
                start: Task::ready(()),
                is_damaged: false,
                all: Arc::new([]),
                stage: Stage::Closed,
                help: Help::default(),
                choice: Choice::default(),
                titles: Titles::default(),
                ahead: None,
                tvs: Tvs::default(),
                has_keys: false,
                just_told: JustTold::default(),
            };
            this.connect(cx);
            this
        });
        cx.set_global(Shared(devices));
        cx.on_app_quit(|cx| {
            let (link, cast, backend) =
                Self::of(cx).update(cx, |this, _| (this.link.take(), this.take_cast(), this.backend.clone()));
            if let Some(cast) = cast {
                backend.finish(async move {
                    cast.close().await;
                    Ok(())
                });
            }
            if let Some(link) = link {
                backend.finish(async move {
                    link.close().await;
                    Ok(())
                });
            }
            async {}
        })
        .detach();
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let abilities = Abilities { signs_in: true, ..Abilities::default() };
        let on_start = |this: &mut Self, link: Option<Link>, cx: &mut Context<Self>| {
            this.is_damaged = link.is_none();
            this.link = link;
            if this.is_damaged {
                cx.notify();
            }
        };
        let name = Self::own_name(cx).to_string();
        self.start = start_link(&self.backend, &self.setup, name, abilities, on_start, Self::on_event, cx);
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Devices(all) => {
                self.all = all;
                self.follow_ahead(cx);
                self.look_up_titles(cx);
            }
            Event::RemovedBy { name, .. } => {
                let name = shown_name(&name, cx);
                cx.emit(DeviceEvent::Notice(format!("The pairing with {name} was ended there.").into()));
            }
            Event::NotSaved => cx.emit(DeviceEvent::Notice(
                "The list of your devices wasn't saved, so this change is gone after a restart.".into(),
            )),
            Event::Command { command, .. } => cx.emit(DeviceEvent::Command(command)),
            Event::Prepare { handover, playback, .. } => cx.emit(DeviceEvent::Prepare { handover, playback }),
            Event::Stop { handover, .. } => cx.emit(DeviceEvent::Stop(handover)),
            Event::HandedOver { to } => {
                self.choose(Some(to));
                cx.emit(DeviceEvent::Settled { may_resume: false });
            }
            Event::GoOn { playback, queue, .. } => {
                self.choose(None);
                cx.emit(DeviceEvent::GoOn { playback, queue: Some(queue) });
            }
            Event::HandoverFailed { with, problem, may_resume } => {
                self.ahead = None;
                let name = self.name_of(Target::Device(with), cx);
                let text = match problem {
                    _ if !may_resume => "Couldn't move the video. It's paused here.".into(),
                    HandoverProblem::NotConnected => format!("{name} isn't connected right now."),
                    HandoverProblem::Refused => format!("{name} can't do that right now. Try again."),
                    HandoverProblem::TimedOut => format!("{name} didn't answer. Try again."),
                };
                cx.emit(DeviceEvent::Notice(text.into()));
                cx.emit(DeviceEvent::Settled { may_resume });
            }
            Event::SignInAsked { .. }
            | Event::CompareSignIn { .. }
            | Event::SignInAgreed { .. }
            | Event::SignInArrived { .. }
            | Event::SignInDone { .. }
            | Event::SignInEnded { .. } => self.on_help_event(event, cx),
            event => self.on_pairing_event(event),
        }
        cx.notify();
    }

    pub fn is_damaged(&self) -> bool {
        self.is_damaged
    }

    // To play videos on.
    pub fn has_any(&self) -> bool {
        self.all.iter().any(can_play)
    }

    pub fn name_of(&self, id: Target, cx: &App) -> SharedString {
        let id = match id {
            Target::Device(id) => id,
            Target::Tv(id) => return self.tv_name(id, cx),
        };
        let Some(place) = self.all.iter().position(|device| device.id == id) else { return NO_NAME.into() };
        match covers(Cover::Account, cx) {
            false => self.all[place].name.to_string().into(),
            true => format!("Device {}", place + 1).into(),
        }
    }

    pub fn rows(&self, cx: &App) -> Vec<Row> {
        let row = |device: &Device| Row {
            id: Target::Device(device.id),
            name: self.name_of(Target::Device(device.id), cx),
            state: self.state(device, cx),
            is_connected: is_connected(device),
            can_play: can_play(device),
        };
        self.all.iter().map(row).collect()
    }

    fn state(&self, device: &Device, cx: &App) -> SharedString {
        match (device.status, &device.playback) {
            (Status::Away | Status::Ignored, _) => match last_seen(device) {
                Some(ago) => format!("Last seen {ago}").into(),
                None => "Away".into(),
            },
            (Status::OtherVersion, _) => "Update FerrisTube on both devices first.".into(),
            (Status::Connected, playback) => self.playback_state(playback.as_ref(), cx),
        }
    }

    fn playback_state(&self, playback: Option<&Playback>, cx: &App) -> SharedString {
        let Some(playback) = playback.filter(|playback| playback.phase.is_active()) else { return "Connected".into() };
        match self.shown(playback, cx) {
            Some((title, _)) => format!("Playing {title}").into(),
            None => "Playing a video".into(),
        }
    }

    // Where a video can be sent from its menu.
    pub fn connected(&self, cx: &App) -> Vec<(Target, SharedString)> {
        let rows = self.rows(cx).into_iter().chain(self.tv_rows(cx)).filter(|row| row.is_connected && row.can_play);
        rows.map(|row| (row.id, row.name)).collect()
    }

    // The one that the person sees and controls from here.
    pub fn chosen_target(&self) -> Option<Target> {
        self.tv().map(Target::Tv).or_else(|| self.chosen().map(|device| Target::Device(device.id)))
    }

    // While its video is on this computer's bar.
    pub fn chosen(&self) -> Option<&Device> {
        self.choice.chosen(&self.all)
    }

    fn choose(&mut self, device: Option<DeviceId>) {
        self.has_keys = device.is_some();
        self.choice.choose(device);
    }

    // Where the keys for playing and pausing go instead of to the player here.
    pub fn with_keys(&self) -> Option<Elsewhere> {
        if !self.has_keys {
            return None;
        }
        let there = self.tv_on_bar().or_else(|| self.chosen().and_then(Elsewhere::on))?;
        Some(there).filter(|there| there.playback.is_some() && !there.is_connecting)
    }

    pub fn has_keys(&self) -> bool {
        self.has_keys
    }

    // Something plays here again.
    pub fn give_keys_back(&mut self, cx: &mut Context<Self>) {
        self.has_keys = false;
        cx.notify();
    }

    // Which device the bar is about. One that plays by itself only gets it while nothing is open here.
    pub fn on_bar(&self, has_own_video: bool) -> Option<Elsewhere> {
        if let Some(tv) = self.tv_on_bar() {
            return Some(tv);
        }
        self.choice.shown(&self.all, has_own_video).and_then(Elsewhere::on)
    }

    pub fn dismiss(&mut self, id: Target, cx: &mut Context<Self>) {
        let id = match id {
            Target::Device(id) => id,
            Target::Tv(_) => return self.leave_tv(cx),
        };
        self.choice.dismiss(&self.all, id);
        cx.notify();
    }

    // The title and picture of what a device plays, if they're known here and may be seen.
    pub fn shown(&self, playback: &Playback, cx: &App) -> Option<(SharedString, Option<ImageSource>)> {
        let (title, picture, is_public) = match &playback.download {
            Some(download) => (download.title.as_ref()?.as_str().to_owned().into(), None, false),
            None => {
                let facts = self.titles.get(playback.video.id)?;
                (facts.title.clone(), facts.thumbnail.clone(), facts.is_public)
            }
        };
        (!is_title_covered(is_public, cx)).then(|| (without_handles(&title, cx), picture))
    }

    // The devices only say IDs, so this one asks YouTube what they are. Not for a download, which YouTube shouldn't
    // hear of.
    fn look_up_titles(&mut self, cx: &mut Context<Self>) {
        // On a TV, anyone in the room can have started it, so the account isn't told.
        let on_tv = self.tv_playback().map(|playback| playback.video.id);
        let on_devices: Vec<_> = Titles::<Rc<Facts>>::playing_on(&self.all).collect();
        let playing: Vec<_> = on_devices.iter().copied().chain(on_tv).collect();
        for id in self.titles.missing(&playing) {
            let card = Titles::<Rc<Facts>>::ask(&self.backend, id, !on_devices.contains(&id));
            cx.spawn(async move |this, cx| {
                let card = card.await;
                let _ = this.update(cx, |this, cx| {
                    match card {
                        Ok(card) => this.titles.learn(id, VideoCard::from(card).facts.clone()),
                        Err(error) => log::log!(
                            unless_offline(&error, Level::Warn),
                            "the title of another device's video didn't load: {error:#}"
                        ),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // What another device plays gets ready here. Nothing if it can't be.
    pub fn prepare(&mut self, handover: HandoverId, ahead: Option<Entity<Ahead>>, cx: &mut Context<Self>) {
        self.ahead = ahead.map(|ahead| {
            let ready = cx.subscribe(&ahead, move |this, _, event, cx| match event {
                AheadEvent::Ready => this.say_ready(handover),
                AheadEvent::Refused(why) => this.give_up(handover, why.clone(), cx),
            });
            (ahead, ready)
        });
        if self.ahead.is_none() {
            self.say_ready(handover);
        }
        cx.notify();
    }

    // The other device plays on.
    fn give_up(&mut self, handover: HandoverId, why: SharedString, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.give_up(handover);
        }
        self.ahead = None;
        cx.emit(DeviceEvent::Notice(why));
        cx.notify();
    }

    // The person looks at the list of them.
    pub fn look_for_all(&self) {
        if let Some(link) = &self.link {
            link.look_for_all();
        }
    }

    fn say_ready(&self, handover: HandoverId) {
        if let Some(link) = &self.link {
            link.ready(handover);
        }
    }

    fn follow_ahead(&self, cx: &mut Context<Self>) {
        let Some((ahead, _)) = &self.ahead else { return };
        let playing = self.all.iter().filter_map(|device| device.playback.as_ref());
        for playback in playing {
            ahead.update(cx, |ahead, _| {
                if ahead.is_for(playback) {
                    ahead.follow(playback);
                }
            });
        }
    }

    // The other device has stopped there, so it goes on here.
    pub fn take_prepared(&mut self, playback: &Playback, cx: &mut Context<Self>) -> Option<Prepared> {
        let (ahead, _) = self.ahead.take()?;
        ahead.update(cx, |ahead, _| ahead.take(playback))
    }

    // To call whenever something about the video may have changed. Cheap while there's nobody to tell.
    pub fn tell(&mut self, playback: Option<Playback>, cx: &mut Context<Self>) {
        let Some(link) = &self.link else { return };
        let Some(is_done_with_other) = self.choice.tell(playback.as_ref()) else { return };
        link.set_playback(playback);
        if is_done_with_other {
            self.choose(None);
            cx.notify();
        }
    }

    pub fn tell_queue(&self, queue: Queue) {
        if let Some(link) = &self.link {
            link.set_queue(queue);
        }
    }

    // What this device was last told, while its answer may still be on the way.
    pub fn just_told(&self, target: Target) -> Option<&Command> {
        self.just_told.of(&target)
    }

    pub fn command(&mut self, target: Target, command: Command, cx: &mut Context<Self>) {
        self.just_told.note(target, command.clone());
        let device = match target {
            Target::Device(device) => device,
            Target::Tv(_) => {
                self.has_keys = true;
                self.command_tv(&command);
                return cx.notify();
            }
        };
        if let Some(link) = &self.link {
            link.command(device, command);
            self.choose(Some(device));
            cx.notify();
        }
    }

    pub fn play_on(&mut self, target: Target, video: Video, cx: &mut Context<Self>) {
        match target {
            Target::Device(_) => self.command(target, Command::Open { video, position: Default::default() }, cx),
            Target::Tv(tv) => self.send_video_to_tv(tv, video.id, TvCommand::Open(Start::video(video.id)), cx),
        }
    }

    pub fn queue_on(&mut self, target: Target, video: Video, cx: &mut Context<Self>) {
        let device = match target {
            Target::Device(device) => device,
            Target::Tv(tv) => return self.send_video_to_tv(tv, video.id, TvCommand::AddToQueue(video.id), cx),
        };
        if let Some(link) = &self.link {
            link.command(device, Command::AddToQueue { video, is_next: false });
            let text = format!("Added to the queue on {}", self.name_of(target, cx));
            cx.emit(DeviceEvent::Notice(text.into()));
        }
    }

    // The bar follows without a video here.
    pub fn control(&mut self, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Device(device) => {
                self.leave_tv(cx);
                self.choose(Some(device));
                cx.notify();
            }
            Target::Tv(tv) => self.join(tv, cx),
        }
    }

    pub fn hand_over(&mut self, target: Target, cx: &mut Context<Self>) {
        match (target, &self.link) {
            (Target::Device(device), Some(link)) => {
                link.hand_over(device);
                self.leave_tv(cx);
            }
            (Target::Device(_), None) => {}
            (Target::Tv(tv), _) => cx.emit(DeviceEvent::Cast(tv)),
        }
    }

    pub fn take_over(&mut self, target: Target, cx: &mut Context<Self>) {
        match (target, &self.link) {
            (Target::Device(device), Some(link)) => link.take_over(device),
            (Target::Device(_), None) => {}
            (Target::Tv(_), _) => self.take_from_tv(cx),
        }
    }

    pub fn stopped(&self, handover: HandoverId, playback: Option<Playback>) {
        if let Some(link) = &self.link {
            link.stopped(handover, playback);
        }
    }

    pub fn remove(&mut self, target: Target) {
        match (target, &self.link) {
            (Target::Device(device), Some(link)) => link.remove(device),
            (Target::Device(_), None) => {}
            (Target::Tv(tv), _) => self.remove_tv(tv),
        }
    }

    pub fn forget_all(&mut self) {
        for device in self.all.clone().iter() {
            self.remove(Target::Device(device.id));
        }
    }

    // For a list that can't be read any more.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        let store = self.setup.store.clone();
        let reset = self.backend.run_blocking(move || Link::reset(&*store));
        self.start = cx.spawn(async move |this, cx| {
            let reset = reset.await;
            let _ = this.update(cx, |this, cx| match reset {
                Ok(()) => {
                    this.is_damaged = false;
                    // Its task takes the place of this one, which is over.
                    this.connect(cx);
                    cx.notify();
                }
                Err(error) => {
                    log::error!("the paired devices weren't reset: {error:#}");
                    cx.emit(DeviceEvent::Notice("That didn't work. Try again.".into()));
                }
            });
        });
    }

    pub fn own_name(cx: &App) -> SharedString {
        match &cx.global::<Settings>().device_name {
            Some(name) => name.clone().into(),
            None => gethostname().to_string_lossy().into_owned().into(),
        }
    }

    // An empty name is the computer's own one.
    pub fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        cx.global_mut::<Settings>().device_name = (!name.is_empty()).then(|| name.to_owned());
        cx.global::<Settings>().save(cx);
        if let Some(link) = &self.link {
            link.rename(Self::own_name(cx).to_string());
        }
        cx.notify();
    }
}

// For a device that isn't on the list.
pub fn shown_name(name: &str, cx: &App) -> SharedString {
    if covers(Cover::Account, cx) { HIDDEN_NAME.into() } else { name.to_owned().into() }
}
