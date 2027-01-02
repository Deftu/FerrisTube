use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::LikeStatus;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Change, Corners, Div, FontWeight, Hsla, Rgba, Role, SharedString, Stateful, Window, changing, div, px, rgb,
};

use crate::letters::{Grows, are_large, beside};
use crate::motion::{JUMP, JUMP_SWELLS};
use crate::press::Touchable;
use crate::tone::is_light;
use crate::tools::hides;
use crate::video::Video;
use crate::video_row::{ASPECT, avatar, facts, thumbnail_in, waiting_bar};

// Measured on a card of December 2026, from the lower edge of the picture.
const SIDE: f32 = 16.0;
const ABOVE_TITLE: f32 = 12.0;
const TITLE_LINE: f32 = 20.0;
const ABOVE_ROW: f32 = 10.0;
const ROW: f32 = 36.0;
const BELOW_ROW: f32 = 18.0;
const BESIDE_AVATAR: f32 = 8.0;
const NAME_LINE: f32 = 18.0;
const RADIUS: f32 = 12.0;
// To the next one.
const GAP: f32 = 20.0;
// From the middle of one button to the next one's, and what a finger can hit.
const BUTTON: (f32, f32) = (42.0, 48.0);
const ICON: f32 = 22.0;
// How much lighter it is than the page.
const LIGHTER: f32 = 0.08;
const LIGHT_GROUND: u32 = 0xf2f2f4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Open,
    Channel,
    Like,
    Comments,
    Save,
    More,
}

pub fn card_color(theme: &Theme) -> Hsla {
    if is_light(theme) { theme.background.into() } else { Hsla::from(theme.text).opacity(LIGHTER) }
}

// Of the page that the cards are on. White cards need a darker one.
pub fn ground(theme: &Theme) -> Rgba {
    if is_light(theme) { rgb(LIGHT_GROUND) } else { theme.background }
}

