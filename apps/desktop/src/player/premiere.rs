use std::mem::replace;
use std::time::{Duration, Instant};

use ferristube_innertube::{EditFailure, Refused, Upcoming};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, ImageSource, MouseButton, ObjectFit, Pixels, SharedString, Stateful, Task,
    div, img, px, rgb, rgba, transparent_black,
};
use jiff::Timestamp;

use super::layout::Layout;
use super::view::{PlayerEvent, PlayerView, Stage};
use crate::icons::Icon;
use crate::theme::{black, white};

const DAY: i64 = 24 * 60 * 60;
const SECOND: Duration = Duration::from_secs(1);
// How often to ask while the start is far away. Channels move it.
const RARELY: i64 = 10 * 60;
const SOON: i64 = 15 * 60;
const TEXT: f32 = 11.0;
const BAR_COLOUR: u32 = 0x28282899;

// A stream or premiere that hasn't started.
pub struct Slate {
    upcoming: Upcoming,
    picture: Option<ImageSource>,
    // Reads like "Premieres in 2:05:10".
    headline: SharedString,
    is_saving: bool,
    reminder: Option<Task<()>>,
    check_at: Option<Instant>,
    _clock: Option<Task<()>>,
}

impl Slate {
    fn left(&self) -> Option<i64> {
        self.upcoming.starts_at.map(|start| start - Timestamp::now().as_second())
    }

    fn describe(&self) -> SharedString {
        let kind = if self.upcoming.is_premiere { "Premieres" } else { "Live" };
        match self.left() {
            Some(left) if left <= 0 => "Waiting for it to start".into(),
            Some(left) if left < DAY => {
                let (hours, minutes, seconds) = (left / 3600, left / 60 % 60, left % 60);
                if hours > 0 {
                    format!("{kind} in {hours}:{minutes:02}:{seconds:02}").into()
                } else {
                    format!("{kind} in {minutes}:{seconds:02}").into()
                }
            }
            _ => {
                let headline = self.upcoming.headline.clone().map(Into::into);
                headline.unwrap_or_else(|| "This video hasn't started yet".into())
            }
        }
    }

    // In seconds.
    fn next_check(&self) -> i64 {
        let soon = self.upcoming.check_after.ceil() as i64;
        match self.left() {
            Some(left) if left > SOON => (left - SOON).min(RARELY).max(soon),
            _ => soon,
        }
    }
}

