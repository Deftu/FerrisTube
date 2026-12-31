use std::cell::Cell;
use std::rc::Rc;

use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Div, Hsla, Pixels, SharedString, canvas, div, fill, is_right_to_left, linear_color_stop, linear_gradient, px,
};

// Guessed: how much of the end fades.
const FADES: Pixels = px(36.0);

// One line that fades into the page at its end if it's too long. Where that end is on the left, it gets dots instead.
pub fn fading_line(text: SharedString, theme: &Theme, cx: &App) -> Div {
    if cx.direction().is_rtl() || is_right_to_left(&text) {
        return div().truncate().child(text);
    }
    let known: Rc<Cell<Pixels>> = Rc::default();
    let width = known.clone();
    let measure = canvas(move |bounds, _, _| width.set(bounds.size.width), |_, (), _, _| {});
    let color = Hsla::from(theme.background);
    let end = canvas(
        |_, _, _| (),
        move |mut bounds, (), window, _| {
            if known.get() > bounds.size.width {
                bounds.origin.x = bounds.right() - FADES;
                bounds.size.width = FADES;
                let (from, to) = (linear_color_stop(color.opacity(0.0), 0.0), linear_color_stop(color, 1.0));
                window.paint_quad(fill(bounds, linear_gradient(90.0, from, to)));
            }
        },
    );
    div()
        .relative()
        .w_full()
        .flex()
        .overflow_hidden()
        .child(div().relative().flex_none().whitespace_nowrap().child(text).child(measure.absolute().inset_0()))
        .child(end.absolute().inset_0())
}
