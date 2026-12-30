mod bar;
mod help;
mod help_window;
mod pairing;
mod qr;
mod remote;
mod tv_window;
mod tvs;
mod window;

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_cast::{Command as TvCommand, Start, TvId};
use ferristube_link::{
    Abilities, Command, Device, DeviceId, Event, HandoverId, HandoverProblem, Link, Mdns, Neighbourhood, Playback,
    Queue, Settings as LinkSettings, Status, Store, SystemStore, Video, VideoId,
};
use ferristube_streamer::Cover;
use gethostname::gethostname;
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Global, ImageSource, SharedString, Task};
use tokio::sync::mpsc::Receiver;

pub use self::bar::DeviceBar;
use self::help::Help;
pub use self::help::profile_for_others;
pub use self::help_window::HelpWindow;
pub use self::pairing::Stage;
pub use self::tv_window::TvWindow;
use self::tvs::Tvs;
pub use self::tvs::{Elsewhere, Target, TvSearch};
pub use self::window::PairingWindow;
use crate::backend::Backend;
use crate::cards::VideoCard;
use crate::queue::Facts;
use crate::settings::Settings;
use crate::streamer::{covers, is_title_covered, without_handles};

const MAX_TITLES: usize = 64;
const ANSWER_TIME: Duration = Duration::from_millis(1500);
const NO_NAME: &str = "The other device";
const HIDDEN_NAME: &str = "the other device";

struct Shared(Entity<Devices>);

impl Global for Shared {}

// What the link stands on. Tests put something else in its place.
#[derive(Clone)]
pub struct Setup {
    pub store: Arc<dyn Store>,
    pub neighbourhood: Arc<dyn Neighbourhood>,
    pub only_on: Option<Ipv4Addr>,
}

impl Default for Setup {
    fn default() -> Self {
        Self { store: Arc::new(SystemStore), neighbourhood: Arc::new(Mdns), only_on: None }
    }
}

