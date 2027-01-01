use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    Context, Div, ElementId, FontWeight, KeyDownEvent, SharedString, Stateful, div, px, relative, rgb,
    transparent_black,
};

use super::menu::{Menu, go_to, heading};
use super::view::PlayerView;
use crate::slider::{Slide, slide_area};
use crate::theme::white;

const SLOWEST: f64 = 0.25;
const FASTEST: f64 = 2.0;
const STEP: f64 = 0.05;
// The website has another one between the last two where the player is wide enough.
const PRESETS: [f64; 4] = [1.0, 1.25, 1.5, 2.0];
const CHIP: f32 = 53.0;
const TRACK: f32 = 4.0;
const THUMB: f32 = 16.0;

impl PlayerView {
    pub(super) fn speed_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let mut items = vec![heading(word(Word::Speed, cx)).on_click(cx.listener(go_to(Menu::Main)))];
        items.push(self.render_speed_panel(cx));
        items.extend(self.render_channel_speed(cx));
        items
    }

    fn slide_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        // Whole steps, without what adding fractions leaves behind.
        let speed = (((speed / STEP).round() * STEP * 100.0).round() / 100.0).clamp(SLOWEST, FASTEST);
        if self.speed != speed {
            self.set_speed(speed, cx);
        }
    }

    fn render_speed_panel(&self, cx: &Context<Self>) -> Stateful<Div> {
        let speed = self.speed;
        let step = |id, sign: &'static str, name: &'static str, step: f64| {
            chip(id).w(px(32.0)).text_size(px(24.0)).aria_label(name).child(sign).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.slide_speed(speed + step, cx);
                },
            ))
        };
        let presets = PRESETS.into_iter().enumerate().map(|(index, preset)| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    chip(("preset", index))
                        .w(px(CHIP))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(preset_label(preset))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.slide_speed(preset, cx);
                        })),
                )
                .when(preset == 1.0, |preset| {
                    preset.child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(10.0))
                            .line_height(px(14.0))
                            .text_color(white(0.7))
                            .child("Normal"),
                    )
                })
        });
        div()
            .id("speed-panel")
            .flex()
            .flex_none()
            .flex_col()
            .px_2()
            .pt_4()
            .pb_2()
            .child(
                div()
                    .mb_4()
                    .flex()
                    .justify_center()
                    .text_size(px(18.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::BLACK)
                    .child(format!("{speed:.2}x")),
            )
            .child(
                div()
                    .mb_6()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(step("slower", "−", "Slower", -STEP))
                    .child(self.render_speed_slider(cx))
                    .child(step("faster", "+", "Faster", STEP)),
            )
            .child(div().flex().items_start().justify_between().children(presets))
    }

    fn render_speed_slider(&self, cx: &Context<Self>) -> Stateful<Div> {
        let speed = self.speed;
        let fraction = ((speed - SLOWEST) / (FASTEST - SLOWEST)).clamp(0.0, 1.0) as f32;
        let this = cx.weak_entity();
        div()
            .id("speed-slider")
            .tab_index(0)
            .relative()
            .flex_1()
            .h(px(32.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .rounded(px(8.0))
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|style| style.border_color(white(1.0)))
            .child(
                div()
                    .w_full()
                    .h(px(TRACK))
                    .rounded_full()
                    .bg(rgb(0x666666))
                    .child(div().h_full().w(relative(fraction)).rounded_full().bg(white(1.0))),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(fraction))
                    .ml(px(-THUMB / 2.0))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(white(1.0)),
            )
            .child(slide_area(self.is_speed_dragged, false, move |slide, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    let (fraction, is_dragged) = match slide {
                        Slide::Start(fraction) | Slide::Move(fraction) => (fraction, true),
                        Slide::End(fraction) => (fraction, false),
                        Slide::Hover(_) | Slide::Leave => return,
                    };
                    this.is_speed_dragged = is_dragged;
                    this.slide_speed(SLOWEST + f64::from(fraction) * (FASTEST - SLOWEST), cx);
                    cx.notify();
                });
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let step = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "left" | "down" => -STEP,
                    "right" | "up" => STEP,
                    _ => return,
                };
                cx.stop_propagation();
                this.slide_speed(speed + step, cx);
            }))
    }
}

pub(super) fn chip(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .h(px(32.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|style| style.border_color(white(1.0)))
        .bg(white(0.1))
        .hover(|style| style.bg(white(0.2)))
        .active(|style| style.bg(white(0.3)))
        .cursor_pointer()
}

// "1.0" and "2.0", but "1.25".
fn preset_label(speed: f64) -> SharedString {
    if speed.fract() == 0.0 { format!("{speed:.1}").into() } else { speed.to_string().into() }
}
