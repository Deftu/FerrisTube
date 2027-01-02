use std::ops::Range;

use ferristube_backend::{ChapterLoop, Edge, SHORTEST_SECTION, SectionLoop};
use ferristube_player::Phase;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::exact_clock;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Pixels, SharedString, div, px, relative};

use super::{Player, Stage};
use crate::letters::beside;
use crate::readers::Spoken;
use crate::sheet::Entry;
use crate::tools::hides;
use crate::touch::{Finger, Pull};

// How long a part is before its handles are moved, in seconds.
const PART: f64 = 20.0;
// All guessed: a handle, what a finger can take around it, and the times over the bar.
const HANDLE: (f32, f32) = (6.0, 22.0);
const REACH: (f32, f32) = (40.0, 44.0);
const TIMES: (f32, f32) = (150.0, 28.0);
const OVER_BAR: f32 = 48.0;
// For a screen reader, in seconds.
const STEP: f64 = 1.0;

// What plays again and again, if anything does.
#[derive(Default)]
pub struct Repeat {
    // Like youtube.com's own switch.
    pub whole: bool,
    pub section: SectionLoop,
    pub chapter: Option<ChapterLoop>,
    fingers: [Finger; 2],
    // Where the handle was when the finger took it.
    from: f64,
    times: SharedString,
}

impl Repeat {
    pub fn range(&self) -> Option<&Range<f64>> {
        self.section.range.as_ref().or(self.chapter.as_ref().map(|chapter| &chapter.0))
    }

    pub fn is_dragged(&self) -> bool {
        self.section.is_dragged()
    }

    fn start_after(&self, position: f64) -> Option<f64> {
        self.section.start_after(position).or_else(|| self.chapter.as_ref()?.start_after(position))
    }

    fn tell(&mut self) {
        let times = self.section.range.as_ref();
        self.times = times.map_or_else(SharedString::default, |range| {
            format!("{} – {}", exact_clock(range.start), exact_clock(range.end)).into()
        });
    }
}

impl Player {
    fn can_repeat_part(&self, cx: &Context<Self>) -> bool {
        self.duration() > SHORTEST_SECTION && !hides(Part::SectionLoop, cx)
    }

    pub(super) fn repeat_entry(&self, cx: &Context<Self>) -> Entry {
        let label = match &self.repeat {
            Repeat { chapter: Some(_), .. } => text::player::REPEAT_CHAPTER,
            Repeat { section, .. } if section.range.is_some() => text::player::REPEAT_PART,
            Repeat { whole: true, .. } => text::player::REPEAT_VIDEO,
            _ => text::common::OFF,
        };
        Entry::new(Icon::Loop, text::player::REPEAT.get(), Self::act(cx, Self::open_repeats)).set_to(label.get())
    }

    fn open_repeats(&mut self, cx: &mut Context<Self>) {
        let (has_part, has_chapter) = (self.repeat.section.range.is_some(), self.repeat.chapter.is_some());
        let is_whole = self.repeat.whole && !has_part && !has_chapter;
        let is_off = !self.repeat.whole && !has_part && !has_chapter;
        let whole = |is_on: bool| {
            Self::act(cx, move |this, cx| {
                this.stop_repeat(cx);
                this.repeat.whole = is_on;
                // Whoever asks for it at the end wants to see it again.
                if is_on && this.has_ended {
                    this.set_playing(true, cx);
                }
            })
        };
        let mut entries = vec![
            Entry::choice(text::common::OFF.get(), is_off, whole(false)),
            Entry::choice(text::player::REPEAT_VIDEO.get(), is_whole, whole(true)),
        ];
        if self.chapter_now().is_some() && !hides(Part::SectionLoop, cx) {
            entries.push(Entry::choice(
                text::player::REPEAT_THIS_CHAPTER.get(),
                has_chapter,
                Self::act(cx, Self::repeat_chapter),
            ));
        }
        if self.can_repeat_part(cx) {
            entries.push(Entry::choice(
                text::player::REPEAT_THIS_PART.get(),
                has_part,
                Self::act(cx, Self::repeat_part),
            ));
        }
        Self::show_menu(text::player::REPEAT.get(), entries, cx);
    }

