use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Error;
use ferristube_backend::devices::{
    Prepared, Wish, Wishes, catch_up, for_quality, seconds, shared_captions, shared_phase, start_of,
};
use ferristube_backend::{Rows, Screen as Picture, explain};
use ferristube_innertube::{Av1, PlayState, Refused, Reports};
use ferristube_link::{CaptionId, Captions, Phase as SharedPhase, Playback, Video as SharedVideo, VideoId};
use ferristube_player::Phase;
use ferristube_tidy::Part;
use ferristube_ui::captions::Captioned;
use gpui::{App, Context, Entity};

use super::{Player, PlayerEvent, Stage};
use crate::computers::PlaySheet;
use crate::connection::Connection;
use crate::downloads::DownloadList;
use crate::listening::Why;
use crate::play_entries::Places;
use crate::queue::{MAX_SKIPS, Queue};
use crate::tools::hides;
use crate::video::Video;

const FULL_VOLUME: u8 = 100;

impl Player {
    pub fn queue(&self) -> &Entity<Queue> {
        &self.queue
    }

    pub fn video(&self) -> Option<&Rc<Video>> {
        self.video.as_ref().filter(|_| !self.place.is_gone())
    }

    // A TV can turn up any time, but takes no downloads.
    pub(super) fn has_other_places(&self, cx: &App) -> bool {
        let has_players = || Places::computers(cx).is_some_and(|computers| computers.read(cx).has_players());
        !hides(Part::DevicesButton, cx) && (self.shared_download().is_none() || has_players())
    }

    // Where it plays now, and where it could.
    pub(super) fn open_places(&mut self, cx: &mut Context<Self>) {
        let Some(computers) = Places::computers(cx) else { return };
        PlaySheet::open(computers, self.shared_download().is_some(), cx);
    }

    pub fn play_or_pause(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        if self.video().is_some() {
            self.set_playing(is_playing, cx);
        }
    }

    pub fn jump_to(&mut self, position: f64, cx: &mut Context<Self>) {
        self.seek(position, cx);
    }

