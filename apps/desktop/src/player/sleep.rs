use std::time::{Duration, Instant};

use ferristube_player::Phase;
use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, Task};

use super::controls::clock;
use super::menu::{Menu, choice, go_to, heading};
use super::notes::NoteButton;
use super::view::{PlayerEvent, PlayerView};

const MINUTES: [u64; 6] = [10, 15, 20, 30, 45, 60];
const LAST_MINUTE: Duration = Duration::from_secs(60);
const LATER: Duration = Duration::from_secs(10 * 60);
const SECOND: Duration = Duration::from_secs(1);

// Pauses the video later on. It outlives the video, and only the app's end forgets it.
#[derive(Default)]
pub struct SleepTimer {
    plan: Option<Plan>,
    clock: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Plan {
    // `minutes` until more were added.
    After { minutes: Option<u64>, end: Instant },
    AtEnd,
}

impl PlayerView {
    pub(super) fn sleep_label(&self) -> SharedString {
        match self.sleep.plan {
            None => "Off".into(),
            Some(Plan::AtEnd) => "End of video".into(),
            Some(Plan::After { end, .. }) => time_until(end).into(),
        }
    }

    pub(super) fn sleep_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let plan = self.sleep.plan;
        let pick = |plan: fn(u64) -> Option<Plan>, minutes| {
            cx.listener(move |this: &mut Self, _: &_, _: &mut _, cx: &mut Context<Self>| {
                cx.stop_propagation();
                this.sleep_after(plan(minutes), cx);
                this.menu = None;
            })
        };
        let mut items = vec![heading("Sleep timer").on_click(cx.listener(go_to(Menu::Main)))];
        items.push(choice("sleep-off", "Off".into(), plan.is_none()).on_click(pick(|_| None, 0)));
        items.extend(MINUTES.into_iter().enumerate().map(|(index, minutes)| {
            let is_chosen = matches!(plan, Some(Plan::After { minutes: Some(chosen), .. }) if chosen == minutes);
            choice(("sleep", index), format!("{minutes} minutes").into(), is_chosen).on_click(pick(
                |minutes| {
                    let end = Instant::now() + Duration::from_secs(minutes * 60);
                    Some(Plan::After { minutes: Some(minutes), end })
                },
                minutes,
            ))
        }));
        if !self.is_live() {
            let is_chosen = plan == Some(Plan::AtEnd);
            items.push(
                choice("sleep-at-end", "End of video".into(), is_chosen).on_click(pick(|_| Some(Plan::AtEnd), 0)),
            );
        }
        items
    }

    fn sleep_after(&mut self, plan: Option<Plan>, cx: &mut Context<Self>) {
        self.hide_note(cx);
        if plan == Some(Plan::AtEnd) && self.has_ended() {
            self.show_note("Video has already ended".into(), None, cx);
            return;
        }
        self.sleep = SleepTimer { plan, clock: None };
        if matches!(plan, Some(Plan::After { .. })) {
            self.sleep.clock = Some(cx.spawn(async move |this, cx| {
                while let Ok(Some(wait)) = this.update(cx, Self::count_down) {
                    cx.background_executor().timer(wait).await;
                }
            }));
        }
        cx.notify();
    }

    pub(super) fn sleep_later(&mut self, cx: &mut Context<Self>) {
        if let Some(Plan::After { end, .. }) = self.sleep.plan {
            self.sleep_after(Some(Plan::After { minutes: None, end: end + LATER }), cx);
        }
    }

    // How long nothing changes.
    fn count_down(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let Some(Plan::After { end, .. }) = self.sleep.plan else { return None };
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.hide_note(cx);
            self.fall_asleep(cx);
            return None;
        }
        if left > LAST_MINUTE {
            return Some(left - LAST_MINUTE);
        }
        let text = format!("The video will pause in {}", time_until(end));
        self.keep_note(text.into(), Some(NoteButton::SleepLater), cx);
        let part = left.subsec_nanos();
        Some(if part == 0 { SECOND } else { Duration::from_nanos(part.into()) })
    }

    fn fall_asleep(&mut self, cx: &mut Context<Self>) {
        self.sleep.plan = None;
        if self.has_ended() {
            // Another video could be about to start.
            self.has_reported_end = true;
            cx.emit(PlayerEvent::Replayed);
        } else {
            self.set_playing(false, cx);
        }
        cx.notify();
    }

    // Returns whether the video that has just ended was the last one.
    pub(super) fn sleeps_at_end(&mut self) -> bool {
        if self.sleep.plan != Some(Plan::AtEnd) {
            return false;
        }
        self.sleep.plan = None;
        self.is_looping = false;
        self.has_reported_end = true;
        self.status().is_some_and(|status| status.phase == Phase::Ended)
    }
}

fn time_until(end: Instant) -> String {
    clock(end.saturating_duration_since(Instant::now()).as_secs_f64().ceil())
}
