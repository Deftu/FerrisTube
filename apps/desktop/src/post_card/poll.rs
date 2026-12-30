use std::rc::Rc;

use ferristube_innertube::Poll;
use ferristube_ui::Ballot;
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

pub struct PollView {
    pub ballot: Ballot,
    // For a post that only shows its start, with and without the number of votes.
    summaries: [SharedString; 2],
}

impl PollView {
    pub fn new(poll: Poll) -> Self {
        let kind = if poll.is_quiz { "Quiz" } else { "Poll" };
        let counted = poll.votes.as_ref().map_or(kind.into(), |votes| format!("{kind} • {votes}").into());
        Self { ballot: poll.into(), summaries: [counted, kind.into()] }
    }

    pub fn summary(&self, cx: &App) -> SharedString {
        self.summaries[usize::from(hides_counts(cx))].clone()
    }

    pub fn view<T: EventEmitter<PageEvent>>(&self, post: &Rc<PostCard>, theme: &Theme, cx: &Context<T>) -> Div {
        let choices = (0..self.ballot.choices.len()).map(|index| self.render_choice(index, post, theme, cx));
        let explanation = self.ballot.explanation();
        let votes = self.ballot.votes.clone().filter(|_| !hides_counts(cx));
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
        let choice = &self.ballot.choices[index];
        let is_chosen = self.ballot.chosen.get() == Some(index);
        let share = self.ballot.share(index);
        let verdict = self.ballot.verdict(index);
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
        if self.ballot.is_settled() {
            return row.cursor_default();
        }
        row.hover(move |style| style.bg(hover)).on_click(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(PageEvent::Act(Action::Post(voted.clone(), PostDeed::Vote(index))));
        }))
    }
}