    pub(super) fn stop_repeat(&mut self, cx: &mut Context<Self>) {
        self.repeat = Repeat::default();
        self.mark_bar();
        self.tell_repeated(cx);
        cx.notify();
    }

    fn chapter_now(&self) -> Option<Range<f64>> {
        let position = self.status()?.position;
        self.chapters.range_at(position, self.duration())
    }

    // From the list of chapters.
    pub(super) fn toggle_chapter(&mut self, start: f64, cx: &mut Context<Self>) {
        if self.repeat.chapter.as_ref().is_some_and(|chapter| chapter.0.start == start) {
            return self.stop_repeat(cx);
        }
        let Some(range) = self.chapters.range_at(start, self.duration()) else { return };
        let is_there = self.status().is_some_and(|status| range.contains(&status.position));
        self.stop_repeat(cx);
        self.repeat.chapter = Some(ChapterLoop(range));
        if !is_there {
            self.seek(start, cx);
        }
        self.mark_bar();
        self.tell_repeated(cx);
    }

    pub(super) fn tell_repeated(&self, cx: &mut Context<Self>) {
        let start = self.repeat.chapter.as_ref().map(|chapter| chapter.0.start);
        self.watch.update(cx, |watch, cx| watch.show_repeated(start, cx));
    }

    fn repeat_chapter(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.chapter_now() else { return };
        self.stop_repeat(cx);
        self.repeat.chapter = Some(ChapterLoop(range));
        self.mark_bar();
        self.tell_repeated(cx);
        self.show_controls(cx);
    }

    // From where the video is. The handles on the bar change it.
    fn repeat_part(&mut self, cx: &mut Context<Self>) {
        let (Some(status), duration) = (self.status(), self.duration()) else { return };
        if self.repeat.section.range.is_none() {
            self.stop_repeat(cx);
            self.repeat.section.mark(Edge::Start, status.position, duration);
            self.repeat.section.mark(Edge::End, status.position + PART, duration);
        }
        self.repeat.tell();
        self.mark_bar();
        self.show_controls(cx);
    }

    // For a video that may still be on its way.
    pub fn repeat_later(&mut self, range: Range<f64>, cx: &mut Context<Self>) {
        self.repeat.section.wanted = Some(range);
        self.start_wanted_part(cx);
    }

    // Belongs at the start of every video.
    pub(super) fn start_wanted_part(&mut self, cx: &mut Context<Self>) {
        if self.content.is_none() || !self.can_repeat_part(cx) {
            return;
        }
        let Some(range) = self.repeat.section.wanted.take().filter(|range| range.start < range.end) else { return };
        let duration = self.duration();
        self.stop_repeat(cx);
        self.repeat.section.mark(Edge::Start, range.start, duration);
        self.repeat.section.mark(Edge::End, range.end, duration);
        self.repeat.tell();
        self.mark_bar();
        if self.status().is_some_and(|status| !range.contains(&status.position)) {
            self.move_to(range.start, cx);
        }
        self.show_controls(cx);
    }

    // Whether something other than the whole video repeats.
    pub(super) fn repeats_part(&self) -> bool {
        self.repeat.range().is_some()
    }

    // Runs for every frame.
    pub(super) fn pass_repeat(&mut self, cx: &mut Context<Self>) {
        if !self.repeats_part() || !matches!(self.stage, Stage::Video) {
            return;
        }
        if self.sought.is_some() || self.repeat.is_dragged() {
            return;
        }
        let Some(status) = self.status() else { return };
        let position = match status.phase {
            Phase::Playing => status.position,
            // The mark can be the very end, which the position never reaches exactly.
            Phase::Ended => f64::INFINITY,
            Phase::Paused | Phase::Buffering => return,
        };
        let Some(start) = self.repeat.start_after(position) else { return };
        self.move_to(start, cx);
        if let (Phase::Ended, Some(content)) = (status.phase, &self.content) {
            content.screen.playback.play();
        }
    }

