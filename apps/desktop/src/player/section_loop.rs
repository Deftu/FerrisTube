use std::ops::Range;

use ferristube_player::Phase;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    BorderStyle, Bounds, Context, CursorStyle, DispatchPhase, Div, FontWeight, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, canvas, div, point, px, quad, size,
};

use super::progress::{HEIGHT, MIDDLE};
use super::view::{PlayerView, Stage};
use crate::extensions::hides;
use crate::icons::Icon;
use crate::theme::{black, white};

// A shorter section would spend its time seeking.
const SHORTEST: f64 = 1.0;
const HANDLE: (f32, f32) = (5.0, 16.0);
// Around a handle, where it can be taken.
const REACH: f32 = 7.0;
const LABEL: f32 = 200.0;
const OVER_BAR: f32 = 24.0;

// The part of the video that repeats.
#[derive(Default)]
pub struct SectionLoop {
    range: Option<Range<f64>>,
    // To repeat as soon as the video is there.
    wanted: Option<Range<f64>>,
    drag: Option<Edge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

impl SectionLoop {
    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    pub fn range(&self) -> Option<&Range<f64>> {
        self.range.as_ref()
    }

    // What repeats or is about to, for when the same video loads again.
    pub fn take_range(&mut self) -> Option<Range<f64>> {
        self.wanted.take().or_else(|| self.range.take())
    }

    fn mark(&mut self, edge: Edge, position: f64, duration: f64) {
        let range = self.range.take().unwrap_or(0.0..duration);
        self.range = Some(match edge {
            Edge::Start => {
                let start = position.clamp(0.0, (duration - SHORTEST).max(0.0));
                start..if range.end >= start + SHORTEST { range.end } else { duration }
            }
            Edge::End => {
                let end = position.clamp(SHORTEST.min(duration), duration);
                (if range.start <= end - SHORTEST { range.start } else { 0.0 })..end
            }
        });
    }

    // The other handle stays where it is.
    fn pull(&mut self, position: f64, duration: f64) {
        let (Some(edge), Some(range)) = (self.drag, &mut self.range) else { return };
        match edge {
            Edge::Start => range.start = position.clamp(0.0, (range.end - SHORTEST).max(0.0)),
            Edge::End => range.end = position.clamp((range.start + SHORTEST).min(duration), duration),
        }
    }
}

impl PlayerView {
    pub(super) fn can_loop_section(&self) -> bool {
        matches!(self.stage, Stage::Video) && !self.is_or_was_live() && self.duration() > SHORTEST
    }

    pub(super) fn offers_section_loop(&self, cx: &Context<Self>) -> bool {
        self.can_loop_section() && !hides(Part::SectionLoop, cx)
    }

    // For a video that may still be on its way.
    pub fn repeat_later(&mut self, range: Range<f64>, cx: &mut Context<Self>) {
        self.section.wanted = Some(range);
        self.start_wanted_section(cx);
    }

    fn start_wanted_section(&mut self, cx: &mut Context<Self>) {
        if self.section.wanted.is_none() || !self.can_loop_section() {
            return;
        }
        let Some(range) = self.section.wanted.take().filter(|range| range.start < range.end) else { return };
        self.mark_section(Edge::Start, range.start, cx);
        self.mark_section(Edge::End, range.end, cx);
        if self.status().is_some_and(|status| !range.contains(&status.position)) {
            self.seek(range.start, cx);
        }
    }

    // Until the other end is marked too, it's the video's own.
    pub(super) fn mark_section(&mut self, edge: Edge, position: f64, cx: &mut Context<Self>) {
        if self.can_loop_section() {
            self.chapter_loop = None;
            self.section.mark(edge, position, self.duration());
            cx.notify();
        }
    }

    pub(super) fn mark_section_by_key(&mut self, edge: Edge, cx: &mut Context<Self>) {
        let Some(position) = self.status().map(|status| status.position).filter(|_| self.can_loop_section()) else {
            return;
        };
        self.mark_section(edge, position, cx);
        let text = match edge {
            Edge::Start => format!("From {}", exact_time(position)),
            Edge::End => format!("Until {}", exact_time(position)),
        };
        self.feedback.show(Icon::Loop, Some(text.into()));
    }

    pub(super) fn has_repeat(&self) -> bool {
        self.section.range.is_some() || self.chapter_loop.is_some()
    }

    pub(super) fn stop_repeat(&mut self, cx: &mut Context<Self>) {
        self.section = SectionLoop::default();
        self.chapter_loop = None;
        cx.notify();
    }

    pub(super) fn repeats_section(&self) -> bool {
        self.next_repeat(f64::INFINITY).is_some()
    }

