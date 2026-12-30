use std::rc::Rc;

use ferristube_wasm::TextStyle;
use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, ObjectFit, SharedString, Stateful, div, img, px, relative, transparent_black, uniform_list,
};

use super::UserExtensions;
use super::views::{Act, PartView, RowView};
use crate::form::focusable;
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

// More rows than this scroll in a list of their own, which only draws the ones on screen.
const FREE_ROWS: usize = 12;
const LIST_ROWS: f32 = 8.0;
const ROW: f32 = 36.0;
const SMALL_ROW: f32 = 26.0;
const PICTURE: f32 = 160.0;
const SMALL_PICTURE: f32 = 64.0;

// Whose card or spot it is.
#[derive(Clone)]
pub struct Source {
    pub extension: SharedString,
    pub id: SharedString,
}

#[derive(Clone, Copy)]
pub struct PartStyle<'a> {
    pub theme: &'a Theme,
    // On the video, where there is little room.
    pub is_small: bool,
}

pub fn render_parts(source: &Source, parts: &[PartView], style: PartStyle) -> Div {
    let parts = parts.iter().enumerate().map(|(index, part)| render_part(source, index, part, style));
    div().w_full().flex().flex_col().gap(px(if style.is_small { 4.0 } else { 8.0 })).children(parts)
}

fn render_part(source: &Source, index: usize, part: &PartView, style: PartStyle) -> Div {
    let PartStyle { theme, is_small } = style;
    match part {
        PartView::Text { text, style } => div()
            .map(|line| match style {
                TextStyle::Normal => line,
                TextStyle::Strong => line.font_weight(FontWeight::MEDIUM),
                TextStyle::Quiet => line.text_color(theme.text_secondary),
            })
            .child(text.clone()),
        // Its height is fixed, so that nothing moves when it has loaded. The picture has no width of its own, because it
        // keeps its shape and would get as high as the card is wide.
        PartView::Picture { image, description } => {
            let height = px(if is_small { SMALL_PICTURE } else { PICTURE });
            div().w_full().child(
                div()
                    .id(("picture", index))
                    .w_full()
                    .h(height)
                    .flex()
                    .justify_center()
                    .overflow_hidden()
                    .aria_label(description.clone())
                    .child(img(image.clone()).h(height).max_w_full().object_fit(ObjectFit::Contain)),
            )
        }
        PartView::Rows(rows) if rows.len() > FREE_ROWS => {
            let (rows, source, theme) = (rows.clone(), source.clone(), theme.clone());
            let count = rows.len();
            let list = uniform_list(("rows", index), count, move |range, _, _| {
                let style = PartStyle { theme: &theme, is_small };
                let row = |place: usize| Some(render_row(&source, place, rows.get(place)?, style));
                range.filter_map(row).collect()
            });
            div().w_full().child(list.w_full().h(px(LIST_ROWS * if is_small { SMALL_ROW } else { ROW })))
        }
        PartView::Rows(rows) => {
            let rows = rows.iter().enumerate().map(|(place, row)| render_row(source, place, row, style));
            div().w_full().child(div().id(("rows", index)).w_full().flex().flex_col().children(rows))
        }
        PartView::Progress { label, value } => {
            let track = div().w_full().h(px(4.0)).rounded_full().bg(theme.chip_hover);
            let fill = value.map(|value| div().h_full().w(relative(value)).rounded_full().bg(theme.text));
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1()
                .when(!label.is_empty(), |view| view.child(div().truncate().child(label.clone())))
                .child(track.children(fill))
        }
        PartView::Button { label, act, is_link } => {
            let button = focusable(("button", index), theme)
                .max_w_full()
                .flex()
                .items_center()
                .gap_1()
                .font_weight(FontWeight::MEDIUM)
                .child(div().min_w_0().truncate().child(label.clone()))
                .children(act.site().map(|_| Icon::External.view(14.0, theme.text)));
            let button = if *is_link {
                button.rounded(px(4.0)).text_color(theme.link).hover(|style| style.underline())
            } else {
                let hover = theme.chip_hover;
                button
                    .h(px(if is_small { 26.0 } else { 32.0 }))
                    .px_3()
                    .rounded_full()
                    .bg(theme.chip)
                    .hover(move |style| style.bg(hover))
            };
            // Where it leads is always there to read, and not only in a tooltip.
            let site = act.site().map(|site| {
                div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text_secondary).child(site.clone())
            });
            div().w_full().flex().items_center().gap_2().child(pressing(button, source, act)).children(site)
        }
    }
}

fn render_row(source: &Source, place: usize, row: &RowView, style: PartStyle) -> Stateful<Div> {
    let PartStyle { theme, is_small } = style;
    let hover = theme.chip;
    let base = match &row.act {
        Some(_) => focusable(("row", place), theme).hover(move |style| style.bg(hover)),
        None => div().id(("row", place)).border_2().border_color(transparent_black()),
    };
    let base = base
        .w_full()
        .h(px(if is_small { SMALL_ROW } else { ROW }))
        .px_1()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(6.0))
        .when(row.is_current, |base| base.bg(theme.chip).font_weight(FontWeight::MEDIUM))
        .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
        .children(row.detail.clone().map(|detail| {
            div().flex_none().max_w(relative(0.5)).truncate().text_color(theme.text_secondary).child(detail)
        }));
    match &row.act {
        Some(act) => {
            let base = match act.site() {
                Some(site) => {
                    base.child(Icon::External.view(14.0, theme.text_secondary)).tooltip(tooltip(site.clone()))
                }
                None => base,
            };
            pressing(base, source, act)
        }
        None => base,
    }
}

fn pressing(button: Stateful<Div>, source: &Source, act: &Act) -> Stateful<Div> {
    let press = Rc::new((source.clone(), act.clone()));
    button.on_click(move |_, _, cx: &mut App| {
        cx.stop_propagation();
        let press = press.clone();
        UserExtensions::of(cx).update(cx, |extensions, cx| extensions.act(&press.0, &press.1, cx));
    })
}
