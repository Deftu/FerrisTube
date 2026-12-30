use ferristube_ui::Ballot;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Hsla, ObjectFit, Role, Stateful, div, img, px, relative, rgb};

use super::{PostCard, SIDE, deed};

// Guessed, except for the colors, which are the website's.
const CHOICE: f32 = 44.0;
const RADIUS: f32 = 8.0;
const RING: f32 = 20.0;
const PICTURE: f32 = 64.0;
const RIGHT: u32 = 0x2ba640;
const WRONG: u32 = 0xff4e45;

impl PostCard {
    pub(super) fn render_poll(&self, ballot: &Ballot, theme: &Theme, cx: &Context<Self>) -> Div {
        let choices = (0..ballot.choices.len()).filter_map(|index| Self::render_choice(ballot, index, theme, cx));
        div()
            .px(px(SIDE))
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .children(choices)
            .children(ballot.explanation().map(|text| div().p_3().rounded(px(RADIUS)).bg(theme.chip).child(text)))
            .children(ballot.votes.clone().map(|votes| {
                div().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(votes)
            }))
    }

    fn render_choice(ballot: &Ballot, index: usize, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let choice = ballot.choices.get(index)?;
        let is_chosen = ballot.chosen.get() == Some(index);
        let (share, verdict) = (ballot.share(index), ballot.verdict(index));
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
        let picture = choice.picture.clone().map(|picture| {
            let picture = img(picture).size_full().aspect_square().rounded(px(4.0)).object_fit(ObjectFit::Cover);
            div().size(px(PICTURE)).flex_none().rounded(px(4.0)).bg(theme.chip).child(picture)
        });
        let percent = share.and_then(|share| share.label.clone());
        let row = div()
            .id(("choice", index))
            .role(Role::Button)
            .aria_label(choice.text.clone())
            .aria_selected(is_chosen)
            .relative()
            .w_full()
            .min_h(px(CHOICE))
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(mark.unwrap_or(theme.outline.into()))
            .children(bar)
            .child(sign)
            .children(picture)
            .child(div().flex_1().min_w_0().child(choice.text.clone()))
            .children(percent.map(|percent| div().flex_none().font_weight(FontWeight::MEDIUM).child(percent)));
        let pressed = theme.chip;
        Some(row.when(!ballot.is_settled(), |row| {
            row.active(move |row| row.bg(pressed)).on_click(deed(cx, move |this, cx| this.vote(index, cx)))
        }))
    }
}
