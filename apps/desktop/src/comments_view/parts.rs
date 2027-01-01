use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Div, ElementId, FontWeight, ObjectFit, Rgba, SharedString, Stateful, Transformation, div,
    img, percentage, px, rgb, rgba,
};

use crate::icons::Icon;
use crate::theme::Theme;

// Roboto often comes without its medium weight, and would look regular there.
pub const STRONG: FontWeight = FontWeight::SEMIBOLD;
pub const HEART: u32 = 0xff0033;

// For colours that only the comments have.
pub fn shade(theme: &Theme, dark: u32, light: u32) -> Rgba {
    rgb(if is_dark(theme) { dark } else { light })
}

fn is_dark(theme: &Theme) -> bool {
    theme.background.r < 0.5
}

pub fn underline(theme: &Theme) -> Rgba {
    rgba(if is_dark(theme) { 0xffffff33 } else { 0x00000033 })
}

pub fn picture(url: Option<SharedString>, size: f32, theme: &Theme) -> Div {
    let picture = |url| img(url).size_full().rounded_full().object_fit(ObjectFit::Cover);
    div().size(px(size)).flex_none().rounded_full().bg(theme.chip).children(url.map(picture))
}

pub fn text_button(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip_hover;
    pill(id, label).cursor_pointer().hover(move |style| style.bg(hover))
}

pub fn filled_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    is_enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let button = pill(id, label);
    if !is_enabled {
        return button.bg(theme.chip).text_color(shade(theme, 0x717171, 0x909090)).cursor_default();
    }
    button.bg(theme.inverse).text_color(theme.inverse_text).cursor_pointer().hover(|style| style.opacity(0.85))
}

fn pill(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(40.0))
        .px_4()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(14.0))
        .font_weight(STRONG)
        .child(label.into())
}

pub fn spinner<I: Into<ElementId>>(id: I, size: f32, theme: &Theme) -> impl IntoElement + use<I> {
    Icon::Spinner.view(size, theme.text_secondary).with_animation(
        id,
        Animation::new(Duration::from_millis(900)).repeat(),
        |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
    )
}
