use std::time::{Duration, Instant};

use ferristube_extension::{Segment, SegmentAction};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, SharedString, Stateful, Task, div, px, relative, rgb};

use super::layout::Layout;
use super::view::{PlayerView, Stage};
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::theme::{black, white};

const NOTICE_TIME: Duration = Duration::from_secs(3);

// The parts of the video that an extension knows about.
#[derive(Default)]
pub struct Segments {
    marks: Vec<Mark>,
    // Ids of the ones that the user went back to.
    kept: Vec<String>,
    skipped: Option<(usize, Instant)>,
    load: Option<Task<()>>,
}

struct Mark {
    segment: Segment,
    skip_label: SharedString,
    skipped_label: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    Skip(usize),
    Undo(usize),
}

impl From<Segment> for Mark {
    fn from(segment: Segment) -> Self {
        let name = segment.name;
        Self { segment, skip_label: format!("Skip {name}").into(), skipped_label: format!("{name} skipped").into() }
    }
}

impl Segments {
    fn at(&self, position: f64, action: SegmentAction) -> Option<usize> {
        self.marks.iter().position(|Mark { segment, .. }| {
            segment.action == action && segment.range.contains(&position) && !self.kept.contains(&segment.id)
        })
    }

    pub fn name_at(&self, position: f64) -> Option<&'static str> {
        self.marks.iter().find(|mark| mark.segment.range.contains(&position)).map(|mark| mark.segment.name)
    }

    pub fn bars(&self, duration: f64) -> impl Iterator<Item = Div> {
        self.marks.iter().map(move |Mark { segment, .. }| {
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
            self.segments.marks = segments.into_iter().map(Into::into).collect();
            self.segments.skipped = None;
            cx.notify();
            return;
        }
        let (Some(video_id), Some(content)) = (&self.video_id, &self.content) else { return };
        let length = Some(content.player.duration).filter(|&length| length > 0.0);
        let extras = cx.global::<Extensions>().video(video_id, length, cx);
        self.segments.load = Some(cx.spawn(async move |this, cx| {
            let extras = extras.await;
            let _ = this.update(cx, |this, cx| {
                this.segments.marks = extras.segments.into_iter().map(Into::into).collect();
                this.segments.skipped = None;
                cx.notify();
            });
        }));
    }

    // Runs for every frame.
    pub(super) fn pass_segments(&mut self, cx: &mut Context<Self>) {
        if self.segments.marks.is_empty() || !matches!(self.stage, Stage::Video) || self.progress.is_dragged() {
            return;
        }
        let Some(content) = &self.content else { return };
        let position = content.screen.playback.position();
        // A section that repeats was chosen on purpose, and may lie inside a segment.
        if let Some(index) = self.segments.at(position, SegmentAction::Skip)
            && self.is_playing()
            && !self.repeats_section()
        {
            self.skip_segment(index, cx);
        }
    }

    fn skip_segment(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(mark) = self.segments.marks.get(index) else { return };
        let end = mark.segment.range.end;
        self.segments.skipped = Some((index, Instant::now()));
        let start = self.content.as_ref().map_or(end, |content| content.screen.playback.position());
        self.seek(end, cx);
        self.breaks.on_skip(start, end);
    }

    fn undo_skip(&mut self, index: usize, cx: &mut Context<Self>) {
        self.segments.skipped = None;
        let Some(mark) = self.segments.marks.get(index) else { return };
        let start = mark.segment.range.start;
        self.segments.kept.push(mark.segment.id.clone());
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
        if self.segments.marks.is_empty() || !matches!(self.stage, Stage::Video) {
            return None;
        }
        match self.segments.skipped {
            Some((index, at)) if at.elapsed() < NOTICE_TIME => Some(Prompt::Undo(index)),
            _ => {
                let position = self.content.as_ref()?.screen.playback.position();
                self.segments.at(position, SegmentAction::Ask).map(Prompt::Skip)
            }
        }
    }

    pub(super) fn render_prompt(&self, layout: &Layout, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let prompt = self.prompt()?;
        let (Prompt::Skip(index) | Prompt::Undo(index)) = prompt;
        let mark = self.segments.marks.get(index)?;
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
