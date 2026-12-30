use std::sync::Arc;

use ferristube_innertube::{ChatPin, ChatPoll};
use gpui::prelude::*;
use gpui::{Div, FontWeight, ObjectFit, SharedString, div, img, px, relative};

use super::line::Line;
use super::paint::Paint;
use super::row::Row;
use crate::icons::Icon;
use crate::rich_text::OnOpen;
use crate::theme::Theme;

const RADIUS: f32 = 8.0;
const SMALL: f32 = 12.0;
const PICTURE: f32 = 40.0;
const CLOSED: f32 = 56.0;

pub struct Pinned {
    headline: Option<Line>,
    row: Row,
    pub is_open: bool,
}

pub struct Poll {
    question: SharedString,
    detail: SharedString,
    picture: Option<SharedString>,
    choices: Vec<Choice>,
    pub is_open: bool,
}

struct Choice {
    text: SharedString,
    share: Option<f32>,
    percentage: SharedString,
    is_selected: bool,
}

impl Pinned {
    pub fn new(pin: &ChatPin, paint: &Paint) -> Self {
        let color = paint.theme.text_secondary.into();
        let headline = pin.headline.as_ref().map(|headline| {
            let disguised = paint.disguise_text(headline);
            Line::plain(disguised.as_ref().unwrap_or(headline), color)
        });
        Self { headline, row: Row::of(Arc::new(pin.item.clone()), paint), is_open: false }
    }

    pub fn view(&self, theme: &Theme, on_open: &OnOpen) -> Div {
        let headline = self.headline.as_ref().map(|headline| headline.view("pin-headline", on_open).flex_1().min_w_0());
        let message = div().w_full().overflow_hidden().child(self.row.view(usize::MAX, theme, on_open));
        div()
            .w_full()
            .pt_2()
            .child(
                div()
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(SMALL))
                    .text_color(theme.text_secondary)
                    .child(Icon::Pin.view(16.0, theme.text_secondary))
                    .children(headline)
                    .child(if self.is_open { Icon::ExpandLess } else { Icon::ExpandMore }.view(20.0, theme.text)),
            )
            .child(message.when(!self.is_open, |message| message.max_h(px(CLOSED))))
            .pb_1()
    }
}

impl From<&ChatPoll> for Poll {
    fn from(poll: &ChatPoll) -> Self {
        let choices = poll.choices.iter().map(|choice| Choice {
            text: choice.text.clone().into(),
            share: choice.share.map(|share| share.clamp(0.0, 1.0) as f32),
            percentage: choice.percentage.clone().unwrap_or_default().into(),
            is_selected: choice.is_selected,
        });
        Self {
            question: poll.question.clone().unwrap_or_default().into(),
            detail: poll.detail.clone().unwrap_or_default().into(),
            picture: poll.picture.clone().map(Into::into),
            choices: choices.collect(),
            is_open: true,
        }
    }
}

impl Poll {
    pub fn view(&self, theme: &Theme) -> Div {
        let picture = self
            .picture
            .clone()
            .map(|picture| img(picture).flex_none().size(px(PICTURE)).rounded_full().object_fit(ObjectFit::Cover));
        let choices = self.choices.iter().map(|choice| {
            let line = if choice.is_selected { theme.text } else { theme.outline };
            div()
                .relative()
                .w_full()
                .min_h(px(32.0))
                .px_3()
                .py_1()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(RADIUS))
                .border_1()
                .border_color(line)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .rounded(px(RADIUS - 1.0))
                        .w(relative(choice.share.unwrap_or(0.0)))
                        .bg(theme.chip_hover),
                )
                .child(div().relative().flex_1().min_w_0().child(choice.text.clone()))
                .child(div().relative().flex_none().font_weight(FontWeight::MEDIUM).child(choice.percentage.clone()))
        });
        div()
            .w_full()
            .px_4()
            .py_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .children(picture)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div().text_size(px(SMALL)).text_color(theme.text_secondary).child(self.detail.clone()),
                            )
                            .child(
                                div().text_size(px(14.0)).font_weight(FontWeight::MEDIUM).child(self.question.clone()),
                            ),
                    )
                    .child(if self.is_open { Icon::ExpandLess } else { Icon::ExpandMore }.view(20.0, theme.text)),
            )
            .when(self.is_open, |poll| poll.children(choices))
    }
}
