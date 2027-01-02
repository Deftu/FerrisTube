use ferristube_backend::{Word, word};
use ferristube_innertube::LikeStatus;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, MouseButton, SharedString, Stateful, div, px};

use super::super::WatchPage;
use super::super::saved::Origin;
use super::{Offer, Panel};
use crate::cards::hides_counts;
use crate::extensions::Extensions;
use crate::fonts::Headline;
use crate::icons::Icon;
use crate::player::{AROUND, BACKDROP, shadowed};
use crate::theme::{black, white};
use crate::tooltip::tooltip;

const TITLE_LEFT: f32 = 24.0;
const TITLE_TOP: f32 = 21.0;
const TITLE_WIDTH: f32 = 1.0 / 3.0;
const TITLE_SIZE: f32 = 22.0;
const TITLE_LINE: f32 = 28.0;
const TITLE_SIDE: f32 = 12.0;
const RIGHT: f32 = 12.0;
const SIDE: f32 = 8.0;
const BOTTOM: f32 = 80.0;
const BUTTON: f32 = 40.0;
const GAP: f32 = 8.0;
const ICON: f32 = 24.0;
const SHADOW: f32 = 0.35;

impl WatchPage {
    // Opens the description.
    pub(super) fn render_full_screen_title(&self, stage: f32, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let player = self.player.read(cx);
        let opacity = if player.has_stats() { 0.0 } else { player.extras() };
        let backdrop = player.backdrop(BACKDROP);
        let details = self.details.as_ref().filter(|_| opacity > 0.0)?;
        let title = self.shown_title(details, cx);
        let text = || div().truncate().child(title.clone());
        Some(
            over_video("full-screen-title")
                .left(px(TITLE_LEFT - TITLE_SIDE))
                .top(px(TITLE_TOP))
                .px(px(TITLE_SIDE))
                .rounded_full()
                .hover(|style| style.bg(backdrop))
                .when(player.shows_hdr(), |title| title.bg(backdrop))
                .max_w(px(stage * TITLE_WIDTH))
                .opacity(opacity)
                .text_size(px(TITLE_SIZE))
                .line_height(px(TITLE_LINE))
                .headline()
                .text_color(white(1.0))
                .child(shadowed(AROUND, 0.5, text))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Description, cx))),
        )
    }

    pub(super) fn render_full_screen_buttons(
        &self,
        offer: Offer,
        lift: f32,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let player = self.player.read(cx);
        let (opacity, backdrop) = (player.extras(), player.backdrop(BACKDROP));
        let details = self.details.as_ref().filter(|_| opacity > 0.0)?;
        let hidden = cx.global::<Extensions>().tidy().parts();
        let has_likes = self.origin == Origin::YouTube && !hidden.has(Part::LikeButtons);
        let has_counts = !hides_counts(cx);
        let (like_icon, likes) = match details.like_status {
            LikeStatus::Liked => (Icon::Liked, &details.likes_when_liked),
            _ => (Icon::Like, &details.likes),
        };
        let dislike_icon = match details.like_status {
            LikeStatus::Disliked => Icon::Disliked,
            _ => Icon::Dislike,
        };
        let likes =
            Some(likes.clone()).filter(|likes| has_counts && likes.starts_with(|sign: char| sign.is_ascii_digit()));
        let likes = match likes {
            Some(likes) => format!("{} • {likes}", word(Word::Like, cx)).into(),
            None => word(Word::Like, cx),
        };
        let dislikes = self.dislikes.as_ref().filter(|_| has_counts).map(|count| count.exact.clone());
        let rate = |status| cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.rate(status, cx));
        let opens = |panel| cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.toggle_panel(panel, cx));
        Some(
            over_video("quick-actions")
                .right(px(RIGHT))
                .bottom(px(BOTTOM + lift))
                .opacity(opacity)
                .px(px(SIDE))
                .rounded_full()
                .bg(backdrop)
                .flex()
                .gap(px(GAP))
                .when(has_likes, |row| {
                    let film = details.like_motion.film(true, cx).filter(|_| details.like_status == LikeStatus::Liked);
                    let like_icon = match film {
                        Some(film) => film.view(ICON, shaded(Icon::Like), shaded(like_icon)),
                        None => shaded(like_icon).into_any_element(),
                    };
                    let like = quick_button("quick-like", like_icon, likes).on_click(rate(LikeStatus::Liked));
                    let dislike = quick_action(
                        "quick-dislike",
                        dislike_icon,
                        dislikes.unwrap_or_else(|| word(Word::Dislike, cx)),
                    );
                    row.child(div().flex().child(like).child(dislike.on_click(rate(LikeStatus::Disliked))))
                })
                .when(offer.has_comments, |row| {
                    row.child(
                        quick_action("quick-comments", Icon::Comment, word(Word::Comments, cx))
                            .on_click(opens(Panel::Comments)),
                    )
                })
                .when(offer.has_chat, |row| {
                    row.child(quick_action("quick-chat", Icon::Live, "Live chat").on_click(opens(Panel::Chat)))
                })
                .when(!hidden.has(Part::ShareButton), |row| {
                    let share = quick_action("quick-share", Icon::Share, word(Word::Share, cx));
                    row.child(share.on_click(cx.listener(|this, _, window, cx| this.share(window, cx))))
                })
                .when(!hidden.has(Part::MoreButton), |row| {
                    let more = quick_action("quick-more", Icon::MoreHorizontal, word(Word::MoreActions, cx));
                    row.child(more.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let has_download = !cx.global::<Extensions>().tidy().hides(Part::DownloadButton);
                        let order = this.details.as_ref().filter(|_| has_download);
                        let order = order.and_then(|details| this.download_order(details, cx));
                        this.open_more_menu(event.position(), order, 0.0, cx);
                    })))
                }),
        )
    }
}

// Clicks on it don't reach the video.
fn over_video(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
}

fn quick_action(id: &'static str, icon: Icon, label: impl Into<SharedString>) -> Stateful<Div> {
    quick_button(id, shaded(icon), label)
}

fn shaded(icon: Icon) -> Div {
    let shadow = |&(x, y): &(f32, f32)| div().absolute().left(px(x)).top(px(y)).child(icon.view(ICON, black(SHADOW)));
    div().relative().flex_none().size(px(ICON)).children(AROUND.iter().map(shadow)).child(
        // Above its shadows, which have places of their own.
        div().relative().child(icon.view(ICON, white(1.0))),
    )
}

fn quick_button(id: &'static str, icon: impl IntoElement, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .group(id)
        .relative()
        .size(px(BUTTON))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|style| style.bg(white(0.1)))
        .active(|style| style.bg(white(0.2)))
        .tooltip(tooltip(label))
        .child(icon)
}
