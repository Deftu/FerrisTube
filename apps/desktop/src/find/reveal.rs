use std::mem::replace;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Context, MarkedText, Pixels, TextSpot, Window, px};

use super::Target;
use super::bar::FindBar;
use crate::autoscroll::Scroller;
use crate::motion::{GLIDE_TIME, SLIDE};

// A page that takes longer to show the letters doesn't show them at all.
const PATIENCE: Duration = Duration::from_millis(1200);
// How many frames nothing has to move for.
const CALM: u8 = 2;
// Between the letters and the edges of what scrolls. The bar is within the upper one.
const ABOVE: Pixels = px(88.0);
const BELOW: Pixels = px(48.0);
// Where they come to, as a share of the height.
const LANDING: f32 = 0.3;
// Of something that is taller than this, only the start has to be in view.
const START: Pixels = px(60.0);
const SLACK: Pixels = px(1.0);

// The way to the current place. It takes a few frames, as nobody knows where things are that were never drawn.
pub struct Reveal {
    since: Instant,
    calm: u8,
    // What has been tried for letters that are cut off.
    has_shown: bool,
    has_unfolded: bool,
    // How many frames there had been at the last step.
    draws: u64,
}

impl FindBar {
    pub(super) fn start_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_waiting = self.reveal.is_some();
        let draws = window.draw_count();
        self.reveal = Some(Reveal { since: Instant::now(), calm: 0, has_shown: false, has_unfolded: false, draws });
        if !is_waiting {
            Self::await_frame(window, cx);
        }
    }

    fn await_frame(window: &mut Window, cx: &mut Context<Self>) {
        window.refresh();
        cx.on_next_frame(window, |this, window, cx| this.step_reveal(window, cx));
    }

    fn step_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(reveal), Some(target), Some(current)) = (&mut self.reveal, &self.target, &self.current) else {
            self.reveal = None;
            return;
        };
        if reveal.since.elapsed() > PATIENCE {
            self.reveal = None;
            return self.make_way(window, cx);
        }
        let draws = window.draw_count();
        // The marks are only in the frames after this.
        if reveal.draws == draws {
            return Self::await_frame(window, cx);
        }
        reveal.draws = draws;
        let (target, spot) = (target.clone(), current.spot);
        let has_moved = match window.marked_text() {
            None => {
                show(&target, spot, window, cx);
                true
            }
            Some(marked) => {
                let scrollers = target.scrollers(spot, cx);
                let is_cut = marked.has_letters && marked.bounds.intersect(&marked.clip).is_empty();
                // A folded text shows less than what it scrolls in. Going to where its letters would be leads past it.
                let is_away = marked.clip.is_empty();
                let is_folded = is_cut && (is_away || is_within(marked.clip, scrollers.first()));
                if is_folded && is_away && !replace(&mut reveal.has_shown, true) {
                    show(&target, spot, window, cx);
                    true
                } else if is_folded && !replace(&mut reveal.has_unfolded, true) {
                    target.unfold(spot, window, cx);
                    true
                } else {
                    scroll_to(&marked, &scrollers, self.room.miniplayer) || is_cut
                }
            }
        };
        reveal.calm = if has_moved { 0 } else { reveal.calm + 1 };
        if reveal.calm < CALM {
            return Self::await_frame(window, cx);
        }
        self.reveal = None;
        self.make_way(window, cx);
    }

    // At the very top of a page, the letters can only be below the bar.
    fn make_way(&mut self, window: &Window, cx: &mut Context<Self>) {
        let home = self.home();
        let is_below = window.marked_text().is_some_and(|marked| {
            marked.has_letters && !marked.bounds.intersect(&marked.clip).intersect(&home).is_empty()
        });
        let aside = if is_below { 1.0 } else { 0.0 };
        if self.aside.target() != aside {
            self.aside.go(aside, GLIDE_TIME, SLIDE);
            cx.notify();
        }
    }
}

fn show(target: &Target, spot: TextSpot, window: &mut Window, cx: &mut App) {
    let top = target.show(spot, window, cx);
    if let (Some(top), Some(outer)) = (top, target.scrollers(spot, cx).last()) {
        let view = outer.viewport();
        outer.scroll_by(top - view.top() - view.size.height * LANDING);
    }
}

fn is_within(clip: Bounds<Pixels>, scroller: Option<&Scroller>) -> bool {
    scroller.is_some_and(|scroller| {
        let view = scroller.viewport().size;
        clip.size.width + SLACK < view.width || clip.size.height + SLACK < view.height
    })
}

// Returns whether anything scrolled.
fn scroll_to(marked: &MarkedText, scrollers: &[Scroller], miniplayer: Option<Bounds<Pixels>>) -> bool {
    let place = marked.bounds;
    scrollers.iter().enumerate().any(|(index, scroller)| {
        let view = scroller.viewport();
        let height = view.size.height;
        let top = view.top() + ABOVE.min(height * 0.2);
        let bottom = view.bottom() - BELOW.min(height * 0.1);
        let is_covered = index + 1 == scrollers.len()
            && miniplayer.is_some_and(|miniplayer| !miniplayer.intersect(&place).is_empty());
        if place.top() >= top && place.top() + place.size.height.min(START) <= bottom && !is_covered {
            return false;
        }
        let before = scroller.extent().position;
        scroller.scroll_by(place.top() - view.top() - height * LANDING);
        (scroller.extent().position - before).abs() > SLACK
    })
}
