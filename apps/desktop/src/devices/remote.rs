use std::collections::HashMap;
use std::mem::take;
use std::time::Duration;

use ferristube_backend::devices::{Ahead, start_of};
use ferristube_cast::{Start, TvId};
use ferristube_innertube::{Audience, ShortLink};
use ferristube_link::{Command, HandoverId, Phase, Playback, Queue, VideoId};
use gpui::prelude::*;
use gpui::{App, Context, Window};

use super::tvs::part_of;
use super::{DeviceEvent, Devices, Target};
use crate::backend::Backend;
use crate::navigation::Place;
use crate::player::DevicePick;
use crate::queue::{Queued, Spot};
use crate::root::Root;

const KEPT: &str = "Videos in your queue that aren't public weren't sent to the TV.";
const DOWNLOAD: &str = "A TV can't play your downloads. Open the video from YouTube, then pick the TV.";

// What the other devices do here.
impl Root {
    fn is_on_short(&self) -> bool {
        matches!(self.place(), Place::Short(_))
    }

    // Goes with every change of the player, so it stops at once while there is no other device.
    pub fn share_playback(&self, cx: &mut Context<Self>) {
        let devices = Devices::of(cx);
        let (has_any, has_keys) = (devices.read(cx).has_any(), devices.read(cx).has_keys());
        if !has_any && !has_keys {
            return;
        }
        let playback = self.open_playback(cx);
        devices.update(cx, |devices, cx| {
            if has_keys && playback.as_ref().is_some_and(|playback| playback.phase.is_active()) {
                devices.give_keys_back(cx);
            }
            if has_any {
                devices.tell(playback, cx);
            }
        });
    }

    fn open_playback(&self, cx: &App) -> Option<Playback> {
        if self.is_on_short() {
            self.shorts().read(cx).shared_playback(cx)
        } else {
            self.player().read(cx).shared_playback(cx)
        }
    }

    // Stops it here and ends the view.
    fn stop_for_another(&mut self, cx: &mut Context<Self>) -> Option<Playback> {
        self.cancel_up_next(cx);
        if self.is_on_short() {
            self.shorts().clone().update(cx, |shorts, cx| shorts.hand_over(cx))
        } else {
            self.player().clone().update(cx, |player, cx| player.hand_over(cx))
        }
    }

    // It plays on here until the TV is there.
    fn cast(&mut self, tv: TvId, cx: &mut Context<Self>) {
        let Some(playback) = self.open_playback(cx) else {
            return Devices::of(cx).update(cx, |devices, cx| devices.join(tv, cx));
        };
        if playback.download.is_some() {
            return self.show_notice(DOWNLOAD.into(), cx);
        }
        let doubtful = self.doubtful(playback.video.id, cx);
        Devices::of(cx).update(cx, |devices, cx| devices.cast(tv, doubtful, cx));
    }

    // The open video, and those in the queue that nobody here knows to be public. The one that matters most comes first.
    fn doubtful(&self, open: VideoId, cx: &App) -> Vec<VideoId> {
        let queue = self.queue().read(cx).entries().iter().filter(|entry| !entry.video.facts.is_public);
        let queue = queue.filter_map(|entry| VideoId::new(entry.id())).filter(|&id| id != open);
        [open].into_iter().chain(queue).collect()
    }

    // What the page says, for when YouTube's answer about the video doesn't.
    fn is_shown_as_public(&self, open: VideoId, cx: &App) -> bool {
        match self.is_on_short() {
            true => self.shorts().read(cx).is_public(open.as_str(), cx),
            false => self.page().read(cx).is_public(open.as_str()),
        }
    }

    fn hand_to_tv(&mut self, cx: &mut Context<Self>) {
        let devices = Devices::of(cx);
        if !devices.read(cx).has_wish() {
            return;
        }
        // It may be another video by now, and the queue another one too.
        let Some(open) = self.open_playback(cx) else {
            return devices.update(cx, |devices, _| devices.drop_wish());
        };
        if open.download.is_some() {
            devices.update(cx, |devices, _| devices.drop_wish());
            return self.show_notice(DOWNLOAD.into(), cx);
        }
        let doubtful = self.doubtful(open.video.id, cx);
        let known = devices.read(cx);
        let answers: Vec<_> = doubtful.iter().map(|&id| (id, known.audience_of(id))).collect();
        let unasked: Vec<_> = answers.iter().filter(|(_, answer)| answer.is_none()).map(|(id, _)| *id).collect();
        if !unasked.is_empty() {
            return devices.update(cx, |devices, cx| devices.ask_about(unasked, cx));
        }
        let mut kept: HashMap<_, _> = answers
            .into_iter()
            .filter_map(|(id, answer)| Some((id, answer.filter(|&audience| audience != Audience::Everyone)?)))
            .collect();
        if self.is_shown_as_public(open.video.id, cx) {
            kept.retain(|&id, &mut audience| id != open.video.id || audience != Audience::Unknown);
        }
        if let Some(&audience) = kept.get(&open.video.id) {
            return devices.update(cx, |devices, cx| devices.keep_off_tv(audience, cx));
        }
        let Some(playback) = self.stop_for_another(cx) else { return };
        let video = playback.video.id;
        let is_over = playback.phase == Phase::Ended;
        let start = Start {
            video,
            position: if is_over { Duration::ZERO } else { playback.position_now() },
            queue: part_of(self.queue().read(cx).shared(), video, |id| !kept.contains_key(&id)),
            speed: playback.speed,
            captions: playback.captions.as_ref().map(|captions| match &captions.translated_to {
                Some(language) => language.as_str().to_owned(),
                None => language_of(captions.track.as_str()).to_owned(),
            }),
        };
        devices.update(cx, |devices, _| devices.start_on_tv(start));
        if !kept.is_empty() {
            self.show_notice(KEPT.into(), cx);
        }
    }

