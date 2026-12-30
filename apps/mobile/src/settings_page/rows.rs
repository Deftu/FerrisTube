use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Div, ElementId, FontWeight, Role, SharedString, Stateful, Toggled, div, px, white};

pub const SIDE: f32 = 16.0;
// All guessed.
const ROW: f32 = 52.0;
const SWITCH: (f32, f32) = (40.0, 24.0);
const KNOB: f32 = 18.0;
pub const OFF: f32 = 0.4;

pub fn heading(text: &'static str, theme: &Theme) -> Div {
    div()
        .px(px(SIDE))
        .pt_6()
        .pb_1()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_secondary)
        .child(text)
}

pub fn row(id: impl Into<ElementId>, name: SharedString, note: Option<&'static str>, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip;
    let note =
        note.map(|note| div().text_size(px(13.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(note));
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .w_full()
        .min_h(px(ROW))
        .px(px(SIDE))
        .py_2()
        .flex()
        .items_center()
        .gap_4()
        .active(move |row| row.bg(pressed))
        .child(
            div().flex_1().min_w_0().child(div().text_size(px(16.0)).line_height(px(22.0)).child(name)).children(note),
        )
}

// What it's set to, or where it leads.
pub fn value(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex_none()
        .max_w(px(180.0))
        .truncate()
        .text_size(px(14.0))
        .text_color(theme.text_secondary)
        .child(text.into())
}

pub fn leads(row: Stateful<Div>, theme: &Theme) -> Stateful<Div> {
    row.child(Icon::Forward.view(20.0, theme.text_secondary))
}

pub fn switch_row(
    id: impl Into<ElementId>,
    name: SharedString,
    note: Option<&'static str>,
    is_on: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let (track, knob) = if is_on { (theme.link, white()) } else { (theme.chip_hover, white()) };
    let gap = (SWITCH.1 - KNOB) / 2.0;
    let knob = div().absolute().top(px(gap)).size(px(KNOB)).rounded_full().bg(knob);
    let knob = if is_on { knob.right(px(gap)) } else { knob.left(px(gap)) };
    row(id, name, note, theme)
        .role(Role::Switch)
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        .child(div().relative().flex_none().w(px(SWITCH.0)).h(px(SWITCH.1)).rounded_full().bg(track).child(knob))
}