    // Where to go on from, once the section is over.
    fn next_repeat(&self, position: f64) -> Option<f64> {
        let section = self.section.range.as_ref().filter(|range| position >= range.end).map(|range| range.start);
        section.or_else(|| self.chapter_start_after(position))
    }

    pub(super) fn repeat_section(&mut self, phase: Phase, position: f64, cx: &mut Context<Self>) {
        self.start_wanted_section(cx);
        let position = match phase {
            _ if self.progress.is_dragged() || self.section.is_dragged() => return,
            Phase::Playing => position,
            // The mark can be the very end, which the position never reaches exactly.
            Phase::Ended => f64::INFINITY,
            Phase::Paused | Phase::Buffering => return,
        };
        let Some(start) = self.next_repeat(position) else { return };
        self.seek(start, cx);
        if let (Phase::Ended, Some(content)) = (phase, &self.content) {
            content.screen.playback.play();
        }
    }

    // Over the progress bar, whose room is `width` wide.
    pub(super) fn render_section_handles(&self, duration: f64, width: f32, cx: &Context<Self>) -> Option<Div> {
        let range = self.section.range.clone().filter(|_| !self.is_small() && !self.is_ad())?;
        let share = move |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let (this, drag) = (cx.weak_entity(), self.section.drag);
        let handles = canvas(
            {
                let range = range.clone();
                move |bounds, window, _| {
                    let middle = bounds.bottom() - px(MIDDLE);
                    [(Edge::Start, range.start), (Edge::End, range.end)].map(|(edge, time)| {
                        let at = point(bounds.left() + bounds.size.width * share(time), middle);
                        let look = Bounds::centered_at(at, size(px(HANDLE.0), px(HANDLE.1)));
                        let room = Bounds::centered_at(at, size(px(2.0 * REACH), px(HANDLE.1 + 4.0)));
                        (edge, look, window.insert_hitbox(room, HitboxBehavior::BlockMouse))
                    })
                }
            },
            move |bounds, handles, window, _| {
                let time_at =
                    move |x: Pixels| f64::from(((x - bounds.left()) / bounds.size.width).clamp(0.0, 1.0)) * duration;
                for (edge, look, hitbox) in handles {
                    window.set_cursor_style(CursorStyle::ResizeLeftRight, &hitbox);
                    window.paint_quad(quad(
                        look.dilate(px(1.0)),
                        px(HANDLE.0 / 2.0 + 1.0),
                        white(1.0),
                        px(1.0),
                        black(0.6),
                        BorderStyle::Solid,
                    ));
                    let this = this.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                            return;
                        }
                        let _ = this.update(cx, |this, cx| match event.button {
                            MouseButton::Left => {
                                cx.stop_propagation();
                                window.focus(&this.focus, cx);
                                this.section.drag = Some(edge);
                                cx.notify();
                            }
                            MouseButton::Right if this.open_bar_menu(event.position, time_at(event.position.x), cx) => {
                                cx.stop_propagation();
                            }
                            _ => {}
                        });
                    });
                }
                // The button can be released before the next frame, which would tell about the drag.
                window.on_mouse_event({
                    let this = this.clone();
                    move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            let time = time_at(event.position.x);
                            let _ = this.update(cx, |this, cx| {
                                if this.section.is_dragged() {
                                    this.section.pull(time, duration);
                                    cx.notify();
                                }
                            });
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let was_dragged = this.update(cx, |this, cx| {
                            let was_dragged = this.section.drag.take().is_some();
                            if was_dragged {
                                this.touch(cx);
                                this.wake(cx);
                            }
                            was_dragged
                        });
                        if matches!(was_dragged, Ok(true)) {
                            cx.stop_propagation();
                        }
                    }
                });
            },
        );
        let label = drag.map(|edge| {
            let at = share(if edge == Edge::Start { range.start } else { range.end });
            let left = (at * width - LABEL / 2.0).min(width - LABEL).max(0.0);
            let times = format!("{} – {}", exact_time(range.start), exact_time(range.end));
            div().absolute().bottom(px(OVER_BAR)).left(px(left)).w(px(LABEL)).flex().justify_center().child(
                div()
                    .h(px(28.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(self.backdrop(0.6))
                    .text_color(white(1.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .child(times),
            )
        });
        let room = div().absolute().bottom_0().left_0().w_full().h(px(HEIGHT));
        Some(room.child(handles.absolute().inset_0()).children(label))
    }
}

// Tenths of a second, because a section often starts between two seconds.
fn exact_time(seconds: f64) -> SharedString {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let (hours, minutes, seconds, tenths) = (tenths / 36_000, tenths / 600 % 60, tenths / 10 % 60, tenths % 10);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{tenths}").into()
    } else {
        format!("{minutes}:{seconds:02}.{tenths}").into()
    }
}