// A video on Home, with its buttons. `liked` is when the person liked it here, if they did.
pub fn home_card(
    index: usize,
    video: &Rc<Video>,
    // How wide it is, and how round the corners of its picture are.
    (width, radius): (f32, f32),
    rating: LikeStatus,
    liked: Option<Duration>,
    on_deed: impl Fn(Deed, &Rc<Video>, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Stateful<Div> {
    let (theme, is_large) = (cx.global::<Theme>(), are_large());
    let (title, picture) = video.look(cx);
    let deed = |deed: Deed| {
        let (on_deed, video) = (on_deed.clone(), video.clone());
        move |window: &mut Window, cx: &mut App| on_deed(deed, &video, window, cx)
    };
    let button = |id: &'static str, icon: Icon, name: SharedString, change: Option<Change>, act: Deed| {
        let act = deed(act);
        let (width, height) = BUTTON;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .flex_none()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .lights_up(theme)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                act(window, cx);
            })
            .child(changing(icon.view(ICON, theme.text), change))
    };
    let jump = liked.map(|since| Change { since, lasts: JUMP, swells: JUMP_SWELLS, ..Change::default() });
    let thumb = if rating == LikeStatus::Liked { Icon::Liked } else { Icon::Like };
    let (open, channel, hold) = (deed(Deed::Open), deed(Deed::Channel), deed(Deed::More));
    // A mix belongs to no channel, and has no picture of one. What the buttons do would only go for its first video.
    let is_mix = video.is_mix();
    let names = video.handle.clone().or_else(|| video.channel.clone()).map(|name| div().truncate().child(name));
    let words = div()
        .flex_1()
        .min_w_0()
        .text_size(px(12.0))
        .line_height(px(NAME_LINE))
        .text_color(theme.text_secondary)
        .children(names)
        .child(facts(video, theme));
    let who = div()
        .id("channel")
        .role(Role::Button)
        .aria_label(video.channel.clone().unwrap_or_else(|| text::channel::UNNAMED.get().into()))
        .min_w_0()
        .tall(ROW)
        .map(|who| if is_large { who.w_full() } else { who.flex_1() })
        .flex()
        .items_center()
        .gap(px(BESIDE_AVATAR))
        .rounded_full()
        .when(video.channel_id.is_some(), |who| {
            who.lights_up(theme).on_click(move |_, window, cx| {
                cx.stop_propagation();
                channel(window, cx);
            })
        })
        .child(avatar(video.avatar.clone(), ROW, theme));
    let bare = div().tall(ROW).pl(px(SIDE)).pr(px(SIDE)).flex().items_center();
    let (who, row) = match (is_mix, is_large) {
        (true, _) => (None, bare.child(words)),
        (false, true) => (Some(div().px(px(SIDE)).child(who.child(words))), bare.justify_between()),
        (false, false) => (None, bare.child(who.child(words))),
    };
    let row = row
        .when(!is_mix && !hides(Part::LikeButtons, cx), |row| {
            row.child(button("like", thumb, word(Word::Like, cx), jump, Deed::Like))
        })
        // A stream has a chat instead.
        .when(!is_mix && !hides(Part::Comments, cx) && !video.is_live, |row| {
            row.child(button("comments", Icon::Comment, word(Word::Comments, cx), None, Deed::Comments))
        })
        .when(!is_mix && !hides(Part::SaveButton, cx), |row| {
            row.child(button("save", Icon::Save, word(Word::Save, cx), None, Deed::Save))
        })
        .child(button(
            "more",
            Icon::MoreHorizontal,
            word_or(Word::MoreActions, text::common::MORE.get(), cx),
            None,
            Deed::More,
        ));
    let words = div()
        .rounded_b(px(RADIUS))
        .bg(card_color(theme))
        .pt(px(ABOVE_TITLE))
        .pb(px(BELOW_ROW))
        .flex()
        .flex_col()
        .gap(px(ABOVE_ROW))
        .child(
            div()
                .px(px(SIDE))
                .text_size(px(16.0))
                .line_height(px(TITLE_LINE))
                .font_weight(FontWeight::MEDIUM)
                .line_clamp(2)
                .text_ellipsis()
                // So that all cards beside each other are as high.
                .when(radius > 0.0, |words| words.h(px(2.0 * beside(16.0, TITLE_LINE))))
                .child(title.clone()),
        )
        .children(who)
        .child(row);
    let top = Corners { top_left: px(radius), top_right: px(radius), ..Corners::default() };
    let card = div()
        .id(("video", index))
        .role(Role::Button)
        .aria_label(video.label.clone().unwrap_or(title))
        .w_full()
        .rounded_t(px(radius))
        .rounded_b(px(RADIUS))
        .ripples(theme)
        .on_click(move |_, window, cx| open(window, cx))
        .holds(move |window, cx| hold(window, cx))
        .child(thumbnail_in(video, picture, (width, width / ASPECT), top, theme))
        .child(words);
    div().id(("card", index)).w_full().pb(px(GAP)).child(card)
}

pub fn waiting_card(width: f32, theme: &Theme) -> impl IntoElement + use<> {
    let words =
        div().flex_1().flex().flex_col().gap(px(6.0)).child(waiting_bar(0.4, theme)).child(waiting_bar(0.3, theme));
    div().w_full().pb(px(GAP)).child(div().w_full().h(px(width / ASPECT)).bg(theme.chip)).child(
        div()
            .rounded_b(px(RADIUS))
            .bg(card_color(theme))
            .px(px(SIDE))
            .pt(px(ABOVE_TITLE))
            .pb(px(BELOW_ROW))
            .flex()
            .flex_col()
            .gap(px(ABOVE_ROW))
            .child(div().h(px(TITLE_LINE)).flex().items_center().child(waiting_bar(0.7, theme)))
            .child(
                div()
                    .h(px(ROW))
                    .flex()
                    .items_center()
                    .gap(px(BESIDE_AVATAR))
                    .child(avatar(None, ROW, theme))
                    .child(words),
            ),
    )
}
