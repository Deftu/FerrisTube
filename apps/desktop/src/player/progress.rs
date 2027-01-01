use std::mem::take;
use std::time::{Duration, Instant};

use ferristube_player::{Phase, Status};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, MouseButton, MouseDownEvent, Pixels, Window, canvas, div, fill, linear_color_stop,
    linear_gradient, point, px, relative, rgb, rgba, size,
};

use super::fine_seek::FineSeek;
use super::layout::{BACKDROP, Layout};
use super::view::PlayerView;
use crate::motion::{SLIDE, Transition};
use crate::slider::{Slide, slide_area};
use crate::theme::{AD_PROGRESS, BRAND, BRAND_END, black, white};

pub const HEIGHT: f32 = 16.0;
const THIN: f32 = 4.0;
const THICK: f32 = 6.0;
// From the bottom of its room to the middle of the line. The rest above it takes the mouse too.
pub const MIDDLE: f32 = 3.0;
const RESTING_KNOB: f32 = 12.0;
const GROW_TIME: Duration = Duration::from_millis(200);
const AT_ONCE: Duration = Duration::from_nanos(1);
// Seeking on every move would never show a picture.
const SCRUB_INTERVAL: Duration = Duration::from_millis(150);
// How far up a drag goes before it pulls the strip along.
const PULL_FROM: f32 = 10.0;
const GRAPH: f32 = 40.0;
const GRAPH_BOTTOM: f32 = 15.0;
const CHAPTER_GAP: f32 = 2.0;
const AD_MARK: f32 = 6.0;

pub struct Progress {
    hover: Option<f32>,
    // The pointer is on the label at the graph's highest part, which counts as pointing at that part.
    pub is_at_peak: bool,
    drag: Option<Drag>,
    pub growth: Transition,
    // Of what has to make room for the preview.
    pub raise: Transition,
    pub fine: FineSeek,
}

struct Drag {
    // Of the video, where it would move to.
    time: f64,
    resumes: bool,
    // Where it started.
    at: f32,
    y: Pixels,
    since: Instant,
    // Set while the pointer holds the strip and not the bar.
    grip: Option<Grip>,
    sought: f64,
    last_seek: Instant,
    last_move: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Grip {
    at: f32,
    time: f64,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            hover: None,
            is_at_peak: false,
            drag: None,
            growth: Transition::at(0.0),
            raise: Transition::at(0.0),
            fine: FineSeek::default(),
        }
    }
}

impl Progress {
    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    // The video waits during a drag, but it still counts as playing.
    pub fn resumes(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.resumes && !self.fine.is_open)
    }

    pub fn has_been_dragged_for(&self, time: Duration) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.since.elapsed() >= time)
    }

    pub fn holds_strip(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.grip.is_some())
    }

    // The bar and not the strip.
    pub fn is_pointed_at(&self) -> bool {
        if self.drag.is_some() { !self.holds_strip() } else { self.hover.is_some() || self.is_at_peak }
    }

    pub fn has_strip(&self) -> bool {
        self.fine.is_open || self.fine.pull > 0.0
    }

    // For an ad, which has none of it.
    pub fn reset(&mut self) {
        self.hover = None;
        self.is_at_peak = false;
        self.drag = None;
        self.fine.is_open = false;
        self.fine.pull = 0.0;
    }

    pub fn is_moving(&self) -> bool {
        [&self.growth, &self.raise, &self.fine.shown].into_iter().any(Transition::is_running)
    }

    pub fn animate(&mut self, is_raised: bool, reduces_motion: bool) {
        let is_used = self.hover.is_some() || self.is_at_peak || self.drag.is_some() || self.fine.is_open;
        let time = if reduces_motion { AT_ONCE } else { GROW_TIME };
        let on = |is_on| if is_on { 1.0 } else { 0.0 };
        self.growth.go(on(is_used), time, SLIDE);
        self.raise.go(on(is_raised), time, SLIDE);
        // The strip follows the pointer that pulls it.
        let (shown, time) =
            if self.fine.pull > 0.0 { (self.fine.pull, AT_ONCE) } else { (on(self.fine.is_open), time) };
        self.fine.shown.go(shown, time, SLIDE);
    }
}

impl PlayerView {
    // Where the video is, or where the drag would move it.
    pub(super) fn shown_position(&self, status: &Status) -> f64 {
        self.progress.drag.as_ref().map_or(status.position, |drag| drag.time)
    }

    fn time_at(&self, at: f32) -> f64 {
        let span = self.span();
        span.start + f64::from(at) * (span.end - span.start)
    }

    fn pointed_time(&self) -> Option<f64> {
        self.progress.hover.map(|at| self.time_at(at))
    }

