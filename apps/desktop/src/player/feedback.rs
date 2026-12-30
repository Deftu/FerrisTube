use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{Div, FontWeight, SharedString, Transformation, div, px, relative, size};

use super::layout::Layout;
use crate::icons::Icon;
use crate::motion::{APPEAR, JUMP, SLIDE, progress};
use crate::theme::{black, white};

const BEZEL_TIME: Duration = Duration::from_secs(1);
const BEZEL_GROWTH: f32 = 1.33;
const JUMP_FADE: Duration = Duration::from_millis(200);
const JUMP_TIME: Duration = Duration::from_millis(1400);
const ARROW_TIME: Duration = Duration::from_millis(400);
const ARROW_WAY: f32 = 20.0;
const BUMP_TIME: Duration = Duration::from_millis(184);
const MESSAGE_TIME: Duration = Duration::from_millis(1400);

// What briefly shows over the video after a key or a click.
#[derive(Default)]
pub struct Feedback {
    bezel: Option<Bezel>,
    jump: Option<Jump>,
    message: Option<(SharedString, Instant)>,
}

struct Bezel {
    icon: Icon,
    text: Option<SharedString>,
    since: Instant,
}

struct Jump {
    is_forward: bool,
    seconds: u32,
    text: SharedString,
    since: Instant,
    // Pressing the key again adds up, and keeps it on screen for longer.
    last: Instant,
}

impl Feedback {
    pub fn show(&mut self, icon: Icon, text: Option<SharedString>) {
        self.bezel = Some(Bezel { icon, text, since: Instant::now() });
    }

    pub fn hide_bezel(&mut self) {
        self.bezel = None;
    }

    pub fn show_message(&mut self, text: SharedString) {
        self.jump = None;
        self.message = Some((text, Instant::now()));
    }

    pub fn jump(&mut self, is_forward: bool, seconds: u32, reaches_start: bool) {
        self.message = None;
        let now = Instant::now();
        let running = self.jump.take().filter(|jump| jump.is_forward == is_forward && !jump.is_over());
        let total = running.as_ref().filter(|_| !reaches_start).map_or(0, |jump| jump.seconds) + seconds;
        let sign = if is_forward { '+' } else { '\u{2212}' };
        self.jump = Some(Jump {
            is_forward,
            seconds: total,
            text: format!("{sign} {total}").into(),
            since: running.map_or(now, |jump| jump.since),
            last: now,
        });
    }

    // Forgets what has faded out, and says whether something is still moving.
    pub fn is_running(&mut self) -> bool {
        self.bezel.take_if(|bezel| bezel.since.elapsed() >= BEZEL_TIME);
        self.jump.take_if(|jump| jump.is_over());
        self.message.take_if(|(_, since)| since.elapsed() >= MESSAGE_TIME);
        self.bezel.is_some() || self.jump.is_some() || self.message.is_some()
    }

    // Without the icons, only the words show.
    pub fn view(&self, layout: &Layout, has_icons: bool) -> impl IntoElement + use<> {
        div()
            .absolute()
            .inset_0()
            .children(self.bezel.as_ref().map(|bezel| bezel.view(layout, has_icons)))
            .children(self.jump.as_ref().filter(|_| has_icons).map(Jump::view))
            .children(self.message.as_ref().map(|(text, since)| {
                let time = progress(*since, MESSAGE_TIME);
                let opacity = SLIDE.at((time / 0.3).min(1.0)).min(1.0 - SLIDE.at(((time - 0.7) / 0.3).max(0.0)));
                centered().child(
                    div()
                        .px_4()
                        .py_2()
                        .max_w(relative(0.7))
                        .truncate()
                        .rounded(px(3.0))
                        .bg(black(0.6))
                        .opacity(opacity)
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .child(text.clone()),
                )
            }))
    }
}

impl Bezel {
    fn view(&self, layout: &Layout, has_icon: bool) -> Div {
        // Grows for a quarter of the time, stays for a half, and shrinks for a quarter.
        let time = progress(self.since, BEZEL_TIME);
        let shown = SLIDE.at((time * 4.0).min(1.0)).min(1.0 - SLIDE.at((time * 4.0 - 3.0).max(0.0)));
        let scale = 1.0 + (BEZEL_GROWTH - 1.0) * shown;
        let icon = layout.bezel * 9.0 / 13.0;
        let icon_scale = scale / BEZEL_GROWTH;
        let circle = has_icon.then(|| {
            div()
                .size(px(layout.bezel * scale))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(black(0.6))
                .child(
                    // Scaling the picture down keeps it from being drawn again for each size.
                    self.icon
                        .view(icon * BEZEL_GROWTH, white(1.0))
                        .with_transformation(Transformation::scale(size(icon_scale, icon_scale))),
                )
        });
        div().absolute().inset_0().opacity(shown).children(circle.map(|circle| centered().child(circle))).children(
            self.text.clone().map(|text| {
                div().absolute().top(relative(0.1)).left_0().right_0().flex().justify_center().child(
                    div()
                        .px(px(20.0))
                        .py(px(10.0))
                        .rounded(px(3.0))
                        .bg(black(0.6))
                        .text_size(px(layout.bezel_text))
                        .child(text),
                )
            }),
        )
    }
}

impl Jump {
    fn is_over(&self) -> bool {
        self.last.elapsed() >= JUMP_TIME
    }

    fn view(&self) -> Div {
        let left = JUMP_TIME.saturating_sub(self.last.elapsed());
        let shown = JUMP.at(progress(self.since, JUMP_FADE)).min(left.as_secs_f32() / JUMP_FADE.as_secs_f32());
        let direction = if self.is_forward { -1.0 } else { 1.0 };
        let arrow = |since: Instant| {
            let arrived = SLIDE.at(progress(since, ARROW_TIME));
            let icon = if self.is_forward { Icon::JumpForward } else { Icon::JumpBack };
            div()
                .absolute()
                .left(px(direction * ARROW_WAY * (1.0 - arrived)))
                .opacity(arrived)
                .child(icon.view(32.0, white(1.0)))
        };
        let is_repeated = self.last > self.since;
        let arrows = div()
            .relative()
            .size(px(32.0))
            .child(arrow(self.since))
            .when(is_repeated, |arrows| arrows.child(arrow(self.last)));
        let bump = if is_repeated { progress(self.last, BUMP_TIME) } else { 1.0 };
        let scale = 0.9 + 0.1 * APPEAR.at((bump * 2.0 - 1.0).abs());
        // Whole pixels, so that the text isn't drawn in dozens of sizes.
        let text = div()
            .min_w(px(52.0))
            .flex()
            .justify_center()
            .text_size(px((24.0 * scale).round()))
            .line_height(px(24.0))
            .font_weight(FontWeight::BOLD)
            .child(self.text.clone());
        div().absolute().top_0().bottom_0().flex().items_center().gap(px(12.0)).opacity(shown).map(|row| {
            if self.is_forward {
                row.right(px(40.0)).child(text).child(arrows)
            } else {
                row.left(px(40.0)).child(arrows).child(text)
            }
        })
    }
}

fn centered() -> Div {
    div().absolute().inset_0().flex().items_center().justify_center()
}