impl PlayerView {
    // If the video isn't going to start, what is on screen stays.
    pub(super) fn await_start(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        let is_offline = error.downcast_ref::<Refused>().is_some_and(Refused::is_offline);
        let Some(video_id) = self.video_id.clone().filter(|_| is_offline) else { return };
        let youtube = self.backend.youtube.clone();
        let load = self.backend.run(async move { youtube.upcoming(&video_id).await });
        let failed = replace(&mut self.stage, Stage::Loading);
        self.load = Some(cx.spawn(async move |this, cx| {
            let upcoming = load.await;
            let _ = this.update(cx, |this, cx| {
                match upcoming {
                    Ok(Some(upcoming)) => this.show_slate(upcoming, cx),
                    Ok(None) => this.stage = failed,
                    Err(error) => {
                        log::warn!("the start of a stream didn't load: {error:#}");
                        this.stage = failed;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn show_slate(&mut self, upcoming: Upcoming, cx: &mut Context<Self>) {
        let mut slate = Slate {
            picture: upcoming.picture.clone().map(Into::into),
            upcoming,
            headline: SharedString::default(),
            is_saving: false,
            reminder: None,
            check_at: None,
            _clock: None,
        };
        slate.headline = slate.describe();
        self.stage = Stage::Upcoming(Box::new(slate));
        self.run_clock(cx);
        self.wake(cx);
    }

    // Also for when the window shows again: the seconds only pass while someone can see them.
    pub(super) fn run_clock(&mut self, cx: &mut Context<Self>) {
        let clock = cx.spawn(async move |this, cx| {
            while let Ok(Some(next)) = this.update(cx, Self::tick_clock) {
                if let Some(wait) = next {
                    cx.background_executor().timer(wait).await;
                    continue;
                }
                let Ok(Some(ask)) = this.update(cx, |this, _| this.ask_for_start()) else { return };
                let answer = ask.await;
                // Opening the video drops this task, so nothing may follow it.
                if this.update(cx, |this, cx| this.on_answer(answer, cx)).is_err() {
                    return;
                }
            }
        });
        if let Stage::Upcoming(slate) = &mut self.stage {
            slate._clock = Some(clock);
        }
    }

    // How long to wait, or `Some(None)` when it's time to ask YouTube.
    fn tick_clock(&mut self, cx: &mut Context<Self>) -> Option<Option<Duration>> {
        let is_seen = self.is_window_visible || self.is_pip();
        let Stage::Upcoming(slate) = &mut self.stage else { return None };
        let now = Instant::now();
        let due = now + Duration::from_secs(slate.next_check().max(1).unsigned_abs());
        let check_at = slate.check_at.map_or(due, |at| at.min(due));
        slate.check_at = Some(check_at);
        let headline = slate.describe();
        if is_seen && slate.headline != headline {
            slate.headline = headline;
            cx.notify();
        }
        let left = check_at.saturating_duration_since(now);
        if left.is_zero() {
            slate.check_at = None;
            return Some(None);
        }
        let is_counting = slate.left().is_some_and(|left| (1..=DAY).contains(&left));
        Some(Some(if is_seen && is_counting { left.min(SECOND) } else { left }))
    }

    fn ask_for_start(&self) -> Option<impl Future<Output = anyhow::Result<Option<Upcoming>>> + use<>> {
        let (youtube, video_id) = (self.backend.youtube.clone(), self.video_id.clone()?);
        Some(self.backend.run(async move { youtube.upcoming(&video_id).await }))
    }

    fn on_answer(&mut self, answer: anyhow::Result<Option<Upcoming>>, cx: &mut Context<Self>) {
        let Stage::Upcoming(slate) = &mut self.stage else { return };
        match answer {
            Ok(Some(upcoming)) => {
                let reminder = slate.upcoming.reminder.take().filter(|_| slate.is_saving);
                slate.upcoming = upcoming;
                if reminder.is_some() {
                    slate.upcoming.reminder = reminder;
                }
                cx.notify();
            }
            Ok(None) => {
                let is_held_back = self.is_held_back;
                self.retry(cx);
                self.is_held_back = is_held_back;
            }
            Err(error) => log::warn!("the start of a stream didn't load: {error:#}"),
        }
    }

    fn toggle_reminder(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else {
            cx.emit(PlayerEvent::SignIn);
            return;
        };
        let Stage::Upcoming(slate) = &mut self.stage else { return };
        let Some(reminder) = slate.upcoming.reminder.clone().filter(|_| !slate.is_saving) else { return };
        let (youtube, is_wanted) = (self.backend.youtube.clone(), !reminder.is_set);
        let save = self.backend.run(async move { Ok(youtube.set_reminder(&who, &reminder, is_wanted).await) });
        slate.is_saving = true;
        slate.reminder = Some(cx.spawn(async move |this, cx| {
            let saved = save.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                let Stage::Upcoming(slate) = &mut this.stage else { return };
                slate.is_saving = false;
                match saved {
                    Ok(reminder) => slate.upcoming.reminder = Some(reminder),
                    Err(failure) => {
                        log::warn!("the reminder wasn't saved: {failure}");
                        let notice = match failure {
                            EditFailure::Refused(_) => "Your reminder wasn't saved. Try again.",
                            EditFailure::Unclear(_) => {
                                "YouTube didn't answer, so it's unclear whether your reminder was saved."
                            }
                        };
                        cx.emit(PlayerEvent::Notice(notice.into()));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn render_slate(&self, layout: &Layout, radius: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let Stage::Upcoming(slate) = &self.stage else { return None };
        let is_small = self.is_small();
        let messages = div()
            .flex_1()
            .min_w_0()
            .mx(px(6.0))
            .child(div().truncate().text_size(px(TEXT * 1.4)).child(slate.headline.clone()))
            .children(slate.upcoming.detail.clone().filter(|_| !is_small).map(|detail| {
                div()
                    .truncate()
                    .text_size(px(TEXT * 1.1))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(white(0.8))
                    .child(detail)
            }));
        let reminder = slate.upcoming.reminder.as_ref().filter(|_| !is_small);
        let bar = div()
            .id("slate")
            .absolute()
            .left(px(12.0))
            .bottom(px(12.0))
            .max_w(px((layout.width - 24.0).max(0.0)))
            .h(if is_small { px(36.0) } else { px(56.0) })
            .px(px(6.0))
            .flex()
            .items_center()
            .rounded(px(12.0))
            .bg(rgba(BAR_COLOUR))
            .child(messages)
            .children(reminder.map(|reminder| Self::render_reminder(reminder.is_set, slate.is_saving, cx).mx(px(6.0))));
        Some(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(black(1.0))
                .children(slate.picture.clone().map(|picture| {
                    img(picture).absolute().inset_0().size_full().rounded(radius).object_fit(ObjectFit::Cover)
                }))
                .child(bar)
                .into_any_element(),
        )
    }

    fn render_reminder(is_set: bool, is_saving: bool, cx: &Context<Self>) -> Stateful<Div> {
        let (icon, label) =
            if is_set { (Icon::NotificationsActive, "Reminder set") } else { (Icon::Notifications, "Notify me") };
        div()
            .id("notify-me")
            .tab_index(0)
            .h(px(32.0))
            .min_w(px(80.0))
            .px(px(12.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .rounded(px(18.0))
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|style| style.border_color(rgb(0x3ea6ff)))
            .bg(white(1.0))
            .text_color(rgb(0x282828))
            .text_size(px(TEXT * 1.1))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|style| style.bg(white(0.9)))
            .when(is_saving, |button| button.opacity(0.6))
            .child(icon.view(18.0, rgb(0x282828)))
            .child(label)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_reminder(cx);
            }))
    }
}