    pub fn share_queue(&self, cx: &mut Context<Self>) {
        let devices = Devices::of(cx);
        if devices.read(cx).has_any() {
            let queue = self.queue().read(cx).shared();
            devices.update(cx, |devices, _| devices.tell_queue(queue));
        }
    }

    pub fn on_device_event(&mut self, event: &DeviceEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            DeviceEvent::Notice(text) => self.show_notice(text.clone(), cx),
            DeviceEvent::Help => self.help().clone().update(cx, |help, cx| help.open(window, cx)),
            DeviceEvent::Pair => self.pairing().clone().update(cx, |pairing, cx| pairing.open(window, cx)),
            DeviceEvent::Command(command) => self.obey(command, window, cx),
            DeviceEvent::Prepare { handover, playback } => self.prepare(*handover, playback, cx),
            DeviceEvent::Stop(handover) => {
                let playback = self.stop_for_another(cx);
                self.was_playing = playback.as_ref().is_some_and(|playback| playback.phase.is_active());
                Devices::of(cx).update(cx, |devices, _| devices.stopped(*handover, playback));
            }
            DeviceEvent::Settled { may_resume } => {
                if take(&mut self.was_playing) && *may_resume {
                    self.set_playing(true, cx);
                }
            }
            DeviceEvent::GoOn { playback, queue } => self.go_on_with(playback, queue.as_ref(), window, cx),
            DeviceEvent::Link(tv) => self.tv_window().clone().update(cx, |tvs, cx| tvs.open(*tv, window, cx)),
            DeviceEvent::Cast(tv) => self.cast(*tv, cx),
            DeviceEvent::TvReady => self.hand_to_tv(cx),
        }
    }

    pub fn pick_device(&mut self, pick: DevicePick, cx: &mut Context<Self>) {
        let has_video = self.has_video() || self.is_on_short();
        let is_playing = self.open_playback(cx).is_some_and(|playback| playback.phase.is_active());
        Devices::of(cx).update(cx, |devices, cx| {
            let chosen = devices.chosen_target();
            match pick {
                DevicePick::Pair => devices.ask_to_pair(cx),
                DevicePick::Link => devices.ask_to_link(cx),
                DevicePick::Here => {
                    if let Some(device) = chosen {
                        devices.take_over(device, cx);
                    }
                }
                // The video is there already, unless another one was started here.
                DevicePick::There(device) if chosen == Some(device) && !is_playing => {}
                // The one that it was taken from is the video that people mean, not the one that waits here.
                DevicePick::There(Target::Tv(tv)) if matches!(chosen, Some(Target::Tv(_))) && !is_playing => {
                    devices.move_to_tv(tv, cx);
                }
                DevicePick::There(device) if has_video => devices.hand_over(device, cx),
                DevicePick::There(device) => devices.control(device, cx),
            }
        });
    }

    // Gets what another device plays ready behind what is open here.
    fn prepare(&mut self, handover: HandoverId, playback: &Playback, cx: &mut Context<Self>) {
        let id = playback.video.id.as_str();
        let ahead = if !Ahead::is_worth_it(playback) {
            None
        } else if self.has_video() && !self.is_on_short() && self.player().read(cx).has_ready(id) {
            let screen = self.player().clone().update(cx, |player, cx| player.resting_screen(cx));
            screen.map(|screen| cx.new(|cx| Ahead::beside(playback.clone(), screen, cx)))
        } else {
            let wish = self.player().read(cx).wish(cx);
            let backend = cx.global::<Backend>().clone();
            Some(cx.new(|cx| Ahead::load(playback.clone(), wish, &backend, cx)))
        };
        Devices::of(cx).update(cx, |devices, cx| devices.prepare(handover, ahead, cx));
    }

    // Goes on with what another device has stopped.
    fn go_on_with(&mut self, playback: &Playback, queue: Option<&Queue>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_hidden_window(window, cx);
        if let Some(queue) = queue {
            self.queue().clone().update(cx, |own, cx| own.take_over(queue, cx));
        }
        let is_playing = !matches!(playback.phase, Phase::Paused | Phase::Ended);
        let id = playback.video.id.as_str();
        // Also for a Short that came in between, as what was loaded for the video is of no use then.
        let prepared = Devices::of(cx).update(cx, |devices, cx| devices.take_prepared(playback, cx));
        if playback.video.is_short {
            self.open_here(Place::Short(Some(ShortLink::from_id(id))), cx);
            self.shorts().clone().update(cx, |shorts, cx| shorts.go_on_with(playback, is_playing, cx));
            return;
        }
        let start = start_of(playback);
        let is_ready = self.has_video() && !self.is_on_short() && self.player().read(cx).has_ready(id);
        if !is_ready {
            self.player().clone().update(cx, |player, _| player.open_next(id, prepared));
            self.open_here(Place::Video { video_id: id.to_owned(), start, playlist: None, comment: None }, cx);
        }
        self.player().clone().update(cx, |player, cx| {
            if is_ready {
                match playback.length {
                    Some(_) => player.catch_up(playback, cx),
                    // A live stream goes on where it is now.
                    None => player.go_live(cx),
                }
                if is_playing {
                    player.replay(cx);
                }
            }
            player.go_on_with(playback, is_playing, cx);
        });
    }

    pub fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        if self.is_on_short() {
            self.shorts().clone().update(cx, |shorts, cx| shorts.set_playing(is_playing, cx));
        } else if self.has_video() {
            self.player()
                .clone()
                .update(cx, |player, cx| if is_playing { player.replay(cx) } else { player.pause(cx) });
        }
    }

    // Commands name the video that the person saw. They're for nobody if another one is open by now.
    fn obey(&mut self, command: &Command, window: &mut Window, cx: &mut Context<Self>) {
        let is_on_short = self.is_on_short();
        let open = self.open_playback(cx);
        let is_open = |video| open.as_ref().is_some_and(|open| open.video.id == video);
        let (player, shorts) = (self.player().clone(), self.shorts().clone());
        match command {
            Command::Play => self.set_playing(true, cx),
            Command::Pause => self.set_playing(false, cx),
            Command::Seek { video, position } if is_open(*video) => {
                let position = position.as_secs_f64();
                if is_on_short {
                    shorts.update(cx, |shorts, cx| shorts.seek(position, cx));
                } else {
                    player.update(cx, |player, cx| player.seek(position, cx));
                }
            }
            Command::Volume { percent } => player.update(cx, |player, cx| player.change_volume(*percent, cx)),
            Command::Mute { is_muted } => player.update(cx, |player, cx| player.set_muted(*is_muted, cx)),
            Command::Speed { speed } => player.update(cx, |player, cx| player.set_speed(f64::from(*speed), cx)),
            Command::Next { from } | Command::Previous { from } if is_open(*from) => {
                let is_next = matches!(command, Command::Next { .. });
                if is_on_short {
                    shorts.update(cx, |shorts, cx| shorts.step(if is_next { 1 } else { -1 }, cx));
                } else {
                    self.play_neighbour(is_next, cx);
                }
            }
            Command::Captions { captions } if !is_on_short => {
                player.update(cx, |player, cx| player.show_shared_captions(captions.as_ref(), cx));
            }
            Command::Quality { height } if !is_on_short => {
                player.update(cx, |player, cx| player.show_height(*height, cx));
            }
            Command::Open { video, position } => {
                self.show_hidden_window(window, cx);
                let id = video.id.to_string();
                let place = if video.is_short {
                    Place::Short(Some(ShortLink::from_id(id)))
                } else {
                    Place::Video { video_id: id, start: position.as_secs_f64(), playlist: None, comment: None }
                };
                self.open_here(place, cx);
            }
            Command::AddToQueue { video, is_next } => {
                let spot = if *is_next { Spot::Next } else { Spot::End };
                self.add_to_queue(Queued { video_id: video.id.to_string().into(), facts: None }, spot, cx);
            }
            Command::RemoveFromQueue { video } => {
                self.queue().clone().update(cx, |queue, cx| queue.remove(video.as_str(), cx));
            }
            Command::MoveInQueue { video, to } => self.queue().clone().update(cx, |queue, cx| {
                let from = queue.entries().iter().position(|entry| entry.id() == video.as_str());
                if let Some(from) = from {
                    queue.move_entry(from, *to, cx);
                }
            }),
            Command::ClearQueue => self.queue().clone().update(cx, |queue, cx| queue.clear(cx)),
            _ => {}
        }
    }
}

// YouTube's tracks are called like ".en" or "a.en", with the language last.
fn language_of(track: &str) -> &str {
    track.split_once('.').map_or(track, |(_, language)| language)
}
