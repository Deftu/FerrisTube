use std::mem::replace;
use std::ops::Range;
use std::time::Duration;

use anyhow::{Error, Result};
use ferristube_backend::{Step, Waiting, unless_offline};
use ferristube_innertube::{EditFailure, Refused, Upcoming};
use ferristube_player::LiveStatus;
use ferristube_text as text;
use ferristube_ui::clock;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, black, white};
use gpui::prelude::*;
use gpui::{
    Context, Div, Edges, FontWeight, ImageSource, Img, ObjectFit, Pixels, Role, SharedString, Stateful, Task, div, img,
    px, rgb,
};
use log::Level;

use super::controls::time_height;
use super::{Player, PlayerEvent, Stage};
use crate::account::Deed;
use crate::letters::Grows;
use crate::press::Touchable;

// All guessed, except for the colors, which are the website's.
const DOT: f32 = 6.0;
const BEHIND: u32 = 0x757575;
// How tall it is for the finger.
const PILL_REACH: f32 = 44.0;
const SLATE_SIDE: f32 = 12.0;
// Beside the button for full screen.
const SLATE_RIGHT: f32 = 56.0;
const REMINDER: f32 = 32.0;

// A stream or premiere that hasn't started.
pub struct Slate {
    waiting: Waiting,
    picture: Option<ImageSource>,
    is_saving: bool,
    reminder: Option<Task<()>>,
    clock: Option<Task<()>>,
}

// What a tick can change about a stream.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LiveLook {
    can_seek: bool,
    // In whole seconds. Nothing at the live edge.
    behind: Option<u64>,
}

impl Player {
    // Also before the stream has told where it is. False once it's over.
    pub(super) fn is_live(&self) -> bool {
        let Some(content) = self.content.as_ref().filter(|content| content.live.is_some()) else { return false };
        content.screen.playback.status().live.map_or(content.found.is_live(), |live| !live.is_over)
    }

    fn live_status(&self) -> Option<LiveStatus> {
        self.content.as_ref()?.screen.playback.status().live
    }

