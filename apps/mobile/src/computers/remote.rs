use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::devices::{Ahead, AheadEvent, Prepared, Titles, can_play, has_volume};
use ferristube_backend::unless_offline;
use ferristube_cast::TvId;
use ferristube_link::{
    Command, Device, DeviceId, Event, HandoverId, HandoverProblem, Playback, Queue, Video as SharedVideo, VideoId,
};
use gpui::{Context, Entity, EventEmitter, ImageSource, SharedString};
use log::Level;

use super::{Computers, Target, is_connected};
use crate::video::Video;

// What a computer wants of the player here.
pub enum ComputerEvent {
    Say(SharedString),
    Command(Command),
    // It plays there, and is about to go on here. `Computers::prepare` is the answer.
    Prepare { handover: HandoverId, playback: Playback },
    // It's about to go on there. `Computers::stopped` is the answer.
    Stop(HandoverId),
    // Without a queue, the one here stays.
    GoOn { playback: Playback, queue: Option<Queue> },
    // The computer has it now, or it's still here.
    Settled { may_resume: bool },
    // The person wants to go on there with what is open here.
    Cast(TvId),
    // The TV waits for that video.
    TvReady,
}

impl EventEmitter<ComputerEvent> for Computers {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Here,
    There,
}

// A video on its way from one device to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moving {
    pub computer: DeviceId,
    pub way: Way,
}

// What a computer or a TV plays, for the line that offers it and for the remote control.
pub struct Elsewhere {
    pub target: Target,
    pub name: SharedString,
    // Nothing until YouTube has said what it is.
    pub title: Option<SharedString>,
    pub picture: Option<ImageSource>,
    pub playback: Playback,
    pub queue: Arc<Queue>,
    // The person moved it there or controls it. Otherwise it's only an offer.
    pub is_chosen: bool,
    pub is_connecting: bool,
    pub has_volume: bool,
    pub can_skip_ad: bool,
}

impl Computers {
    // Those that can play a video right now.
    pub fn players(&self) -> impl Iterator<Item = &Device> {
        self.all.iter().filter(|device| is_connected(device) && can_play(device))
    }

    pub fn has_players(&self) -> bool {
        self.players().next().is_some()
    }

    // Where a video can go at once from its menu.
    pub fn places(&self) -> Vec<(Target, SharedString)> {
        let computers = self.players().map(|device| (Target::Computer(device.id), device.name.to_string().into()));
        computers.chain(self.connected_tv()).collect()
    }

    pub fn name_of(&self, target: Target) -> SharedString {
        let computer = match target {
            Target::Computer(computer) => computer,
            Target::Tv(tv) => return self.tv_name(tv),
        };
        let device = self.all.iter().find(|device| device.id == computer);
        device.map_or_else(|| "The computer".into(), |device| device.name.to_string().into())
    }

    // The one device that matters now, if there is one.
    pub fn elsewhere(&self, has_own_video: bool) -> Option<Elsewhere> {
        if let Some(tv) = self.tv_elsewhere(has_own_video) {
            return Some(tv);
        }
        let device = self.choice.shown(&self.all, has_own_video)?;
        let playback = device.playback.clone()?;
        let video = self.titles.get(playback.video.id).filter(|_| playback.download.is_none());
        let of_download = playback.download.as_ref().and_then(|download| download.title.as_ref());
        Some(Elsewhere {
            target: Target::Computer(device.id),
            name: device.name.to_string().into(),
            title: of_download
                .map(|title| title.as_str().to_owned().into())
                .or_else(|| video.map(|video| video.title.clone())),
            picture: video.and_then(|video| video.thumbnail.clone()),
            playback,
            queue: device.queue.clone(),
            is_chosen: self.choice.chosen(&self.all).is_some_and(|chosen| chosen.id == device.id),
            is_connecting: false,
            has_volume: has_volume(device),
            can_skip_ad: false,
        })
    }

