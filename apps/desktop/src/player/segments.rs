pub use ferristube_backend::Prompt;
use ferristube_backend::{Mark, Segments};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, Stateful, Task, div, px, relative, rgb};

use super::layout::Layout;
use super::view::{PlayerView, Stage};
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::theme::{black, white};

// The marks, and the task that asks for them.
#[derive(Default)]
pub struct SegmentMarks {
    known: Segments,
    load: Option<Task<()>>,
}

impl SegmentMarks {
    pub fn name_at(&self, position: f64) -> Option<&'static str> {
        self.known.name_at(position)
    }

    pub fn bars(&self, duration: f64) -> impl Iterator<Item = Div> {
        self.known.marks().iter().map(move |Mark { segment, .. }| {
            let at = |position: f64| (position / duration).clamp(0.0, 1.0) as f32;
            let (start, end) = (at(segment.range.start), at(segment.range.end));
            let bar = div().absolute().top_0().h_full().min_w(px(2.0)).left(relative(start)).w(relative(end - start));
            bar.bg(rgb(segment.colour)).opacity(0.7)
        })
    }
}

// Room for the buttons that full screen has there.
const OVER_BUTTONS: f32 = 70.0;

impl PlayerView {
    // Asks again after the user changed an extension. The extensions remember what they were told.
    pub(super) fn load_segments(&mut self, cx: &mut Context<Self>) {
        // Nobody is told about a download that plays.
        if let Some(offline) = self.offline() {
            let saved = offline.video.as_ref().map(|saved| &*saved.info.segments).unwrap_or_default();
            let segments = cx.global::<Extensions>().saved_segments(saved);
            self.segments.known.set(segments);
            cx.notify();
            return;
        }
        let (Some(video_id), Some(content)) = (&self.video_id, &self.content) else { return };
        let length = Some(content.player.duration).filter(|&length| length > 0.0);
        let extras = cx.global::<Extensions>().video(video_id, length, cx);
        self.segments.load = Some(cx.spawn(async move |this, cx| {
            let extras = extras.await;
            let _ = this.update(cx, |this, cx| {
                this.segments.known.set(extras.segments);
                cx.notify();
            });
        }));
    }

    // Runs for every frame.
    pub(super) fn pass_segments(&mut self, cx: &mut Context<Self>) {
        if self.segments.known.is_empty() || !matches!(self.stage, Stage::Video) || self.progress.is_dragged() {
            return;
        }
        let Some(content) = &self.content else { return };
        let position = content.screen.playback.position();
        // A section that repeats was chosen on purpose, and may lie inside a segment.
        if let Some(index) = self.segments.known.due(position)
            && self.is_playing()
            && !self.repeats_section()
        {
            self.skip_segment(index, cx);
        }
    }

    fn skip_segment(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(end) = self.segments.known.skip(index) else { return };
        let start = self.content.as_ref().map_or(end, |content| content.screen.playback.position());
        self.jump_to(end, cx);
        self.breaks.on_skip(start, end);
    }

    fn undo_skip(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(start) = self.segments.known.undo(index) else { return };
        self.seek(start, cx);
        self.set_playing(true, cx);
    }

    pub(super) fn answer_prompt(&mut self, cx: &mut Context<Self>) -> bool {
        match self.prompt() {
            Some(Prompt::Skip(index)) => self.skip_segment(index, cx),
            Some(Prompt::Undo(index)) => self.undo_skip(index, cx),
            None => return false,
        }
        true
    }

    pub(super) fn prompt(&self) -> Option<Prompt> {
        if self.segments.known.is_empty() || !matches!(self.stage, Stage::Video) {
            return None;
        }
        self.segments.known.prompt(self.content.as_ref()?.screen.playback.position())
    }

    pub(super) fn render_prompt(&self, layout: &Layout, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let prompt = self.prompt()?;
        let (Prompt::Skip(index) | Prompt::Undo(index)) = prompt;
        let mark = self.segments.known.marks().get(index)?;
        let row = div()
            .id("segment")
            .absolute()
            .right(px(layout.side))
            .bottom(px(layout.bar + 24.0 + self.above_buttons(OVER_BUTTONS)))
            .h(px(if self.is_small() { 32.0 } else { 40.0 }))
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .bg(black(0.6))
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .when(self.is_pip(), InteractiveElement::occlude)
            // Pressing it isn't a click on the video.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()));
        Some(match prompt {
            Prompt::Skip(_) => row
                .cursor_pointer()
                .hover(|style| style.bg(black(0.85)))
                .child(mark.skip_label.clone())
                .child(Icon::Next.view(20.0, white(1.0)))
                .on_click(cx.listener(move |this, _, _, cx| this.skip_segment(index, cx))),
            Prompt::Undo(_) => row.child(mark.skipped_label.clone()).child(
                div()
                    .id("undo-skip")
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|style| style.bg(white(0.1)))
                    .child("Undo")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.undo_skip(index, cx);
                    })),
            ),
        })
    }
}
