use std::mem::take;
use std::rc::Rc;

use ferristube_backend::Backend;
use ferristube_backend::devices::Ahead;
use ferristube_innertube::ShortLink;
use ferristube_link::{Command, HandoverId, Phase, Playback, Queue as SharedQueue, Video as SharedVideo};
use gpui::prelude::*;
use gpui::{App, Context, Entity, Window};

use super::Shell;
use crate::computers::{ComputerEvent, Computers};
use crate::pages::Page;
use crate::queue::Queue;
use crate::remote_player::RemotePlayer;
use crate::shorts::ShortsPage;
use crate::video::Video;

// What the computers do here.
impl Shell {
    fn open_playback(&self, cx: &App) -> Option<Playback> {
        match self.playing_shorts() {
            Some(shorts) => shorts.read(cx).shared_playback(cx),
            None => self.player.read(cx).shared_playback(),
        }
    }

    fn playing_shorts(&self) -> Option<Entity<ShortsPage>> {
        self.showing.as_ref()?.upgrade()
    }

    // Goes with every change of the player, so it stops at once while there is no computer.
    pub(super) fn share_playback(&self, cx: &mut Context<Self>) {
        if self.computers.read(cx).all().is_empty() {
            return;
        }
        let plays_unseen = self.player.read(cx).plays_unseen(cx);
        let playback = self.open_playback(cx);
        let has_own_video = playback.is_some();
        self.remote.update(cx, |remote, cx| remote.set_has_own_video(has_own_video, cx));
        self.computers.update(cx, |computers, cx| {
            computers.tell(playback, cx);
            computers.set_plays_unseen(plays_unseen);
        });
    }

    pub(super) fn share_queue(&self, cx: &mut Context<Self>) {
        let queue = self.player.read(cx).queue().read(cx).shared();
        self.computers.read(cx).tell_queue(queue);
    }