    pub fn pick_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        if !self.is_live() {
            self.set_speed(speed, cx);
        }
    }

    pub fn play_neighbour(&mut self, is_next: bool, cx: &mut Context<Self>) {
        if is_next {
            self.play_next(cx);
        } else {
            self.go_back(cx);
        }
    }

    pub fn has_download(&self, video_id: &str, cx: &App) -> bool {
        let list = DownloadList::of(cx).read(cx);
        list.is_offline() && list.known().is_downloaded(video_id)
    }

    // The sound goes on while nobody sees the app.
    pub fn plays_unseen(&self, cx: &App) -> bool {
        let is_on_its_way = matches!(self.stage, Stage::Loading) && self.video().is_some() && !self.is_held_back;
        let may_go_on = self.outside.is_small || self.goes_on_unseen(cx);
        !self.is_visible && may_go_on && (self.is_playing() || is_on_its_way)
    }

    // Whether a video that comes from a computer may begin now, although nobody has touched it here.
    pub fn may_begin(&self, cx: &App) -> bool {
        self.is_visible || self.outside.is_small || self.goes_on_unseen(cx)
    }

    // What the computers see. Nothing while no video is open.
    pub fn shared_playback(&self) -> Option<Playback> {
        let id = VideoId::new(&self.video()?.id)?;
        let status = self.content.as_ref().map(|content| content.screen.playback.status());
        let phase = match &self.stage {
            Stage::Loading if self.is_held_back => SharedPhase::Paused,
            Stage::Loading | Stage::Upcoming(_) => SharedPhase::Buffering,
            Stage::Ad => SharedPhase::Ad,
            Stage::Failed { .. } => SharedPhase::Failed,
            Stage::Video => shared_phase(status.as_ref()?),
        };
        let is_live = self.is_live();
        // Whoever goes on with a live stream joins it where it is now.
        let position = if is_live { 0.0 } else { status.as_ref().map_or(self.start, |status| status.position) };
        let length = self.content.as_ref().map(|content| content.found.duration).filter(|length| *length > 0.0);
        let captions = self.captions.choice().and_then(|choice| {
            shared_captions(&choice.track.id, choice.translation.as_ref().map(|(code, _)| code.as_str()))
        });
        let quality = self.content.as_ref().map(|content| content.qualities.wanted());
        let quality = quality.filter(|quality| quality.choice.is_some());
        Some(Playback {
            video: SharedVideo { id, is_short: false },
            phase,
            position: seconds(position),
            at: Instant::now(),
            length: length.filter(|_| !is_live).map(seconds),
            speed: self.speed as f32,
            volume: FULL_VOLUME,
            is_muted: false,
            captions,
            quality: quality.and_then(|quality| u16::try_from(quality.format.quality).ok()),
            download: self.shared_download(),
        })
    }

    // A computer goes on with it. The view ends here, and one that starts later is a new one.
    pub fn hand_over(&mut self, cx: &mut Context<Self>) -> Option<Playback> {
        let before = self.shared_playback()?;
        let is_watched = before.phase == SharedPhase::Playing;
        self.leave_end();
        self.air.update(cx, |air, _| air.note(Why::Other));
        self.set_playing(false, cx);
        self.end_view(is_watched);
        self.keep_place();
        let after = self.shared_playback()?;
        Some(Playback { phase: before.phase, position: after.position.max(before.position), ..after })
    }

    fn end_view(&mut self, is_watched: bool) {
        let rate = self.rate();
        let Some(content) = &mut self.content else { return };
        // The last seconds go into the closing report.
        let mut last = match is_watched {
            true => content.reports.update(content.screen.playback.position(), rate, PlayState::Playing),
            false => Vec::new(),
        };
        last.extend(content.reports.finish());
        content.reports = Reports::new(&content.found);
        for report in last {
            let youtube = self.backend.youtube.clone();
            self.backend.finish(async move { youtube.report(report).await });
        }
    }

    // How it would load a video that isn't open yet.
    pub fn wish(&self, cx: &App) -> Wish {
        Wish {
            rows: Connection::quality(cx).map_or(Rows::Shown(self.rows), Rows::Chosen),
            hdr: self.hdr,
            av1: Av1::Auto,
            audio: self.audio_wish(cx),
            volume: 1.0,
        }
    }

    // Whether the video is there already, so that it can go on without loading again.
    pub fn has_ready(&self, video_id: &str) -> bool {
        self.video().is_some_and(|video| *video.id == *video_id)
            && matches!(self.stage, Stage::Video)
            && self.status().is_some_and(|status| status.error.is_none())
    }

    // Nothing while it plays. Whoever asks is about to move it.
    pub fn resting_screen(&mut self, cx: &mut Context<Self>) -> Option<Arc<Picture>> {
        let screen = self.content.as_ref()?.screen.clone();
        if !matches!(screen.playback.status().phase, Phase::Paused | Phase::Ended) {
            return None;
        }
        self.wake(cx);
        Some(screen)
    }

    // Goes on with what a computer has stopped.
    pub fn go_on_with(&mut self, playback: &Playback, prepared: Option<Prepared>, cx: &mut Context<Self>) {
        let id = playback.video.id.as_str();
        let is_playing = !matches!(playback.phase, SharedPhase::Paused | SharedPhase::Ended);
        let start = start_of(playback);
        if self.has_ready(id) {
            match self.resting_screen(cx).filter(|_| playback.length.is_some()) {
                Some(screen) => {
                    catch_up(&screen, playback);
                    self.on_jump(start, cx);
                }
                None if playback.length.is_some() => self.seek(start, cx),
                None => {}
            }
            self.set_playing(is_playing, cx);
            self.set_whole(true, cx);
        } else {
            self.prepared = prepared.map(|prepared| (id.to_owned(), prepared));
            let known = self.queue.read(cx).entries().iter().map(|entry| &entry.video).find(|video| *video.id == *id);
            let video = known.cloned().unwrap_or_else(|| Rc::new(Video::with_id(id.to_owned())));
            if self.video().is_some_and(|open| open.id == video.id) {
                // It's open at another place, or in an ad. What was handed over counts, so it loads again.
                self.place.open(true, cx);
                self.show_video(video, start, cx);
                cx.emit(PlayerEvent::Moved);
                cx.notify();
            } else {
                self.open(video, start, cx);
            }
            self.is_held_back = !is_playing;
        }
        if playback.length.is_some() {
            self.go_on_at(f64::from(playback.speed), cx);
        }
        self.wishes = Wishes::of(playback);
        if matches!(self.stage, Stage::Video) {
            self.grant_quality(cx);
            self.grant_captions(cx);
        }
    }

    // The speed there can belong to the channel, so it's only for this video.
    fn go_on_at(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.usual_speed.is_picked = true;
        if (self.speed - speed).abs() > f64::EPSILON {
            self.play_at(speed, cx);
        }
    }

    pub(super) fn grant_quality(&mut self, cx: &mut Context<Self>) {
        if let Some(height) = self.wishes.height.take() {
            self.show_height(Some(height), cx);
        }
    }

    pub(super) fn grant_captions(&mut self, cx: &mut Context<Self>) {
        if let Some(captions) = self.wishes.captions.take() {
            self.show_shared_captions(captions.as_ref(), cx);
        }
    }

    pub fn show_shared_captions(&mut self, captions: Option<&Captions>, cx: &mut Context<Self>) {
        let wanted = captions.map(|it| (it.track.as_str(), it.translated_to.as_ref().map(CaptionId::as_str)));
        self.show_captions(wanted, cx);
    }

    // None is for "Auto".
    pub fn show_height(&mut self, height: Option<u16>, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        self.set_quality(for_quality(&content.found, height), cx);
    }

    // What plays after this one, with the seconds that YouTube wants to wait before it.
    pub(super) fn next_video(&self, cx: &App) -> Option<(Rc<Video>, Option<u32>)> {
        let resume = || self.coming.resume.clone();
        let next = self.queue.read(cx).next().or_else(resume).map(|video| (video, None));
        next.or_else(|| self.watch.read(cx).up_next())
    }

    // The queue and a playlist go on by themselves.
    pub(super) fn goes_on_by_itself(&self, cx: &Context<Self>) -> bool {
        (self.is_visible || self.goes_on_unseen(cx)) && self.has_next_part(cx)
    }

    pub(super) fn has_next_part(&self, cx: &App) -> bool {
        let has_course = || self.watch.read(cx).course().is_some_and(|course| course.next.is_some());
        self.queue.read(cx).next().is_some() || self.coming.resume.is_some() || has_course()
    }

    pub(super) fn skip_refused(&mut self, error: &Error, cx: &mut Context<Self>) -> bool {
        if let Some(next) = self.queue.update(cx, Queue::on_refused) {
            self.coming.expect_another();
            self.show_video(next, 0.0, cx);
            return true;
        }
        // Without a connection, or if YouTube takes the app for a bot, the others wouldn't load either.
        let is_its_own = error.downcast_ref::<Refused>().is_some_and(|refused| !refused.is_bot_check());
        if !is_its_own || !self.skips_in_course(cx) {
            return false;
        }
        self.skips += 1;
        if self.skips > MAX_SKIPS {
            self.skips = 0;
            return false;
        }
        if !self.go_on_in_course(cx) {
            // In a shuffled playlist, only its page knows what comes next.
            if !self.watch.read(cx).is_loading() {
                return false;
            }
            self.refused = Some(explain(error, self.backend.youtube.account().is_signed_in()));
        }
        true
    }

    // Whoever looks at the app reads why a video of a playlist doesn't play. Everybody else wants to go on listening.
    fn skips_in_course(&self, cx: &Context<Self>) -> bool {
        !self.is_visible && self.goes_on_unseen(cx) && self.watch.read(cx).course().is_some()
    }

    fn go_on_in_course(&mut self, cx: &mut Context<Self>) -> bool {
        let next = self.watch.read(cx).course().and_then(|course| course.next.clone());
        let Some(next) = next else { return false };
        self.go_on_with_another(next, cx);
        true
    }

    // Once the page of a refused video is there, or didn't load either.
    pub(super) fn pass_refused(&mut self, cx: &mut Context<Self>) {
        if self.refused.is_none() || self.watch.read(cx).is_loading() {
            return;
        }
        let Some((message, needs_sign_in)) = self.refused.take() else { return };
        if !self.skips_in_course(cx) || !self.go_on_in_course(cx) {
            self.stage = Stage::Failed { message, needs_sign_in };
            self.wake(cx);
        }
    }
}