    pub(super) fn live_look(&self) -> Option<LiveLook> {
        let live = self.live_status().filter(|live| !live.is_over)?;
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "no stream is that long")]
        let behind = (!live.is_at_edge).then_some(live.behind.max(0.0) as u64);
        Some(LiveLook { can_seek: live.can_seek, behind })
    }

    // What the progress bar covers, in the video's own time.
    pub(super) fn span(&self) -> Range<f64> {
        match self.live_status() {
            Some(live) => live.seekable.start..live.seekable.end.max(live.seekable.start),
            None => 0.0..self.duration().max(0.0),
        }
    }

    // Where on the bar this time is, from 0 to 1.
    pub(super) fn share_of(&self, time: f64) -> f32 {
        let span = self.span();
        #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
        let share = ((time - span.start) / (span.end - span.start).max(0.001)).clamp(0.0, 1.0) as f32;
        share
    }

    // Some streams can't go back.
    pub(super) fn can_seek(&self) -> bool {
        !self.is_live() || self.live_status().is_some_and(|live| live.can_seek)
    }

    pub(super) fn can_jump(&self, is_forward: bool) -> bool {
        !self.is_live() || self.live_status().is_some_and(|live| live.can_seek && !(is_forward && live.is_at_edge))
    }

    // A stream that can't go back is always there.
    pub(super) fn is_at_edge(&self) -> bool {
        self.sought.is_none() && self.live_status().is_none_or(|live| live.is_at_edge || !live.can_seek)
    }

    fn go_live(&mut self, cx: &mut Context<Self>) {
        if let Some(content) = self.content.as_ref().filter(|_| self.is_live()) {
            content.screen.playback.go_live();
            self.set_playing(true, cx);
            self.show_controls(cx);
        }
    }

    // Reads like "-1:23". Nothing at the live edge.
    pub(super) fn time_behind(&self, position: f64) -> SharedString {
        match self.live_status() {
            Some(live) if !self.is_at_edge() => format!("-{}", clock((live.edge - position).max(0.0))).into(),
            _ => SharedString::default(),
        }
    }

    // Loading a stream again shouldn't leave the live edge.
    pub(super) fn place_to_reload(&self) -> f64 {
        if self.is_live() && self.is_at_edge() {
            return 0.0;
        }
        self.status().map_or(self.start, |status| status.position)
    }

    // The page has a chat and the number of people who watch. Neither costs anything while nobody sees it.
    pub(super) fn follow_page(&mut self, cx: &mut Context<Self>) {
        let is_seen = self.is_visible && self.is_whole() && !self.is_full() && !self.outside.is_small;
        let now = (is_seen, self.is_live(), self.is_visible && self.chat.is_on());
        if replace(&mut self.page_seen, now) != now {
            // Nobody would hear of a change while the player is drawn.
            let watch = self.watch.clone();
            cx.defer(move |cx| watch.update(cx, |watch, cx| watch.set_seen(now.0, now.1, now.2, cx)));
        }
    }

    // The chat of a stream that is over goes along with the video.
    pub(super) fn tell_chat(&self, cx: &mut Context<Self>) {
        if let Some(content) = &self.content
            && self.watch.read(cx).wants_moment(cx)
        {
            let position = content.screen.playback.position();
            self.watch.update(cx, |watch, cx| watch.show_moment(position, cx));
        }
    }

    // In place of the time. Behind the live edge, it leads back there.
    pub(super) fn render_live(&self, cx: &Context<Self>) -> Stateful<Div> {
        let is_at_edge = self.is_at_edge();
        let live = self.content.as_ref().and_then(|content| content.found.live.as_ref());
        let label = if live.is_some_and(|live| live.is_premiere) { text::player::PREMIERE } else { text::player::LIVE };
        let time = Some(self.times.place.clone()).filter(|time| !is_at_edge && !time.is_empty());
        let pill = div()
            .h(px(time_height()))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap_1()
            .rounded_full()
            .bg(black(0.35))
            .child(div().size(px(DOT)).rounded_full().bg(rgb(if is_at_edge { BRAND } else { BEHIND })))
            .child(label.get())
            .children(time.map(|time| div().text_color(white(0.7)).child(time)));
        let area = div().id("live").flex_none().tall(PILL_REACH).flex().items_center().child(pill);
        area.when(!is_at_edge, |area| {
            area.role(Role::Button)
                .aria_label(text::player::GO_LIVE.get())
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| this.go_live(cx)))
        })
    }

    // If the video isn't going to start, what is on screen stays.
    pub(super) fn await_start(&mut self, error: &Error, cx: &mut Context<Self>) {
        let is_offline = error.downcast_ref::<Refused>().is_some_and(Refused::is_offline);
        if !is_offline {
            return;
        }
        let Some(ask) = self.ask_for_start() else { return };
        let failed = replace(&mut self.stage, Stage::Loading);
        self.load = Some(cx.spawn(async move |this, cx| {
            let upcoming = ask.await;
            let _ = this.update(cx, |this, cx| {
                match upcoming {
                    Ok(Some(upcoming)) => {
                        let picture = upcoming.picture.clone().map(Into::into);
                        let waiting = Waiting::new(upcoming);
                        let slate = Slate { waiting, picture, is_saving: false, reminder: None, clock: None };
                        this.stage = Stage::Upcoming(Box::new(slate));
                        this.follow_slate(cx);
                    }
                    Ok(None) => this.stage = failed,
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "the start of a stream didn't load: {error:#}");
                        this.stage = failed;
                    }
                }
                this.wake(cx);
            });
        }));
    }

    fn ask_for_start(&self) -> Option<impl Future<Output = Result<Option<Upcoming>>> + use<>> {
        let (youtube, id) = (self.backend.youtube.clone(), self.video.as_ref()?.id.clone());
        Some(self.backend.run(async move { youtube.upcoming(&id).await }))
    }

    // Counts down while the app shows, and only then.
    pub(super) fn follow_slate(&mut self, cx: &mut Context<Self>) {
        let is_visible = self.is_visible;
        let Stage::Upcoming(slate) = &mut self.stage else { return };
        if !is_visible {
            slate.clock = None;
            return;
        }
        slate.waiting.come_back();
        slate.clock = Some(cx.spawn(async move |this, cx| {
            while let Ok(Some(wait)) = this.update(cx, Self::count_to_start) {
                if let Some(wait) = wait {
                    cx.background_executor().timer(wait).await;
                    continue;
                }
                let Ok(Some(ask)) = this.update(cx, |this, _| this.ask_for_start()) else { return };
                let answer = ask.await;
                // Opening the video drops this task, so nothing may follow it.
                if this.update(cx, |this, cx| this.on_start_known(answer, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    // How long to wait, or `Some(None)` when it's time to ask YouTube.
    fn count_to_start(&mut self, cx: &mut Context<Self>) -> Option<Option<Duration>> {
        let Stage::Upcoming(slate) = &mut self.stage else { return None };
        let (step, is_new) = slate.waiting.step(true);
        if is_new {
            cx.notify();
        }
        Some(match step {
            Step::Ask => None,
            Step::Wait(wait) => Some(wait),
        })
    }

    fn on_start_known(&mut self, answer: Result<Option<Upcoming>>, cx: &mut Context<Self>) {
        let Stage::Upcoming(slate) = &mut self.stage else { return };
        match answer {
            Ok(Some(upcoming)) => {
                let is_saving = slate.is_saving;
                slate.waiting.renew(upcoming, is_saving);
                cx.notify();
            }
            Ok(None) => self.load(cx),
            Err(error) => {
                log::log!(unless_offline(&error, Level::Warn), "the start of a stream didn't load: {error:#}")
            }
        }
    }

    fn toggle_reminder(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            return cx.emit(PlayerEvent::Needs(Deed::Remind));
        };
        let Stage::Upcoming(slate) = &mut self.stage else { return };
        let Some(reminder) = slate.waiting.upcoming.reminder.clone().filter(|_| !slate.is_saving) else { return };
        let (youtube, is_wanted) = (self.backend.youtube.clone(), !reminder.is_set);
        let save = self.backend.run(async move { Ok(youtube.set_reminder(&who, &reminder, is_wanted).await) });
        slate.is_saving = true;
        slate.reminder = Some(cx.spawn(async move |this, cx| {
            let saved = save.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                let Stage::Upcoming(slate) = &mut this.stage else { return };
                slate.is_saving = false;
                match saved {
                    Ok(reminder) => slate.waiting.upcoming.reminder = Some(reminder),
                    Err(failure) => {
                        log::warn!("the reminder wasn't saved: {failure}");
                        let text = match failure {
                            EditFailure::Refused(_) => text::phone::NOT_SAVED,
                            EditFailure::Unclear(_) => text::phone::NO_ANSWER,
                        };
                        cx.emit(PlayerEvent::Say(text.get().into()));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    // Of what is to come.
    pub(super) fn render_slate_picture(&self, radius: Pixels) -> Option<Img> {
        let Stage::Upcoming(slate) = &self.stage else { return None };
        let picture = img(slate.picture.clone()?).absolute().inset_0().size_full();
        Some(picture.rounded(radius).object_fit(ObjectFit::Cover))
    }

    // When it begins. Above everything else, as the button in it would never get a finger.
    pub(super) fn render_slate(
        &self,
        room: Edges<Pixels>,
        is_small: bool,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Stage::Upcoming(slate) = &self.stage else { return None };
        let upcoming = &slate.waiting.upcoming;
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .text_size(px(if is_small { 12.0 } else { 14.0 }))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(slate.waiting.headline.clone()),
            )
            .children(upcoming.detail.clone().filter(|_| !is_small).map(|detail| {
                div().truncate().text_size(px(12.0)).line_height(px(16.0)).text_color(white(0.8)).child(detail)
            }));
        let reminder = upcoming.reminder.as_ref().filter(|_| !is_small);
        let reminder = reminder.map(|reminder| Self::render_reminder(reminder.is_set, slate.is_saving, cx));
        let right = if is_small { SLATE_SIDE / 2.0 } else { SLATE_RIGHT };
        let side = if is_small { SLATE_SIDE / 2.0 } else { SLATE_SIDE };
        let bar = div()
            .absolute()
            .left(room.left + px(side))
            .right(room.right + px(right))
            .bottom(room.bottom + px(side))
            .px(px(12.0))
            .py(px(if is_small { 4.0 } else { 8.0 }))
            .flex()
            .items_center()
            .gap(px(12.0))
            .rounded(px(12.0))
            .bg(black(0.7))
            .child(words)
            .children(reminder);
        Some(bar)
    }

    fn render_reminder(is_set: bool, is_saving: bool, cx: &Context<Self>) -> Stateful<Div> {
        let (icon, label) = if is_set {
            (Icon::NotificationsActive, text::player::REMINDER_SET.get())
        } else {
            (Icon::Notifications, text::player::NOTIFY_ME.get())
        };
        div()
            .id("notify-me")
            .role(Role::Button)
            .aria_label(label)
            .occlude()
            .flex_none()
            .tall(REMINDER)
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded_full()
            .bg(white(1.0))
            .text_color(black(0.9))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .lights_up_in(black(1.0))
            .when(is_saving, |button| button.opacity(0.6))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_reminder(cx)))
            .child(icon.view(18.0, black(0.9)))
            .child(label)
    }
}
