use ferristube_enhancer::Filters;
use ferristube_gpui_sys::Filter;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{App, Context, Div, KeyDownEvent, SharedString, Stateful, div, px, relative, rgb, transparent_black};

use super::menu::{Menu, go_to, heading};
use super::speed_menu::chip;
use super::view::PlayerView;
use crate::extensions::hides;
use crate::saved_playback::{PICTURE, PicturePart};
use crate::settings::Settings;
use crate::slider::{Slide, slide_area};
use crate::theme::white;

// Of the menu's 100%. The shader can do more than looks good.
const SHARPEST: f32 = 2.0;
const STEP: f32 = 0.05;
const ROW: f32 = 40.0;
const NAME: f32 = 72.0;
const NUMBER: f32 = 40.0;
const TRACK: f32 = 4.0;
const THUMB: f32 = 14.0;

// Brightness and the like, for the video that is open.
#[derive(Default)]
pub struct PictureLook {
    filters: Filters,
    // What every video starts with.
    usual: Filters,
    dragged: Option<usize>,
}

impl PictureLook {
    pub fn is_dragged(&self) -> bool {
        self.dragged.is_some()
    }

    pub fn let_go(&mut self) {
        self.dragged = None;
    }
}

impl PlayerView {
    pub(super) fn filter(&self) -> Filter {
        let Filters { brightness, contrast, saturation, sharpness } = self.picture.filters;
        Filter { brightness, contrast, saturation, sharpness: sharpness * SHARPEST }
    }

    // For another video.
    pub(super) fn reset_picture(&mut self, cx: &mut Context<Self>) {
        self.picture.usual = cx.global::<Settings>().playback.picture;
        self.change_picture(self.picture.usual, cx);
    }

    pub(super) fn follow_picture(&mut self, cx: &mut Context<Self>) {
        let usual = cx.global::<Settings>().playback.picture;
        let was_usual = self.picture.filters == self.picture.usual;
        self.picture.usual = usual;
        // Without the menu, there is no way back from another one.
        if was_usual || hides(Part::PictureMenu, cx) {
            self.change_picture(usual, cx);
        }
    }

    fn change_picture(&mut self, filters: Filters, cx: &mut Context<Self>) {
        if self.picture.filters == filters {
            return;
        }
        self.picture.filters = filters;
        // The light around a paused video changes along.
        self.glow.on_picture();
        self.wake(cx);
    }

    fn set_picture_part(&mut self, part: &PicturePart, value: f32, cx: &mut Context<Self>) {
        let mut filters = self.picture.filters;
        let (least, most) = part.range;
        *(part.value)(&mut filters) = Filters::round(value).clamp(least, most);
        self.change_picture(filters, cx);
        cx.notify();
    }

    fn use_picture_for_all(&mut self, cx: &mut Context<Self>) {
        self.picture.usual = self.picture.filters;
        cx.global_mut::<Settings>().playback.picture = self.picture.filters;
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn picture_label(&self) -> SharedString {
        if self.picture.filters == Filters::default() { "Original".into() } else { "Changed".into() }
    }

    pub(super) fn picture_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let (filters, usual) = (self.picture.filters, self.picture.usual);
        let (is_neutral, is_usual) = (filters == Filters::default(), filters == usual);
        let is_dragged = self.picture.is_dragged();
        let mut items = vec![heading("Picture").on_click(cx.listener(go_to(Menu::Main)))];
        items.extend(PICTURE.iter().enumerate().map(|(index, part)| self.render_picture_part(index, part, cx)));
        let button = |id: &'static str, label: &'static str, is_idle: bool| {
            chip(id)
                .px_3()
                .text_size(px(12.0))
                .child(label)
                .when(is_idle, |button| button.opacity(0.5).cursor_default())
        };
        let buttons = div()
            .id("picture-buttons")
            .flex()
            .flex_none()
            .justify_end()
            .gap_2()
            .px_2()
            .py_2()
            .child(button("reset-picture", "Reset", is_neutral).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.change_picture(Filters::default(), cx);
            })))
            .child(
                button(
                    "picture-for-all",
                    if is_usual { "Used for all videos" } else { "Use for all videos" },
                    is_usual,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.use_picture_for_all(cx);
                })),
            );
        items.push(buttons);
        // Only the slider that moves stays, so that nothing else lies over the picture it changes.
        let shown = self.picture.dragged.map(|index| index + 1);
        items
            .into_iter()
            .enumerate()
            .map(|(index, item)| item.when(is_dragged && shown != Some(index), |item| item.opacity(0.0)))
            .collect()
    }

    fn render_picture_part(&self, index: usize, part: &'static PicturePart, cx: &Context<Self>) -> Stateful<Div> {
        let (least, most) = part.range;
        let value = *(part.value)(&mut self.picture.filters.clone());
        let fraction = ((value - least) / (most - least)).clamp(0.0, 1.0);
        let is_dragged = self.picture.dragged == Some(index);
        let this = cx.weak_entity();
        let slider = div()
            .relative()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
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
            .child(slide_area(is_dragged, false, move |slide, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    let (fraction, dragged) = match slide {
                        Slide::Start(fraction) | Slide::Move(fraction) => (fraction, Some(index)),
                        Slide::End(fraction) => (fraction, None),
                        Slide::Hover(_) | Slide::Leave => return,
                    };
                    this.picture.dragged = dragged;
                    this.set_picture_part(part, least + fraction * (most - least), cx);
                });
            }));
        div()
            .id(part.id)
            .tab_index(0)
            .aria_label(part.name)
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(ROW))
            .px(px(6.0))
            .rounded(px(8.0))
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|style| style.border_color(white(1.0)))
            .cursor_pointer()
            .when(is_dragged, |row| row.bg(self.backdrop(0.6)))
            .child(div().w(px(NAME)).flex_none().child(part.name))
            .child(slider)
            .child(
                div()
                    .w(px(NUMBER))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .child(format!("{:.0}%", value * 100.0)),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let step = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "left" | "down" => -STEP,
                    "right" | "up" => STEP,
                    _ => return,
                };
                cx.stop_propagation();
                this.set_picture_part(part, value + step, cx);
            }))
    }
}

pub(super) fn is_offered(cx: &App) -> bool {
    !hides(Part::PictureMenu, cx)
}
