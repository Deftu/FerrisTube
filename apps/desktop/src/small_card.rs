use gpui::prelude::*;
use gpui::{Context, Div, ElementId, EventEmitter, FontWeight, ObjectFit, SharedString, Stateful, div, img, px};

use crate::card_hover::{hover_layer, hovering};
use crate::card_margin::Margin;
use crate::card_state::gone_card;
use crate::cards::{
    CardView, SMALL_RADIUS, VIDEO_ASPECT, beside_title, card_frame, channel_name, hides_counts, mixed_card, more_below,
};
use crate::game_card::GameCard;
use crate::navigation::PageEvent;
use crate::post_card::{TILE_WIDTH, post_tile};
use crate::theme::Theme;

pub const SMALL_CARD: f32 = 210.0;
pub const BOX_HEIGHT: f32 = 290.0;

// The cards of the shelves that don't grow with the window.
pub fn small_card<T: EventEmitter<PageEvent>>(
    id: impl Into<ElementId>,
    card: &CardView,
    margin: Margin,
    theme: &Theme,
    cx: &Context<T>,
) -> Stateful<Div> {
    let subject = card.subject();
    if let Some((state, gone)) = subject.state().and_then(|state| Some((state, state.gone()?))) {
        let gone = gone_card(state, &gone, theme, cx).size_full();
        return div().id(id).flex_none().w(px(SMALL_CARD)).h(px(SMALL_CARD / VIDEO_ASPECT)).child(gone);
    }
    let text = |name: &SharedString, gap: f32| {
        div()
            .flex_1()
            .min_w_0()
            .pt_2()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(theme.text_secondary)
            .child(
                div()
                    .w_full()
                    .line_clamp(2)
                    .text_ellipsis()
                    .pb(px(gap))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(name.clone()),
            )
    };
    let more = || more_below(&subject, margin, theme, cx);
    let line = |text: &SharedString| div().truncate().child(text.clone());
    let frame = |id: ElementId| {
        card_frame(id, &subject, margin, theme, cx).w(px(SMALL_CARD + margin.reach)).flex_none().flex().flex_col()
    };
    match card {
        CardView::Video(video) => {
            let (name, image) = video.look(cx);
            let layer = hover_layer(&video.state, image.as_ref(), cx);
            let picture = video.thumbnail.view_of(image, SMALL_CARD, SMALL_CARD / VIDEO_ASPECT, theme).children(layer);
            let channel = video
                .channel
                .as_ref()
                .map(|name| channel_name(name, video.channel_id.as_ref(), video.is_verified, theme, cx));
            let text = beside_title(text(&name, 8.0), &name).children(channel).children(video.details_line(theme, cx));
            hovering(frame(id.into()), &video.state, true, cx)
                .child(picture)
                .child(div().flex().child(text).child(more()))
        }
        CardView::Playlist(playlist) => {
            let channel = playlist
                .channel
                .as_ref()
                .map(|name| channel_name(name, playlist.channel_id.as_ref(), false, theme, cx));
            let text = beside_title(text(&playlist.title, 3.0), &playlist.title)
                .children(channel)
                .children(playlist.details.as_ref().map(line));
            frame(id.into()).child(playlist.stack(SMALL_CARD, theme, cx)).child(div().flex().child(text).child(more()))
        }
        CardView::Game(game) => {
            let details = game.details.as_ref().filter(|_| !hides_counts(cx));
            let text = text(&game.name, 5.0).children(details.map(line));
            frame(id.into()).child(game.view(SMALL_CARD, theme)).child(text)
        }
        CardView::Short(short) => {
            let picture = short.thumbnail.view_of(short.picture(cx), SMALL_CARD, SMALL_CARD / VIDEO_ASPECT, theme);
            let text = beside_title(text(&short.title, 8.0), &short.title);
            let text = text.children(short.visible_details(cx).map(line));
            frame(id.into()).child(picture).child(div().flex().child(text).child(more()))
        }
        CardView::Post(post) => post_tile(id, post, TILE_WIDTH, margin, theme, cx),
        CardView::Channel(_) => mixed_card(id, card, false, SMALL_CARD, margin, theme, cx),
    }
}

impl GameCard {
    pub fn view(&self, width: f32, theme: &Theme) -> Div {
        let height = width * BOX_HEIGHT / SMALL_CARD;
        let picture = self.picture.clone().map(|picture| {
            img(picture).size_full().aspect_ratio(width / height).rounded(px(SMALL_RADIUS)).object_fit(ObjectFit::Cover)
        });
        div().flex_none().w(px(width)).h(px(height)).rounded(px(SMALL_RADIUS)).bg(theme.chip).children(picture)
    }
}
