use std::collections::HashSet;
use std::mem::take;
use std::rc::Rc;

use ferristube_backend::Backend;
use ferristube_backend::devices::Ahead;
use ferristube_backend::devices::tv::{Verdict, about_left_out, part_of, start_from};
use ferristube_cast::TvId;
use ferristube_innertube::ShortLink;
use ferristube_link::{Command, HandoverId, Phase, Playback, Queue as SharedQueue, Video as SharedVideo, VideoId};
use ferristube_text as text;
use gpui::prelude::*;
use gpui::{App, Context, Entity, Window};

use super::Shell;
use crate::computers::{ComputerEvent, Computers};
use crate::pages::Page;
use crate::remote_player::RemotePlayer;
use crate::shorts::ShortsPage;
use crate::video::Video;

// What the computers do here, and what goes to a TV.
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
        let computers = self.computers.read(cx);
        if computers.all().is_empty() && !computers.has_tv() {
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
                let playback = self.stop_for_another(cx);
                self.was_playing = playback.as_ref().is_some_and(|playback| playback.phase.is_active());
                self.computers.read(cx).stopped(*handover, playback);
            }
            ComputerEvent::Settled { may_resume } => {
                if take(&mut self.was_playing) && *may_resume {
                    self.set_playing(true, cx);
                }
                if self.computers.read(cx).elsewhere(true).is_some_and(|there| there.is_chosen) && !*may_resume {
                    self.become_remote(&HashSet::new(), cx);
                }
            }
            ComputerEvent::Cast(tv) => self.cast(*tv, cx),
            ComputerEvent::TvReady => self.hand_to_tv(cx),
            // The phone may have been put away since the person asked for it.
            ComputerEvent::GoOn { playback, queue } if !self.player.read(cx).may_begin(cx) => {
                let playback = Playback { phase: Phase::Paused, ..playback.clone() };
                self.go_on_with(&playback, queue.as_ref(), window, cx);
            }
            ComputerEvent::GoOn { playback, queue } => self.go_on_with(playback, queue.as_ref(), window, cx),
        }
    }

    // The view ends here.
    fn stop_for_another(&mut self, cx: &mut Context<Self>) -> Option<Playback> {
        match self.playing_shorts() {
            Some(shorts) => shorts.update(cx, ShortsPage::hand_over),
            None => self.player.update(cx, |player, cx| player.hand_over(cx)),
        }
    }

    // The queue went along, and would come back with the video.
    fn become_remote(&mut self, kept: &HashSet<VideoId>, cx: &mut Context<Self>) {
        self.close_player(cx);
        let queue = self.player.read(cx).queue().clone();
        queue.update(cx, |queue, cx| queue.hand_away(kept, cx));
        self.remote.update(cx, RemotePlayer::open);
    }

    // It plays on here until the TV is there.
    fn cast(&mut self, tv: TvId, cx: &mut Context<Self>) {
        let Some(playback) = self.open_playback(cx) else {
            return self.computers.update(cx, |computers, cx| computers.join_tv(tv, cx));
        };
        if playback.download.is_some() {
            return self.say(text::devices::NO_DOWNLOADS_ON_TV.get(), cx);
        }
        let doubtful = self.doubtful(playback.video.id, cx);
        self.computers.update(cx, |computers, cx| computers.cast(tv, doubtful, cx));
    }

    // The open video and its queue, without the downloads in it. The one that matters most comes first.
    fn doubtful(&self, open: VideoId, cx: &App) -> Vec<VideoId> {
        let queue = self.player.read(cx).queue().read(cx).shared();
        [open].into_iter().chain(queue.videos.iter().map(|video| video.id).filter(|&id| id != open)).collect()
    }

    fn hand_to_tv(&mut self, cx: &mut Context<Self>) {
        if !self.computers.read(cx).has_wish() {
            return;
        }
        // It may be another video by now, and the queue another one too.
        let open = self.open_playback(cx);
        let Some(open) = open.filter(|open| open.download.is_none()) else {
            return self.computers.update(cx, |computers, cx| computers.drop_wish(cx));
        };
        let doubtful = self.doubtful(open.video.id, cx);
        let id = open.video.id;
        let is_shown_as_public = !open.video.is_short && self.player.read(cx).watch().read(cx).is_public(id.as_str());
        let verdict = self.computers.read(cx).judge(id, &doubtful, is_shown_as_public, cx);
        let left_out = match verdict {
            None => return,
            Some(Verdict::LookUp(videos)) => {
                return self.computers.update(cx, |computers, cx| computers.ask_about(videos, cx));
            }
            Some(Verdict::Confirm) => return self.computers.update(cx, Computers::ask_about_unlisted),
            Some(Verdict::Stays(audience)) => {
                return self.computers.update(cx, |computers, cx| computers.keep_off_tv(audience, cx));
            }
            Some(Verdict::Goes(left_out)) => left_out,
        };
        let Some(playback) = self.stop_for_another(cx) else { return };
        let queue = self.player.read(cx).queue().read(cx).shared();
        let queue = part_of(queue, playback.video.id, |id| !left_out.has(id));
        let start = start_from(&playback, queue);
        self.computers.update(cx, |computers, cx| computers.start_on_tv(start, cx));
        self.become_remote(&left_out.videos, cx);
        if let Some(text) = about_left_out(&left_out) {
            self.say(text, cx);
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

    // Goes on with what another device has stopped.
    fn go_on_with(
        &mut self,
        playback: &Playback,
        queue: Option<&SharedQueue>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(queue) = queue {
            let of_player = self.player.read(cx).queue().clone();
            of_player.update(cx, |own, cx| own.take_over(queue, cx));
        }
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
