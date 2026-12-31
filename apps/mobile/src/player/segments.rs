use ferristube_backend::{Prompt, Segments as Known};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Pixels, Role, Task, div, px};

use super::controls::layout;
use super::{Player, Stage};
use crate::letters::{around, beside};
use crate::press::Touchable;
use crate::tools::Tools;

// Guessed, like the skip button of an ad.
const HEIGHT: f32 = 40.0;
const SIDE: f32 = 12.0;
const ABOVE_BAR: f32 = 16.0;
// While the controls are up, it's in their low row, beside the button for full screen.
const IN_ROW: f32 = 10.0;
const BESIDE_FULL: f32 = 52.0;

fn above(is_full: bool) -> f32 {
    layout(is_full).bar + IN_ROW + beside(12.0, 16.0) - 16.0
}

// What SponsorBlock knows about the video.
#[derive(Default)]
pub struct Segments {
    pub known: Known,
    // What is shown right now, so that a change draws the player again.
    shown: Option<Prompt>,
    load: Option<Task<()>>,
}

impl Player {
    // Asks again after the person has changed something. What was asked before is remembered.
    pub(super) fn load_segments(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        // They belong to the finished video, and a stream has other times.
        if content.live.is_some() {
            return;
        }
        // Nobody is told about a download that plays.
        if let Some(saved) = &content.saved {
            let segments = cx.global::<Tools>().running().saved_segments(&saved.info.segments);
            self.segments.known.set(segments);
            return self.mark_bar();
        }
        let length = Some(content.found.duration).filter(|length| *length > 0.0);
        let Some(extras) = cx.global::<Tools>().segments(&content.found.video_id, length, cx) else {
            self.segments = Segments::default();
            return self.mark_bar();
        };
        self.segments.load = Some(cx.spawn(async move |this, cx| {
            let segments = extras.await;
            let _ = this.update(cx, |this, cx| {
                this.segments.known.set(segments);
                this.mark_bar();
                this.wake(cx);
            });
        }));
    }

    // Runs for every frame.
    pub(super) fn pass_segments(&mut self, cx: &mut Context<Self>) {
        if self.segments.known.is_empty() || !matches!(self.stage, Stage::Video) || self.sought.is_some() {
            return;
        }
        let Some(content) = &self.content else { return };
        let position = content.screen.playback.position();
        if let Some(index) = self.segments.known.due(position)
            && self.is_playing()
            // A part that repeats was chosen on purpose, and may lie inside a segment.
            && !self.repeats_part()
        {
            self.skip_segment(index, cx);
        }
        let prompt = self.segments.known.prompt(position);
        if prompt != self.segments.shown {
            self.segments.shown = prompt;
            cx.notify();
        }
    }

    fn skip_segment(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(end) = self.segments.known.skip(index) else { return };
        let start = self.content.as_ref().map_or(end, |content| content.screen.playback.position());
        self.move_to(end, cx);
        self.breaks.on_skip(start, end);
    }

    fn undo_skip(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(start) = self.segments.known.undo(index) else { return };
        self.seek(start, cx);
        self.set_playing(true, cx);
    }

    pub(super) fn has_prompt(&self) -> bool {
        self.segments.shown.is_some()
    }

    pub(super) fn render_prompt(&self, right: Pixels, bottom: Pixels, cx: &Context<Self>) -> Option<Div> {
        let prompt = self.segments.shown.filter(|_| matches!(self.stage, Stage::Video))?;
        let (Prompt::Skip(index) | Prompt::Undo(index)) = prompt;
        let mark = self.segments.known.marks().get(index)?;
        let up = self.controls.value();
        let (lift, side) = (ABOVE_BAR + (above(self.is_full()) - ABOVE_BAR) * up, SIDE + (BESIDE_FULL - SIDE) * up);
        let row = div()
            .occlude()
            .h(px(around(HEIGHT, 14.0)))
            .flex()
            .items_center()
            .rounded_full()
            .bg(black(0.7))
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM);
        let row = match prompt {
            Prompt::Skip(_) => row.child(
                div()
                    .id("skip-segment")
                    .role(Role::Button)
                    .aria_label(mark.skip_label.clone())
                    .h_full()
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_full()
                    .lights_up_in(white(1.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.asked.on_press();
                        this.skip_segment(index, cx);
                    }))
                    .child(mark.skip_label.clone())
                    .child(Icon::Next.view(20.0, white(1.0))),
            ),
            Prompt::Undo(_) => row.pl_4().child(mark.skipped_label.clone()).child(
                div()
                    .id("undo-skip")
                    .role(Role::Button)
                    .aria_label("Undo")
                    .h_full()
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .lights_up_in(white(1.0))
                    .text_color(self.dark.link)
                    .on_click(cx.listener(move |this, _, _, cx| this.undo_skip(index, cx)))
                    .child("Undo"),
            ),
        };
        Some(div().absolute().right(right + px(side)).bottom(bottom + px(lift)).child(row))
    }
}