    fn on_handle(&mut self, edge: Edge, pull: Pull, width: Pixels, cx: &mut Context<Self>) {
        let duration = self.duration();
        let Some(range) = self.repeat.section.range.clone() else { return };
        match pull {
            Pull::Down | Pull::Lost | Pull::Tap(_) => return self.show_controls(cx),
            Pull::Start(_) => {
                self.repeat.section.drag = Some(edge);
                self.repeat.from = if edge == Edge::Start { range.start } else { range.end };
            }
            Pull::Move(way) => {
                let time = self.repeat.from + f64::from(way.x / width.max(px(1.0))) * duration;
                self.repeat.section.pull(time, duration);
                self.repeat.tell();
                self.mark_bar();
            }
            Pull::End { .. } => {
                self.leave_handle(edge, cx);
            }
        }
        cx.notify();
    }

    fn leave_handle(&mut self, edge: Edge, cx: &mut Context<Self>) {
        self.repeat.section.drag = None;
        let Some(range) = self.repeat.section.range.clone() else { return };
        let is_outside = self.status().is_some_and(|status| !range.contains(&status.position));
        if edge == Edge::Start || is_outside {
            self.seek(range.start, cx);
        }
        self.show_controls(cx);
    }

    fn step_handle(&mut self, edge: Edge, way: f64, cx: &mut Context<Self>) {
        let Some(range) = &self.repeat.section.range else { return };
        let from = if edge == Edge::Start { range.start } else { range.end };
        self.repeat.section.drag = Some(edge);
        self.repeat.section.pull(from + way, self.duration());
        self.repeat.tell();
        self.mark_bar();
        self.leave_handle(edge, cx);
    }

    // Over the progress bar, which is `width` wide.
    pub(super) fn render_handles(&self, width: Pixels, cx: &Context<Self>) -> Option<Div> {
        let range = self.repeat.section.range.as_ref()?;
        let duration = self.duration().max(0.001);
        #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
        let share = |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let edges = [
            (Edge::Start, range.start, "repeat-start", text::player::REPEAT_START),
            (Edge::End, range.end, "repeat-end", text::player::REPEAT_END),
        ];
        let handles = edges.into_iter().zip(&self.repeat.fingers).map(|((edge, time, id, name), finger)| {
            let (this, reader) = (cx.weak_entity(), cx.weak_entity());
            let look = div().w(px(HANDLE.0)).h(px(HANDLE.1)).rounded_full().bg(white(1.0)).border_1();
            div()
                .id(id)
                .aria_label(name.get())
                .slides(time, 0.0..duration, STEP, move |way, cx| {
                    let _ = reader.update(cx, |this, cx| this.step_handle(edge, way, cx));
                })
                .absolute()
                .bottom_0()
                .left(width * share(time) - px(REACH.0 / 2.0))
                .w(px(REACH.0))
                .h(px(REACH.1))
                .occlude()
                .flex()
                .items_end()
                .justify_center()
                .child(finger.area(move |pull, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_handle(edge, pull, width, cx));
                }))
                .child(look.border_color(black(0.6)))
        });
        let times = self.repeat.is_dragged().then(|| {
            let wide = px(beside(13.0, TIMES.0)).min(width);
            let middle = width * share(f64::midpoint(range.start, range.end)) - wide / 2.0;
            let left = middle.min(width - wide).max(px(0.0));
            div()
                .absolute()
                .bottom(px(OVER_BAR))
                .left(left)
                .w(wide)
                .h(px(beside(13.0, TIMES.1)))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(black(0.7))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .child(self.repeat.times.clone())
        });
        Some(div().absolute().bottom_0().w(relative(1.0)).h(px(REACH.1)).children(handles).children(times))
    }
}
