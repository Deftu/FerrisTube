use gpui::prelude::*;
use gpui::{
    AnimationExt, AnimationPhase, AnyElement, Div, ElementId, FontWeight, Hsla, Rgba, SharedString, SpringAnimation,
    Stateful, linear_color_stop, linear_gradient, px, rgba,
};

use crate::form::{GLIDE, focusable};
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub const BUTTON: f32 = 40.0;
pub const BUTTON_ICON: f32 = 24.0;
const PADDING: f32 = 16.0;
const RING: f32 = 2.0;
const GAP: f32 = 6.0;
const SHINE: u32 = 0xffffff14;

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

pub fn round(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let label = label.into();
    pill(id, theme)
        .w(px(BUTTON))
        .p_0()
        .justify_center()
        .aria_label(label.clone())
        .tooltip(tooltip(label))
        .child(icon.view(BUTTON_ICON, theme.text))
}

fn shape(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    focusable(id, theme)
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

// Of a chip that filters what is below it. They fade over when another one is chosen. Chips side by side with the same
// `index` would share one animation, which never ends then.
pub fn chip_colors(chip: Stateful<Div>, index: usize, is_selected: bool, theme: &Theme) -> AnyElement {
    let (background, text) = ([theme.chip, theme.inverse], [theme.text, theme.inverse_text]);
    let spring = SpringAnimation::new(GLIDE).to(AnimationPhase::from(is_selected));
    let colors = move |chip: Stateful<Div>, phase: AnimationPhase| {
        let between = |[from, to]: [Rgba; 2]| phase.interpolate_clamped(from, to);
        chip.bg(between(background)).text_color(between(text))
    };
    chip.with_spring(("chip-colors", index), spring, colors).into_any_element()
}
