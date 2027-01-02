use std::cell::Cell;
use std::rc::Rc;

use ferristube_player::Phase;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::APPEAR;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Bounds, Context, Div, FontWeight, ObjectFit, Pixels, Point, Role, Size, Stateful,
    Window, canvas, div, img, px,
};

use super::controls::{SHOW, button};
use super::over_video::Over;
use super::{Player, Stage};
use crate::letters::Grows;
use crate::tools::hides;
use crate::watch::Watch;

const ICON: f32 = 26.0;
// Guessed: the note that a card is there.
const TEASER: f32 = 32.0;
const AVATAR: f32 = 22.0;

// The channel's cards, as the player shows them.
#[derive(Default)]
pub struct Cards {
    // The teaser that is on the video now.
    pub shown: Option<usize>,
    // Followed already, so it stays away.
    followed: Option<usize>,
    // Where it was drawn.
    place: Rc<Cell<Bounds<Pixels>>>,
}

impl Player {
    fn has_cards(&self, cx: &App) -> bool {
        matches!(self.stage, Stage::Video) && !hides(Part::InfoCards, cx) && self.watch.read(cx).has_info_cards()
    }

    pub(super) fn has_teasers(&self, cx: &App) -> bool {
        self.has_cards(cx) && self.watch.read(cx).info_cards().has_teasers()
    }

    // In the row on top of the video, with the other controls.
    pub(super) fn render_cards_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let open = cx.listener(|this, _, _, cx| this.open_cards(cx));
        self.has_cards(cx).then(|| button("cards-button", Icon::Info, text::player::CARDS.get(), ICON).on_click(open))
    }

    pub(super) fn open_cards(&mut self, cx: &mut Context<Self>) {
        self.cards.followed = self.cards.shown.or(self.cards.followed);
        self.set_full_off(cx);
        self.watch.update(cx, Watch::show_info_cards);
        cx.notify();
    }

    pub(super) fn due_teaser(&self, cx: &Context<Self>) -> Option<usize> {
        // The end screen has more to say.
        if !self.shows_over_video(cx) || !self.has_teasers(cx) || self.end_screen.shown != 0 {
            return None;
        }
        let status = self.status().filter(|status| status.phase != Phase::Ended && status.error.is_none())?;
        let due = self.watch.read(cx).info_cards().teaser_at(status.position)?;
        (self.cards.followed != Some(due)).then_some(due)
    }

    pub(super) fn teaser_at(&self, at: Point<Pixels>, cx: &Context<Self>) -> Option<Over> {
        let is_there = self.cards.shown.is_some() && self.cards.shown == self.due_teaser(cx);
        (is_there && self.cards.place.get().contains(&at)).then_some(Over::Teaser)
    }

    pub(super) fn render_teaser(
        &self,
        player: Size<Pixels>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let index = self.due_teaser(cx)?;
        let teaser = self.watch.read(cx).info_cards().teaser(index)?;
        let corner = self.upper_corner(player, window);
        let place = self.cards.place.clone();
        let start = match teaser.avatar.clone() {
            Some(avatar) => {
                img(avatar).flex_none().size(px(AVATAR)).rounded_full().object_fit(ObjectFit::Cover).into_any_element()
            }
            None => Icon::Info.view(AVATAR, white(1.0)).into_any_element(),
        };
        let note = div()
            // For screen readers. A finger goes to the area around it.
            .id("cards-teaser")
            .role(Role::Button)
            .aria_label(teaser.text.clone())
            .on_click(cx.listener(|this, _, _, cx| this.open_cards(cx)))
            .absolute()
            .top(corner.y)
            .right(corner.x)
            // The middle stays free, where most people tap for the controls.
            .max_w(player.width / 2.0 - corner.x)
            .tall(TEASER)
            .pl(px((TEASER - AVATAR) / 2.0))
            .pr_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .bg(black(0.6))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .child(canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ()).absolute().inset_0())
            .child(start)
            .child(div().min_w_0().truncate().child(teaser.text.clone()));
        let appears = Animation::new(SHOW).with_easing(|time| APPEAR.at(time));
        Some(note.with_animation(("teaser", index), appears, |note, time| note.opacity(time)))
    }
}