    // Until it plays something else. A TV is let go, and plays on.
    pub fn dismiss(&mut self, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Computer(computer) => self.choice.dismiss(&self.all, computer),
            Target::Tv(_) => {
                if self.tv_playback().is_some_and(|playback| playback.phase.is_active()) {
                    cx.emit(ComputerEvent::Say(format!("{} plays on", self.name_of(target)).into()));
                }
                self.leave_tv(cx);
            }
        }
        cx.notify();
    }

    // From now on it's the one that the person controls.
    pub fn control(&mut self, computer: DeviceId, cx: &mut Context<Self>) {
        if self.has_tv() {
            self.leave_tv(cx);
        }
        self.choice.choose(Some(computer));
        cx.notify();
    }

    pub fn command(&mut self, target: Target, command: Command, cx: &mut Context<Self>) {
        self.just_told.note(target, command.clone());
        let computer = match target {
            Target::Computer(computer) => computer,
            Target::Tv(_) => {
                self.command_tv(&command);
                return cx.notify();
            }
        };
        if let Some(link) = &self.link {
            link.command(computer, command);
            self.control(computer, cx);
        }
    }

    // What it was told last, while its answer may still be on the way. A slider shows that.
    pub fn just_told(&self, target: Target) -> Option<&Command> {
        self.just_told.of(&target)
    }

    pub fn play_on(&mut self, target: Target, video: SharedVideo, cx: &mut Context<Self>) {
        match target {
            Target::Computer(_) => self.command(target, Command::Open { video, position: Default::default() }, cx),
            Target::Tv(tv) => self.play_on_tv(tv, video.id, cx),
        }
    }

    pub fn queue_on(&mut self, target: Target, video: SharedVideo, is_next: bool, cx: &mut Context<Self>) {
        if let Target::Tv(tv) = target {
            return self.queue_on_tv(tv, video.id, is_next, cx);
        }
        self.command(target, Command::AddToQueue { video, is_next }, cx);
        let name = self.name_of(target);
        let text = if is_next { format!("Plays next on {name}") } else { format!("Added to the queue on {name}") };
        cx.emit(ComputerEvent::Say(text.into()));
    }

    // What is open here goes on there.
    pub fn send_to(&mut self, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Computer(computer) => self.start_moving(computer, Way::There, cx),
            Target::Tv(tv) => cx.emit(ComputerEvent::Cast(tv)),
        }
    }

    // What is open there goes on here.
    pub fn bring_here(&mut self, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Computer(computer) => self.start_moving(computer, Way::Here, cx),
            Target::Tv(_) => self.take_from_tv(cx),
        }
    }

    fn start_moving(&mut self, computer: DeviceId, way: Way, cx: &mut Context<Self>) {
        if self.link.is_none() || self.moving.is_some() {
            return;
        }
        // The video goes to one place only.
        self.drop_wish(cx);
        let Some(link) = &self.link else { return };
        match way {
            Way::Here => link.take_over(computer),
            Way::There => link.hand_over(computer),
        }
        self.moving = Some(Moving { computer, way });
        cx.notify();
    }

    pub fn moving(&self) -> Option<Moving> {
        self.moving
    }

    // Nothing if it can't be got ready, or doesn't need to be.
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
    }

    // The computer plays on.
    fn give_up(&mut self, handover: HandoverId, why: SharedString, cx: &mut Context<Self>) {
        if let Some(link) = &self.link {
            link.give_up(handover);
        }
        self.moving = None;
        self.ahead = None;
        cx.emit(ComputerEvent::Say(why));
        self.settle_presence();
        cx.notify();
    }

    fn say_ready(&self, handover: HandoverId) {
        if let Some(link) = &self.link {
            link.ready(handover);
        }
    }

    // What `prepare` was given, once the computer has stopped.
    pub fn take_prepared(&mut self, playback: &Playback, cx: &mut Context<Self>) -> Option<Prepared> {
        let (ahead, _) = self.ahead.take()?;
        ahead.update(cx, |ahead, _| ahead.take(playback))
    }

    pub fn stopped(&self, handover: HandoverId, playback: Option<Playback>) {
        if let Some(link) = &self.link {
            link.stopped(handover, playback);
        }
    }

    // To call whenever something about the video here may have changed. Cheap while there's nobody to tell.
    pub fn tell(&mut self, playback: Option<Playback>, cx: &mut Context<Self>) {
        self.note_own_video(playback.as_ref());
        let Some(link) = &self.link else { return };
        let Some(is_done_with_other) = self.choice.tell(playback.as_ref()) else { return };
        link.set_playback(playback);
        if is_done_with_other {
            self.choice.choose(None);
            cx.notify();
        }
    }

    pub fn tell_queue(&self, queue: Queue) {
        if let Some(link) = &self.link {
            link.set_queue(queue);
        }
    }

    pub(super) fn follow_devices(&mut self, cx: &mut Context<Self>) {
        if let Some((ahead, _)) = &self.ahead {
            let playing = self.all.iter().filter_map(|device| device.playback.as_ref());
            for playback in playing {
                ahead.update(cx, |ahead, _| {
                    if ahead.is_for(playback) {
                        ahead.follow(playback);
                    }
                });
            }
        }
        let playing: Vec<_> = Titles::<Rc<Video>>::playing_on(&self.all).collect();
        self.look_up(&playing, false, cx);
    }

    fn queue_there(&self, target: Target) -> Option<&Queue> {
        match target {
            Target::Computer(computer) => Some(&self.all.iter().find(|device| device.id == computer)?.queue),
            Target::Tv(tv) => self.tv_queue(tv),
        }
    }

    // At most that many, from the one that plays on.
    pub fn look_up_queue(&mut self, target: Target, most: usize, cx: &mut Context<Self>) {
        let Some(queue) = self.queue_there(target) else { return };
        let playing = Titles::<Rc<Video>>::playing_on(&self.all);
        let mut wanted: Vec<_> = playing.chain(self.tv_playback().map(|playback| playback.video.id)).collect();
        wanted.extend(queue.videos.iter().skip(queue.current.unwrap_or(queue.next)).take(most).map(|video| video.id));
        self.look_up(&wanted, matches!(target, Target::Tv(_)), cx);
    }

    // With whether it's the one that plays.
    pub fn queue_of(&self, target: Target) -> Vec<(Rc<Video>, bool)> {
        let Some(queue) = self.queue_there(target) else { return Vec::new() };
        let videos = queue.videos.iter().enumerate().map(|(index, video)| {
            let known = self.titles.get(video.id).cloned();
            let known = known.unwrap_or_else(|| Rc::new(Video::with_id(video.id.to_string())));
            (known, queue.current == Some(index))
        });
        videos.collect()
    }

    // `is_signed_out` keeps them from the account.
    pub(super) fn look_up(&mut self, wanted: &[VideoId], is_signed_out: bool, cx: &mut Context<Self>) {
        for id in self.titles.missing(wanted) {
            let card = Titles::<Rc<Video>>::ask(&self.backend, id, is_signed_out);
            cx.spawn(async move |this, cx| {
                let card = card.await;
                let _ = this.update(cx, |this, cx| {
                    match card {
                        Ok(card) => this.titles.learn(id, Rc::new(card.video.into())),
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

    pub(super) fn on_playing_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Command { command, .. } => cx.emit(ComputerEvent::Command(command)),
            Event::Prepare { handover, from, playback } => {
                self.moving = Some(Moving { computer: from, way: Way::Here });
                cx.emit(ComputerEvent::Prepare { handover, playback });
            }
            Event::Stop { handover, to } => {
                self.moving = Some(Moving { computer: to, way: Way::There });
                cx.emit(ComputerEvent::Stop(handover));
            }
            Event::HandedOver { to } => {
                self.moving = None;
                self.control(to, cx);
                cx.emit(ComputerEvent::Settled { may_resume: false });
            }
            Event::GoOn { playback, queue, .. } => {
                self.moving = None;
                self.choice.choose(None);
                cx.emit(ComputerEvent::GoOn { playback, queue: Some(queue) });
            }
            Event::HandoverFailed { with, problem, may_resume } => {
                self.moving = None;
                self.ahead = None;
                let name = self.name_of(Target::Computer(with));
                let text = match problem {
                    _ if !may_resume => "Couldn't move the video".into(),
                    HandoverProblem::NotConnected => format!("{name} isn't connected"),
                    HandoverProblem::Refused => format!("{name} can't do that now"),
                    HandoverProblem::TimedOut => format!("{name} didn't answer"),
                };
                cx.emit(ComputerEvent::Say(text.into()));
                cx.emit(ComputerEvent::Settled { may_resume });
            }
            Event::RemovedBy { name, .. } => {
                cx.emit(ComputerEvent::Say(format!("{name} was removed").into()));
            }
            _ => {}
        }
    }
}
