use std::time::{Duration, Instant};

use ferristube_player::Phase;
use ferristube_text as text;
use ferristube_ui::clock;
use ferristube_ui::theme::{BRAND, white};
use gpui::prelude::*;
use gpui::{Context, Direction, Div, Pixels, SharedString, div, px, relative, rgb};

use super::short::Short;
use crate::readers::Spoken;
use crate::touch::Pull;

// All guessed. What a finger can hit, above the lower edge.
const REACH: f32 = 20.0;
const THIN: f32 = 2.0;
const THICK: f32 = 6.0;
const KNOB: f32 = 14.0;
// Of the time over the picture while a finger seeks.
const TIME: f32 = 20.0;
const TIME_ABOVE: f32 = 40.0;
// Seeking on every move would never show a picture.
const SCRUB: Duration = Duration::from_millis(150);
// From one end to the other, for a screen reader.
const STEPS: f64 = 20.0;

// A finger on the progress bar. The Short waits for it, but still counts as playing.
pub struct Seeking {
    // From 0 to 1, where it began and where it is.
    from: f32,
    pub at: f32,
    pub resumes: bool,
    last: Instant,
    second: u64,
    time: SharedString,
}

impl Short {
    // From 0 to 1.
    pub(super) fn played(&self) -> f32 {
        if let Some(seeking) = &self.seeking {
            return seeking.at;
        }
        #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
        let share = (self.position() / self.duration().max(0.001)).clamp(0.0, 1.0) as f32;
        share
    }

    fn on_bar(&mut self, pull: Pull, cx: &mut Context<Self>) {
        let (width, duration) = (self.width.max(px(1.0)), self.duration());
        let Some(clip) = self.clip.as_ref().filter(|_| self.is_current() && duration > 0.0) else { return };
        match pull {
            Pull::Down | Pull::Lost => return,
            Pull::Start(at) => {
                let resumes = clip.playback().status().phase != Phase::Paused;
                clip.playback().pause();
                let from = (at.x - self.left) / width;
                let time = SharedString::default();
                self.seeking = Some(Seeking { from, at: from, resumes, last: Instant::now(), second: u64::MAX, time });
            }
            Pull::Move(way) => {
                let Some(seeking) = &mut self.seeking else { return };
                seeking.at = (seeking.from + way.x / width).clamp(0.0, 1.0);
                let position = f64::from(seeking.at) * duration;
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "no video is that long")]
                let second = position as u64;
                if seeking.second != second {
                    seeking.second = second;
                    seeking.time = format!("{} / {}", clock(position), clock(duration)).into();
                }
                if seeking.last.elapsed() >= SCRUB {
                    seeking.last = Instant::now();
                    clip.playback().seek(position.min(duration - 0.1).max(0.0));
                    self.wake(cx);
                }
            }
            Pull::End { .. } => {
                let Some(seeking) = self.seeking.take() else { return };
                self.seek(f64::from(seeking.at) * duration, cx);
                if seeking.resumes {
                    self.set_playing(true, cx);
                }
            }
            Pull::Tap(at) => self.seek(f64::from((at.x - self.left) / width) * duration, cx),
        }
        cx.notify();
    }

    pub(super) fn render_seek_bar(&self, cx: &Context<Self>) -> Div {
        let is_held = self.seeking.is_some();
        let height = if is_held { THICK } else { THIN };
        let played = self.played();
        let duration = self.duration().max(0.001);
        let (this, reader) = (cx.weak_entity(), cx.weak_entity());
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(px(REACH))
            .direction(Direction::LeftToRight)
            .child(self.bar.area(move |pull, _, cx| {
                let _ = this.update(cx, |this, cx| this.on_bar(pull, cx));
            }))
            .child(
                div()
                    .id("short-progress")
                    .aria_label(text::player::PROGRESS.get())
                    .slides(f64::from(played) * duration, 0.0..duration, duration / STEPS, move |way, cx| {
                        let _ = reader.update(cx, |this, cx| this.seek(this.position() + way, cx));
                    })
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(height))
                    .bg(white(0.3))
                    .child(div().h_full().w(relative(played)).bg(rgb(BRAND))),
            )
            .when(is_held, |bar| {
                let knob = div().absolute().left(relative(played)).ml(px(-KNOB * played));
                bar.child(knob.bottom(px((THICK - KNOB) / 2.0 + 4.0)).size(px(KNOB)).rounded_full().bg(rgb(BRAND)))
            })
    }

    pub(super) fn render_time(&self) -> Option<Div> {
        let seeking = self.seeking.as_ref()?;
        let time = div().text_size(px(TIME)).child(seeking.time.clone());
        Some(div().absolute().left_0().w_full().bottom(px(TIME_ABOVE)).flex().justify_center().child(time))
    }

    pub(super) fn set_place(&mut self, left: Pixels, width: Pixels) {
        self.left = left;
        self.width = width;
    }
}