pub enum DeviceEvent {
    Notice(SharedString),
    // Someone wants to pair a device, wherever that button is.
    Pair,
    // Another device wants to be signed in from here.
    Help,
    Command(Command),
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
    // Where the person moved their video, or what they control.
    chosen: Option<DeviceId>,
    // What the bar was closed for.
    dismissed: Option<(DeviceId, VideoId)>,
    titles: HashMap<VideoId, Option<Rc<Facts>>>,
    told: Option<Playback>,
    tvs: Tvs,
    // The person last did something with what plays there, and nothing has played here since.
    has_keys: bool,
    last_command: Option<(Target, Command, Instant)>,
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
                chosen: None,
                dismissed: None,
                titles: HashMap::new(),
                told: None,
                tvs: Tvs::default(),
                has_keys: false,
                last_command: None,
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
        let settings = LinkSettings {
            name: Self::own_name(cx).to_string(),
            abilities: Abilities { plays: true, signs_in: true },
            relays: Vec::new(),
            only_on: self.setup.only_on,
            neighbourhood: self.setup.neighbourhood.clone(),
        };
        let store = self.setup.store.clone();
        let link = self.backend.run(async move { Link::start(store, settings).await });
        self.start = cx.spawn(async move |this, cx| {
            let link: Result<(Link, Receiver<Event>)> = link.await;
            let mut events = match link {
                Ok((link, events)) => {
                    let _ = this.update(cx, |this, _| this.link = Some(link));
                    events
                }
                Err(error) => {
                    log::error!("the paired devices didn't load: {error:#}");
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
        match event {
            Event::Devices(all) => {
                self.all = all;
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

    fn device(&self, id: DeviceId) -> Option<&Device> {
        self.all.iter().find(|device| device.id == id)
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
            is_connected: device.status == Status::Connected,
            can_play: can_play(device),
        };
        self.all.iter().map(row).collect()
    }

    fn state(&self, device: &Device, cx: &App) -> SharedString {
        match (device.status, &device.playback) {
            (Status::Away | Status::Ignored, _) => "Away".into(),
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
        self.device(self.chosen?).filter(|device| device.playback.is_some())
    }

    fn choose(&mut self, device: Option<DeviceId>) {
        self.has_keys = device.is_some();
        self.chosen = device;
        self.dismissed = None;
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
        let is_playing = |device: &&Device| {
            device.playback.as_ref().is_some_and(|playback| {
                playback.phase.is_active() && self.dismissed != Some((device.id, playback.video.id))
            })
        };
        self.chosen().or_else(|| self.all.iter().find(is_playing).filter(|_| !has_own_video)).and_then(Elsewhere::on)
    }

    pub fn dismiss(&mut self, id: Target, cx: &mut Context<Self>) {
        let id = match id {
            Target::Device(id) => id,
            Target::Tv(_) => return self.leave_tv(cx),
        };
        self.chosen = None;
        self.dismissed =
            self.device(id).and_then(|device| device.playback.as_ref()).map(|playback| (id, playback.video.id));
        cx.notify();
    }

    // The title and picture of what a device plays, if they're known here and may be seen.
    pub fn shown(&self, playback: &Playback, cx: &App) -> Option<(SharedString, Option<ImageSource>)> {
        let (title, picture, is_public) = match &playback.download {
            Some(download) => (download.title.as_ref()?.as_str().to_owned().into(), None, false),
            None => {
                let facts = self.titles.get(&playback.video.id)?.as_ref()?;
                (facts.title.clone(), facts.thumbnail.clone(), facts.is_public)
            }
        };
        (!is_title_covered(is_public, cx)).then(|| (without_handles(&title, cx), picture))
    }

    // The devices only say IDs, so this one asks YouTube what they are. Not for a download, which YouTube shouldn't
    // hear of.
    fn look_up_titles(&mut self, cx: &mut Context<Self>) {
        let playing = self.all.iter().filter_map(|device| device.playback.as_ref());
        let playing = playing.filter(|playback| playback.download.is_none()).map(|playback| (playback.video.id, false));
        // On a TV, anyone in the room can have started it, so the account isn't told.
        let on_tv = self.tv_playback().map(|playback| (playback.video.id, true));
        let playing: Vec<_> = playing.chain(on_tv).collect();
        if self.titles.len() > MAX_TITLES {
            self.titles.retain(|id, _| playing.iter().any(|(playing, _)| playing == id));
        }
        for (id, is_signed_out) in playing {
            if self.titles.contains_key(&id) {
                continue;
            }
            self.titles.insert(id, None);
            let youtube = self.backend.youtube.clone();
            let card = self.backend.run(async move {
                match is_signed_out {
                    true => youtube.video_card_signed_out(id.as_str()).await,
                    false => youtube.video_card(id.as_str()).await,
                }
            });
            cx.spawn(async move |this, cx| {
                let card = card.await;
                let _ = this.update(cx, |this, cx| {
                    match card {
                        Ok(card) => {
                            this.titles.insert(id, Some(VideoCard::from(card).facts.clone()));
                        }
                        Err(error) => log::warn!("the title of another device's video didn't load: {error:#}"),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // To call whenever something about the video may have changed. Cheap while there's nobody to tell.
    pub fn tell(&mut self, playback: Option<Playback>, cx: &mut Context<Self>) {
        let Some(link) = &self.link else { return };
        if Playback::is_expected(self.told.as_ref(), playback.as_ref()) {
            return;
        }
        let playing = |playback: &Option<Playback>| {
            playback.as_ref().filter(|playback| playback.phase.is_active()).map(|playback| playback.video.id)
        };
        // Whoever starts a video here is done with the other device's one.
        let has_started = playing(&playback).is_some() && playing(&playback) != playing(&self.told);
        self.told.clone_from(&playback);
        link.set_playback(playback);
        if has_started && self.chosen.is_some() {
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
        let (told, command, at) = self.last_command.as_ref()?;
        (*told == target && at.elapsed() < ANSWER_TIME).then_some(command)
    }

    pub fn command(&mut self, target: Target, command: Command, cx: &mut Context<Self>) {
        self.last_command = Some((target, command.clone(), Instant::now()));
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

fn can_play(device: &Device) -> bool {
    device.abilities.unwrap_or_default().plays
}

// For a device that isn't on the list.
pub fn shown_name(name: &str, cx: &App) -> SharedString {
    if covers(Cover::Account, cx) { HIDDEN_NAME.into() } else { name.to_owned().into() }
}
