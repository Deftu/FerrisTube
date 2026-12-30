use gpui::prelude::*;
use gpui::{AnyView, App, Context, SharedString, Window, div, px};

use crate::motion::fade_in;
use crate::theme::{black, white};

const WIDEST: f32 = 300.0;

struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tooltip = div()
            .max_w(px(WIDEST))
            .px_2()
            .py_1()
            .rounded(px(4.0))
            .bg(black(0.8))
            .text_color(white(1.0))
            .text_size(px(12.0))
            .child(self.0.clone());
        fade_in(tooltip, "fade")
    }
}

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}