    // What the pointer is at, or what the strip shows. A menu lies over the preview's place.
    pub(super) fn previewed_time(&self) -> Option<f64> {
        if self.is_ad() || self.menu.is_some() || self.context_menu.is_some() {
            return None;
        }
        match (&self.progress.drag, self.progress.hover) {
            (Some(drag), _) => Some(drag.time),
            (None, _) if self.progress.is_at_peak => self.replayed_peak(),
            (None, Some(at)) => Some(self.time_at(at)),
            (None, None) => self.screen().filter(|_| self.is_fine()).map(|screen| screen.playback.position()),
        }
    }

    fn on_slide(&mut self, slide: Slide, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        match slide {
            Slide::Hover(at) if self.progress.hover == Some(at) => return,
            Slide::Hover(at) => self.progress.hover = Some(at),
            Slide::Leave => self.progress.hover = None,
            Slide::Start(at) => self.start_drag(at, self.time_at(at), None, window, cx),
            Slide::Move(at) => self.move_drag(at, width, window, cx),
            Slide::End(at) => {
                self.move_drag(at, width, window, cx);
                self.end_drag(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn on_strip_slide(&mut self, slide: Slide, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        match slide {
            Slide::Start(at) => {
                let Some(time) = self.screen().map(|screen| screen.playback.position()) else { return };
                self.start_drag(at, time, Some(Grip { at, time }), window, cx);
            }
            Slide::Move(at) => self.move_drag(at, width, window, cx),
            Slide::End(at) => {
                self.move_drag(at, width, window, cx);
                // A click goes to the picture that was clicked.
                let scale = self.fine_scale();
                if let (Some(drag), Some(scale)) = (&self.progress.drag, scale)
                    && drag.last_move.is_none()
                {
                    let time = drag.time + scale.seconds((at - 0.5) * width);
                    let time = time.clamp(0.0, self.duration());
                    if let Some(drag) = &mut self.progress.drag {
                        drag.time = time;
                    }
                }
                self.end_drag(cx);
            }
            Slide::Hover(_) | Slide::Leave => return,
        }
        cx.notify();
    }

    fn start_drag(&mut self, at: f32, time: f64, grip: Option<Grip>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let resumes = self.status().is_some_and(|status| status.phase != Phase::Paused);
        if let Some(screen) = self.screen() {
            screen.playback.pause();
        }
        let y = window.mouse_position().y;
        let now = Instant::now();
        self.progress.drag =
            Some(Drag { time, resumes, at, y, since: now, grip, sought: time, last_seek: now, last_move: None });
        self.seek(time, cx);
    }

    fn move_drag(&mut self, at: f32, width: f32, window: &Window, cx: &mut Context<Self>) {
        let layout = Layout::new(self.area, self.is_small());
        let (span, scale, is_open) = (self.span(), self.fine_scale(), self.is_fine());
        let Some(drag) = &mut self.progress.drag else { return };
        if let Some(scale) = &scale
            && drag.grip.is_none()
            && !is_open
        {
            let pulled = f32::from(drag.y - window.mouse_position().y) - PULL_FROM;
            self.progress.fine.pull = (pulled / (scale.tile.height - layout.bar).max(1.0)).clamp(0.0, 1.0);
        }
        let time = match drag.grip.zip(scale) {
            // The strip follows the pointer, so pulling it to the right goes back.
            Some((grip, scale)) => (grip.time - scale.seconds((at - grip.at) * width)).clamp(span.start, span.end),
            None if drag.last_move.is_none() && at == drag.at => return,
            None => span.start + f64::from(at) * (span.end - span.start),
        };
        if drag.time != time {
            drag.time = time;
            drag.last_move = Some(Instant::now());
            self.scrub(cx);
        }
    }

    // Shows the video itself where the drag is. A tick does it for the last move.
    pub(super) fn scrub(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.progress.drag else { return };
        if drag.sought != drag.time && drag.last_seek.elapsed() >= SCRUB_INTERVAL {
            drag.last_seek = Instant::now();
            drag.sought = drag.time;
            let time = drag.time;
            self.seek(time, cx);
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.progress.drag.take() else { return };
        self.progress.hover = None;
        let fine = &mut self.progress.fine;
        if take(&mut fine.pull) >= 0.5 {
            fine.is_open = true;
            fine.start = drag.time;
            fine.resumes = drag.resumes;
        }
        self.seek(drag.time, cx);
        // The strip stays for more until the video plays again.
        if drag.resumes && !self.is_fine() {
            self.set_playing(true, cx);
        }
    }

    // The gaps between chapters and where ads will play.
    fn render_marks(&self, duration: f64) -> Option<impl IntoElement + use<>> {
        if self.facts.chapters.len() < 2 && !self.breaks.has_marks() {
            return None;
        }
        let share = move |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let chapters =
            self.facts.chapters.iter().map(|chapter| chapter.start).filter(|&start| start > 0.0 && start < duration);
        let marks: Vec<_> = chapters
            .map(|start| (share(start), CHAPTER_GAP, black(0.6)))
            .chain(self.breaks.marks().map(|start| (share(start), AD_MARK, rgb(AD_PROGRESS).into())))
            .collect();
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut _| {
            for &(at, width, colour) in &marks {
                let left = bounds.left() + (bounds.size.width - px(width)) * at;
                window.paint_quad(fill(
                    Bounds::new(point(left, bounds.top()), size(px(width), bounds.size.height)),
                    colour,
                ));
            }
        };
        Some(canvas(|_, _, _| (), paint).absolute().inset_0())
    }

    pub(super) fn render_progress(
        &self,
        status: &Status,
        layout: &Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (duration, span) = (self.duration().max(0.001), self.span());
        let growth = if self.is_ad() { 0.0 } else { self.progress.growth.value() };
        let length = (span.end - span.start).max(0.001);
        let share = |time: f64| ((time - span.start) / length).clamp(0.0, 1.0) as f32;
        let played = share(self.shown_position(status));
        let buffered = share(status.buffered).max(played);
        let previewed = self.previewed_time();
        let layer = |width: f32| div().absolute().left_0().top_0().h_full().rounded_full().w(relative(width));
        let is_small = self.is_small();
        let middle = if is_small { HEIGHT / 2.0 } else { MIDDLE };
        let resting_knob = if is_small || self.is_ad() { 0.0 } else { RESTING_KNOB };
        let knob = resting_knob + (layout.knob - resting_knob) * growth;
        let thickness = THIN + (THICK - THIN) * growth;
        let width = layout.width - 2.0 * layout.side;
        let graph = self.facts.replays.clone().filter(|_| growth > 0.0 && previewed.is_some() && self.has_graph());
        let has_graph = graph.is_some();

        div()
            .relative()
            .h(px(HEIGHT))
            .pb(px(middle - thickness / 2.0))
            .flex()
            .items_end()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if let Some(time) = this.pointed_time()
                        && this.open_bar_menu(event.position, time, cx)
                    {
                        cx.stop_propagation();
                    }
                }),
            )
            .children(graph.map(|graph| {
                canvas(|_, _, _| (), move |bounds, (), window, _| graph.paint(bounds, duration, window))
                    .absolute()
                    .left_0()
                    .w_full()
                    .bottom(px(GRAPH_BOTTOM))
                    .h(px(GRAPH))
                    .opacity(growth)
            }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(thickness))
                    .rounded_full()
                    .bg(if self.shows_hdr() { self.backdrop(BACKDROP) } else { rgba(0x28282899).into() })
                    .child(layer(buffered).bg(white(0.4)))
                    .children(previewed.map(|time| layer(share(time)).bg(white(0.5))))
                    .child(if self.is_ad() {
                        layer(played).bg(rgb(AD_PROGRESS))
                    } else {
                        layer(played).bg(linear_gradient(
                            90.0,
                            linear_color_stop(rgb(BRAND), 0.8),
                            linear_color_stop(rgb(BRAND_END), 1.0),
                        ))
                    })
                    .when(!self.is_ad() && !self.is_or_was_live(), |bar| {
                        bar.children(self.segments.bars(duration))
                            .children(self.render_markers(duration, cx))
                            .children(self.render_marks(duration))
                            .children(self.render_repeated_part(duration, played))
                    }),
            )
            .when(knob > 0.0, |bar| {
                bar.child(
                    div()
                        .absolute()
                        .left(relative(played))
                        .ml(px(-knob / 2.0))
                        .bottom(px(middle - knob / 2.0))
                        .size(px(knob))
                        .rounded_full()
                        .bg(rgb(BRAND_END)),
                )
            })
            .children(previewed.filter(|_| self.progress.is_pointed_at()).and_then(|time| match self.is_live() {
                true => self.render_time_behind(time, share(time), width),
                false => Some(self.render_preview(time, share(time), width, layout)),
            }))
            .when(!self.is_ad(), |bar| {
                let this = cx.weak_entity();
                let is_held = self.progress.is_dragged() && !self.progress.holds_strip();
                bar.child(slide_area(is_held, self.progress.hover.is_some(), move |slide, window, cx| {
                    let _ = this.update(cx, |this, cx| this.on_slide(slide, width, window, cx));
                }))
            })
            .children(has_graph.then(|| self.render_peak_label(duration, width, window, cx)).flatten())
            .children(self.render_section_handles(duration, width, cx))
    }
}
