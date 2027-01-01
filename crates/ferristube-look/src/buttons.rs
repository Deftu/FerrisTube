use gpui::prelude::*;
use gpui::{
    Div, ElementId, FontWeight, Hsla, Role, Stateful, div, linear_color_stop, linear_gradient, px, rgba,
    transparent_black,
};

use crate::icons::Icon;
use crate::theme::Theme;

pub const BUTTON: f32 = 40.0;
const PADDING: f32 = 16.0;
const RING: f32 = 2.0;
const GAP: f32 = 6.0;
const SHINE: u32 = 0xffffff14;

// The base of a control that can be reached with Tab.
pub fn focusable(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let ring = theme.text;
    div()
        .id(id)
        .flex_none()
        .tab_index(0)
        .cursor_pointer()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(move |style| style.border_color(ring))
}

pub fn pill(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    tinted(id, theme.chip, theme.chip_hover, theme)
}

pub fn tinted(id: impl Into<ElementId>, fill: impl Into<Hsla>, hover: impl Into<Hsla>, theme: &Theme) -> Stateful<Div> {
    let (hover, pressed) = (hover.into(), theme.text.opacity(0.3));
    shape(id, theme).bg(fill.into()).hover(move |style| style.bg(hover)).active(move |style| style.bg(pressed))
}

pub fn idle_pill(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    shape(id, theme).bg(theme.chip).opacity(0.5).cursor_default()
}

pub fn plain(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    shape(id, theme).hover(move |style| style.bg(hover))
}

pub fn outlined(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    shape(id, theme).border_1().px(px(PADDING - 1.0)).border_color(theme.outline).hover(move |style| style.bg(hover))
}

pub fn strong(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let top = theme.inverse.blend(rgba(SHINE));
    let wash = linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(theme.inverse, 1.0));
    let ring = theme.link;
    shape(id, theme)
        .bg(wash)
        .focus_visible(move |style| style.border_color(ring))
        .text_color(theme.inverse_text)
        .hover(|style| style.opacity(0.9))
        .active(|style| style.opacity(0.75))
}

fn shape(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    focusable(id, theme)
        .role(Role::Button)
        .h(px(BUTTON))
        .flex_none()
        .px(px(PADDING - RING))
        .flex()
        .items_center()
        .gap(px(GAP))
        .rounded_full()
        .text_color(theme.text)
        .text_size(px(14.0))
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
}

// Only the picture, for a row that is a checkbox as a whole.
pub fn tick_mark(size: f32, is_on: bool, theme: &Theme) -> Div {
    let mark = div().size(px(size)).flex_none().flex().items_center().justify_center().rounded(px(3.0)).border_2();
    if is_on {
        mark.bg(theme.link).border_color(theme.link).child(Icon::Check.view(size - 2.0, theme.background))
    } else {
        mark.border_color(theme.text_secondary)
    }
}
