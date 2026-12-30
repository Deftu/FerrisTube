use std::cell::Cell;
use std::rc::Rc;

use ferristube_innertube::{Poll, PollChoice, PollShare};
use gpui::prelude::*;
use gpui::{
    App, Context, Div, EventEmitter, FontWeight, Hsla, ObjectFit, SharedString, Stateful, div, img, px, relative, rgb,
};

use super::{PostCard, PostDeed};
use crate::cards::hides_counts;
use crate::context_menu::Action;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::theme::Theme;

const ROW: f32 = 44.0;
const RADIUS: f32 = 8.0;
const RING: f32 = 20.0;
const PICTURE: f32 = 72.0;
const RIGHT: u32 = 0x2ba640;
const WRONG: u32 = 0xff4e45;

// The answers of a poll or a quiz, and which one this person has picked.
pub struct PollView {
    choices: Vec<Choice>,
    votes: Option<SharedString>,
    is_quiz: bool,
    // For a post that only shows its start, with and without the number of votes.
    summaries: [SharedString; 2],
    pub chosen: Cell<Option<usize>>,
}

struct Choice {
    text: SharedString,
    picture: Option<SharedString>,
    is_right: bool,
    explanation: Option<SharedString>,
    share: Share,
    share_with_yours: Share,
    choose: Option<String>,
    take_back: Option<String>,
}

struct Share {
    ratio: f32,
    label: Option<SharedString>,
}

impl From<PollShare> for Share {
    fn from(share: PollShare) -> Self {
        Self { ratio: share.ratio, label: share.label.map(Into::into) }
    }
}

impl From<PollChoice> for Choice {
    fn from(choice: PollChoice) -> Self {
        Self {
            text: choice.text.into(),
            picture: choice.picture.map(Into::into),
            is_right: choice.is_right,
            explanation: choice.explanation.map(Into::into),
            share: choice.share.into(),
            share_with_yours: choice.share_with_yours.into(),
            choose: choice.choose,
            take_back: choice.take_back,
        }
    }
}

impl PollView {
    pub fn new(poll: Poll) -> Self {
        let chosen = poll.choices.iter().position(|choice| choice.is_chosen);
        let kind = if poll.is_quiz { "Quiz" } else { "Poll" };
        let counted = poll.votes.as_ref().map_or(kind.into(), |votes| format!("{kind} • {votes}").into());
        Self {
            choices: poll.choices.into_iter().map(Into::into).collect(),
            votes: poll.votes.map(Into::into),
            is_quiz: poll.is_quiz,
            summaries: [counted, kind.into()],
            chosen: Cell::new(chosen),
        }
    }

    // An answer to a quiz stays.
    pub fn is_settled(&self) -> bool {
        self.is_quiz && self.chosen.get().is_some()
    }

    // What to tell YouTube, and what is picked then.
    pub fn vote(&self, index: usize) -> Option<(String, Option<usize>)> {
        let choice = self.choices.get(index)?;
        if self.chosen.get() == Some(index) {
            Some((choice.take_back.clone()?, None))
        } else {
            Some((choice.choose.clone()?, Some(index)))
        }
    }

    pub fn summary(&self, cx: &App) -> SharedString {
        self.summaries[usize::from(hides_counts(cx))].clone()
    }

    pub fn view<T: EventEmitter<PageEvent>>(&self, post: &Rc<PostCard>, theme: &Theme, cx: &Context<T>) -> Div {
        let choices = (0..self.choices.len()).map(|index| self.render_choice(index, post, theme, cx));
        let explanation = self.chosen.get().filter(|_| self.is_quiz).and_then(|chosen| {
            let explained = self.choices.get(chosen)?.explanation.clone();
            explained.or_else(|| self.choices.iter().find(|choice| choice.is_right)?.explanation.clone())
        });
        let votes = self.votes.clone().filter(|_| !hides_counts(cx));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .children(choices)
            .children(explanation.map(|text| div().p_3().rounded(px(RADIUS)).bg(theme.chip).child(text)))
            .children(votes.map(|votes| {
                div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(votes)
            }))
    }

    fn render_choice<T: EventEmitter<PageEvent>>(
        &self,
        index: usize,
        post: &Rc<PostCard>,
        theme: &Theme,
        cx: &Context<T>,
    ) -> Stateful<Div> {
        let choice = &self.choices[index];
        let chosen = self.chosen.get();
        let is_chosen = chosen == Some(index);
        let share = if is_chosen { &choice.share_with_yours } else { &choice.share };
        // Nobody sees how the others voted before they have.
        let share = chosen.map(|_| share);
        let verdict = (self.is_quiz && chosen.is_some()).then_some(choice.is_right);
        let mark: Option<Hsla> = match (verdict, is_chosen) {
            (Some(true), _) => Some(rgb(RIGHT).into()),
            (Some(false), true) => Some(rgb(WRONG).into()),
            (None, true) => Some(theme.text.into()),
            _ => None,
        };
        let sign = div().size(px(RING)).flex_none().flex().items_center().justify_center().rounded_full();
        let sign = match mark {
            Some(color) => {
                let icon = if verdict == Some(false) { Icon::Close } else { Icon::Check };
                sign.bg(color).child(icon.view(16.0, theme.background))
            }
            None => sign.border_2().border_color(theme.text_secondary),
        };
        let bar = share.map(|share| {
            let color = mark.filter(|_| verdict.is_some()).map_or(theme.chip_hover.into(), |color| color.opacity(0.25));
            div().absolute().left_0().top_0().bottom_0().w(relative(share.ratio)).rounded(px(RADIUS)).bg(color)
        });
        let percent = share.and_then(|share| share.label.clone()).filter(|_| !hides_counts(cx));
        let picture = choice.picture.clone().map(|picture| {
            div()
                .size(px(PICTURE))
                .flex_none()
                .rounded(px(4.0))
                .bg(theme.chip)
                .child(img(picture).size_full().aspect_square().rounded(px(4.0)).object_fit(ObjectFit::Cover))
        });
        let hover = theme.chip;
        let voted = post.clone();
        let row = focusable(("choice", index), theme)
            .relative()
            .w_full()
            .min_h(px(ROW))
            .border_1()
            .border_color(mark.unwrap_or(theme.outline.into()))
            .rounded(px(RADIUS))
            .aria_label(choice.text.clone())
            .children(bar)
            .child(
                div()
                    .relative()
                    .min_h(px(ROW - 2.0))
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(sign)
                    .children(picture)
                    .child(div().flex_1().min_w_0().child(choice.text.clone()))
                    .children(percent.map(|percent| div().flex_none().font_weight(FontWeight::MEDIUM).child(percent))),
            );
        if self.is_settled() {
            return row.cursor_default();
        }
        row.hover(move |style| style.bg(hover)).on_click(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Act(Action::Post(voted.clone(), PostDeed::Vote(index))));
        }))
    }
}
