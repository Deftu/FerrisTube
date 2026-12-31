use std::rc::Rc;

use crate::letters::Grows;
use crate::press::Touchable;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Role, ScrollHandle, SharedString, Stateful, Window, div, px};

pub const CHIPS: f32 = 48.0;
const CHIP: f32 = 32.0;
const SIDE: f32 = 12.0;

// One line of them, which goes on past the edge.
pub fn chips(
    names: impl Iterator<Item = SharedString>,
    chosen: usize,
    scroll: &ScrollHandle,
    theme: &Theme,
    on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_choose = Rc::new(on_choose);
    let chips = names.enumerate().map(|(index, name)| {
        let on_choose = on_choose.clone();
        let is_chosen = index == chosen;
        let (background, text) = if is_chosen { (theme.inverse, theme.inverse_text) } else { (theme.chip, theme.text) };
        let label = name.clone();
        let chip = div()
            .id("chip")
            .tall(CHIP)
            .px(px(SIDE))
            .flex()
            .items_center()
            .rounded(px(8.0))
            .bg(background)
            .text_color(text)
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .when(!is_chosen, |chip| chip.lights_up(theme))
            .child(name);
        // A finger can miss the chip, but not the row.
        div()
            .id(index)
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(is_chosen)
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .on_click(move |_, window, cx| on_choose(index, window, cx))
            .child(chip)
    });
    div()
        .id("chips")
        .tall(CHIPS)
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .px(px(SIDE))
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(scroll)
        .children(chips.collect::<Vec<_>>())
}