    pub(super) fn on_computer_event(
        &mut self,
        _: &Entity<Computers>,
        event: &ComputerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ComputerEvent::Say(text) => self.say(text.clone(), cx),
            ComputerEvent::Command(command) => self.obey(command, window, cx),
            ComputerEvent::Prepare { handover, playback } => self.prepare(*handover, playback, cx),
            ComputerEvent::Stop(handover) => {
                let playback = match self.playing_shorts() {
                    Some(shorts) => shorts.update(cx, ShortsPage::hand_over),
                    None => self.player.update(cx, |player, cx| player.hand_over(cx)),
                };
                self.was_playing = playback.as_ref().is_some_and(|playback| playback.phase.is_active());
                self.computers.read(cx).stopped(*handover, playback);
            }
            ComputerEvent::Settled { may_resume } => {
                if take(&mut self.was_playing) && *may_resume {
                    self.set_playing(true, cx);
                }
                if self.computers.read(cx).elsewhere(true).is_some_and(|there| there.is_chosen) && !*may_resume {
                    self.close_player(cx);
                    // It went along, and would come back with the video.
                    let queue = self.player.read(cx).queue().clone();
                    queue.update(cx, Queue::hand_away);
                    self.remote.update(cx, RemotePlayer::open);
                }
            }
            // The phone may have been put away since the person asked for it.
            ComputerEvent::GoOn { playback, queue } if !self.player.read(cx).may_begin(cx) => {
                let playback = Playback { phase: Phase::Paused, ..playback.clone() };
                self.go_on_with(&playback, queue, window, cx);
            }
            ComputerEvent::GoOn { playback, queue } => self.go_on_with(playback, queue, window, cx),
        }
    }

    // Gets what a computer plays ready behind what is open here.
    fn prepare(&mut self, handover: HandoverId, playback: &Playback, cx: &mut Context<Self>) {
        let id = playback.video.id.as_str();
        let ahead = if !Ahead::is_worth_it(playback) || self.player.read(cx).has_download(id, cx) {
            None
        } else if self.player.read(cx).has_ready(id) {
            let screen = self.player.update(cx, |player, cx| player.resting_screen(cx));
            screen.map(|screen| cx.new(|cx| Ahead::beside(playback.clone(), screen, cx)))
        } else {
            let wish = self.player.read(cx).wish(cx);
            let backend = cx.global::<Backend>().clone();
            Some(cx.new(|cx| Ahead::load(playback.clone(), wish, &backend, cx)))
        };
        self.computers.update(cx, |computers, cx| computers.prepare(handover, ahead, cx));
    }

    // Goes on with what a computer has stopped.
    fn go_on_with(&mut self, playback: &Playback, queue: &SharedQueue, window: &mut Window, cx: &mut Context<Self>) {
        let of_player = self.player.read(cx).queue().clone();
        of_player.update(cx, |own, cx| own.take_over(queue, cx));
        let prepared = self.computers.update(cx, |computers, cx| computers.take_prepared(playback, cx));
        if !playback.video.is_short {
            self.rest_shorts(cx);
            self.player.update(cx, |player, cx| player.go_on_with(playback, prepared, cx));
            return;
        }
        self.open_short(ShortLink::from_id(playback.video.id.as_str()), window, cx);
        if let Some(Page::Shorts(page)) = self.pages.top(self.tab) {
            page.update(cx, |page, cx| page.go_on_with(playback, cx));
        }
    }

    fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        match self.playing_shorts() {
            Some(shorts) => shorts.update(cx, |shorts, cx| shorts.set_playing(is_playing, cx)),
            None => self.player.update(cx, |player, cx| player.play_or_pause(is_playing, cx)),
        }
    }

    // Commands name the video that the person saw. They're for nobody if another one is open by now.
    fn obey(&mut self, command: &Command, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.open_playback(cx);
        let is_open = |video| open.as_ref().is_some_and(|open| open.video.id == video);
        let (player, shorts) = (self.player.clone(), self.playing_shorts());
        let queue = player.read(cx).queue().clone();
        match (command, shorts) {
            (Command::Play, _) => self.set_playing(true, cx),
            (Command::Pause, _) => self.set_playing(false, cx),
            (Command::Seek { video, position }, shorts) if is_open(*video) => {
                let position = position.as_secs_f64();
                match shorts {
                    Some(shorts) => shorts.update(cx, |shorts, cx| shorts.seek(position, cx)),
                    None => player.update(cx, |player, cx| player.jump_to(position, cx)),
                }
            }
            (Command::Next { from }, Some(shorts)) if is_open(*from) => {
                shorts.update(cx, |shorts, cx| shorts.go(1, cx));
            }
            (Command::Previous { from }, Some(shorts)) if is_open(*from) => {
                shorts.update(cx, |shorts, cx| shorts.go(-1, cx));
            }
            (Command::Next { from }, None) if is_open(*from) => {
                player.update(cx, |player, cx| player.play_neighbour(true, cx));
            }
            (Command::Previous { from }, None) if is_open(*from) => {
                player.update(cx, |player, cx| player.play_neighbour(false, cx));
            }
            (Command::Speed { speed }, None) => {
                player.update(cx, |player, cx| player.pick_speed(f64::from(*speed), cx));
            }
            (Command::Captions { captions }, None) => {
                player.update(cx, |player, cx| player.show_shared_captions(captions.as_ref(), cx));
            }
            (Command::Quality { height }, None) => {
                player.update(cx, |player, cx| player.show_height(*height, cx));
            }
            (Command::Open { video, position }, _) => {
                self.open_for_computer(*video, position.as_secs_f64(), window, cx)
            }
            (Command::AddToQueue { video, is_next }, _) => {
                let playing = player.read(cx).video().cloned();
                let is_idle = playing.is_none();
                let video = Rc::new(Video::with_id(video.id.to_string()));
                queue.update(cx, |queue, cx| queue.add(video.clone(), *is_next, playing, cx));
                if is_idle {
                    self.play(video, 0.0, cx);
                }
            }
            (Command::RemoveFromQueue { video }, _) => {
                queue.update(cx, |queue, cx| queue.remove(video.as_str(), cx));
            }
            (Command::MoveInQueue { video, to }, _) => {
                queue.update(cx, |queue, cx| queue.move_to(video.as_str(), *to, cx));
            }
            (Command::ClearQueue, _) => queue.update(cx, |queue, cx| queue.clear(cx)),
            _ => {}
        }
    }

    fn open_for_computer(&mut self, video: SharedVideo, start: f64, window: &mut Window, cx: &mut Context<Self>) {
        match video.is_short {
            true => self.open_short(ShortLink::from_id(video.id.as_str()), window, cx),
            false => self.play(Rc::new(Video::with_id(video.id.to_string())), start, cx),
        }
    }
}
