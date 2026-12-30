use std::time::{Duration, Instant};

use ferristube_player::Phase;
use gpui::prelude::*;
use gpui::{Context, Direction, Div, Window, div, px, relative, rgb};

use super::short_view::ShortView;
use crate::motion::{GLIDE_TIME, SLIDE, Transition};
use crate::slider::{Slide, slide_area};
use crate::theme::{BRAND, white};

const HEIGHT: f32 = 16.0;
const THIN: f32 = 3.0;
const THICK: f32 = 6.0;
const KNOB: f32 = 14.0;
// Seeking on every move would never show a picture.
const SCRUB_INTERVAL: Duration = Duration::from_millis(150);

pub struct SeekBar {
    is_hovered: bool,
    drag: Option<Drag>,
    pub growth: Transition,
}

struct Drag {
    at: f32,
    resumes: bool,
    last_seek: Instant,
}

impl Default for SeekBar {
    fn default() -> Self {
        Self { is_hovered: false, drag: None, growth: Transition::at(0.0) }
    }
}

impl SeekBar {
    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    // The Short waits during a drag, but it still counts as playing.
    pub fn resumes(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.resumes)
    }
}

impl ShortView {
    fn on_slide(&mut self, slide: Slide, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clip) = &self.clip else { return };
        let duration = clip.duration();
        match slide {
            Slide::Hover(_) if self.seek_bar.is_hovered => return,
            Slide::Hover(_) => self.seek_bar.is_hovered = true,
            Slide::Leave => self.seek_bar.is_hovered = false,
            Slide::Start(at) => {
                let resumes = clip.playback().status().phase != Phase::Paused;
                clip.playback().pause();
                self.seek_bar.drag = Some(Drag { at, resumes, last_seek: Instant::now() });
                self.focus(window, cx);
                self.seek(f64::from(at) * duration, cx);
            }
            Slide::Move(at) => {
                let Some(drag) = &mut self.seek_bar.drag else { return };
                drag.at = at;
                if drag.last_seek.elapsed() >= SCRUB_INTERVAL {
                    drag.last_seek = Instant::now();
                    self.seek(f64::from(at) * duration, cx);
                }
            }
            Slide::End(at) => {
                let Some(drag) = self.seek_bar.drag.take() else { return };
                self.seek_bar.is_hovered = false;
                self.seek(f64::from(at) * duration, cx);
                if drag.resumes {
                    self.set_playing(true, cx);
                }
            }
        }
        let is_thick = self.seek_bar.is_hovered || self.seek_bar.is_dragged();
        self.seek_bar.growth.go(if is_thick { 1.0 } else { 0.0 }, GLIDE_TIME, SLIDE);
        cx.notify();
    }

    // From 0 to 1.
    pub(super) fn played(&self) -> f32 {
        if let Some(drag) = &self.seek_bar.drag {
            return drag.at;
        }
        let Some(clip) = &self.clip else { return 0.0 };
        (clip.playback().position() / clip.duration().max(0.001)).clamp(0.0, 1.0) as f32
    }

    pub(super) fn render_seek_bar(&self, cx: &Context<Self>) -> Div {
        let growth = self.seek_bar.growth.value();
        let played = self.played();
        let knob = KNOB * growth;
        let this = cx.weak_entity();
        // The player's corners would cut off the ends of a bar along its edge.
        let side = self.frame.radius;
        div()
            .absolute()
            .bottom_0()
            .left(px(side))
            .right(px(side))
            .direction(Direction::LeftToRight)
            .h(px(HEIGHT))
            .pb(px(4.0))
            .flex()
            .items_end()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(THIN + (THICK - THIN) * growth))
                    .rounded_full()
                    .bg(white(0.3))
                    .child(div().h_full().rounded_full().w(relative(played)).bg(rgb(BRAND)))
                    .when(growth > 0.0, |bar| {
                        let top = (THIN + (THICK - THIN) * growth - knob) / 2.0;
                        let knob = div().absolute().top(px(top)).ml(px(-knob / 2.0)).size(px(knob));
                        bar.child(knob.left(relative(played)).rounded_full().bg(rgb(BRAND)))
                    }),
            )
            .child(slide_area(self.seek_bar.is_dragged(), self.seek_bar.is_hovered, move |slide, window, cx| {
                let _ = this.update(cx, |this, cx| this.on_slide(slide, window, cx));
            }))
    }
}
