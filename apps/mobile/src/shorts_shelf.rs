use std::rc::Rc;

use ferristube_tidy::{Sieve, Sifted};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme, black, white};
use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, ObjectFit, Role, SharedString, Stateful, Window, div, img, linear_color_stop,
    linear_gradient, px, rgb,
};

use crate::video::Video;

// Measured on YouTube's app for Android, as everything here that has no other note.
const SIDE: f32 = 12.0;
const GAP: f32 = 8.0;
const TALLER: f32 = 264.0 / 176.0;
const RADIUS: f32 = 8.0;
const COUNT: usize = 4;
const TEXT_SIDE: f32 = 8.0;
const LINE: f32 = 16.0;
const BADGE: (f32, f32) = (32.0, 20.0);
const BADGE_RADIUS: f32 = 4.0;
// The middle of the dots, from the right edge and from the top.
const DOTS: (f32, f32) = (13.0, 17.0);
const BELOW: f32 = 31.0;
// Guessed: the heading, the height of the shade, its strength, the size of the letters, and what a finger can hit around the dots.
const HEADING: f32 = 48.0;
const SHADE: f32 = 96.0;
const SHADE_STRENGTH: f32 = 0.7;
const LETTERS: f32 = 14.0;
const REACH: f32 = 40.0;
const DOTS_ICON: f32 = 20.0;

pub struct Shelf {
    pub title: SharedString,
    pub shorts: Sifted<Rc<Video>>,
}

impl Shelf {
    pub fn new(title: SharedString, shorts: Vec<Rc<Video>>, sieve: Option<&Sieve>) -> Self {
        let mut shelf = Self { title, shorts: Sifted::default() };
        shelf.shorts.extend(shorts, hider(sieve));
        shelf
    }

    pub fn sift(&mut self, sieve: Option<&Sieve>) {
        self.shorts.sift(hider(sieve));
    }

    // Two beside each other for every column of videos.
    pub fn view(
        &self,
        index: usize,
        columns: usize,
        width: f32,
        on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
        on_more: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Stateful<Div> {
        let (on_open, on_more) = (Rc::new(on_open), Rc::new(on_more));
        let beside = 2 * columns.max(1);
        #[expect(clippy::cast_precision_loss, reason = "a screen has few columns")]
        let card = (width - 2.0 * SIDE - GAP * (beside - 1) as f32) / beside as f32;
        let shorts = self.shorts.iter().take(COUNT.max(beside)).enumerate().map(|(place, short)| {
            let (on_open, on_more) = (on_open.clone(), on_more.clone());
            short_card(
                place,
                short,
                card,
                RADIUS,
                move |short, window, cx| on_open(short, window, cx),
                move |short, window, cx| on_more(short, window, cx),
                cx,
            )
        });
        let heading = div()
            .h(px(HEADING))
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(18.0))
            .font_weight(FontWeight::BOLD)
            .child(Icon::ShortsFilled.view(24.0, rgb(BRAND)))
            .child(self.title.clone());
        let cards = div().px(px(SIDE)).flex().flex_wrap().gap(px(GAP)).children(shorts.collect::<Vec<_>>());
        div().id(("shorts", index)).w_full().pb(px(BELOW)).child(heading).child(cards)
    }
}

// Whether a video is left out of a list.
pub fn hider(sieve: Option<&Sieve>) -> Option<impl Fn(&Rc<Video>) -> bool> {
    sieve.filter(|sieve| !sieve.is_open()).map(|sieve| {
        move |video: &Rc<Video>| (sieve.hides_shorts() && video.short.is_some()) || sieve.hides_listed(&video.listed())
    })
}

pub fn short_card(
    place: usize,
    short: &Rc<Video>,
    width: f32,
    radius: f32,
    on_open: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    on_more: impl Fn(&Rc<Video>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let (opened, asked) = (short.clone(), short.clone());
    let (shown_title, picture) = short.look(cx);
    let theme = cx.global::<Theme>();
    let title = div()
        .absolute()
        .left_0()
        .bottom_0()
        .w_full()
        .h(px(SHADE))
        .p(px(TEXT_SIDE))
        .flex()
        .flex_col()
        .justify_end()
        .rounded_b(px(radius))
        .bg(linear_gradient(180.0, linear_color_stop(black(0.0), 0.0), linear_color_stop(black(SHADE_STRENGTH), 1.0)))
        .child(
            div()
                .text_size(px(LETTERS))
                .line_height(px(LINE))
                .font_weight(FontWeight::MEDIUM)
                .line_clamp(2)
                .text_ellipsis()
                .child(shown_title.clone()),
        );
    let badge = short.badge.clone().map(|badge| {
        div()
            .absolute()
            .left(px(TEXT_SIDE))
            .top(px(TEXT_SIDE))
            .min_w(px(BADGE.0))
            .h(px(BADGE.1))
            .px_1()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(BADGE_RADIUS))
            .bg(white(1.0))
            .text_color(rgb(0x0f0f0f))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .child(badge)
    });
    let more = div()
        .id("more")
        .role(Role::Button)
        .aria_label("More")
        .absolute()
        .right(px(DOTS.0 - REACH / 2.0))
        .top(px(DOTS.1 - REACH / 2.0))
        .size(px(REACH))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_more(&asked, window, cx);
        })
        .child(Icon::More.view(DOTS_ICON, white(1.0)));
    div()
        .id(("short", place))
        .role(Role::Button)
        .aria_label(shown_title.clone())
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(width * TALLER))
        .overflow_hidden()
        .rounded(px(radius))
        .bg(theme.chip)
        .text_color(white(1.0))
        .active(|card| card.opacity(0.8))
        .on_click(move |_, window, cx| on_open(&opened, window, cx))
        .children(picture.map(|picture| {
            img(picture).size_full().aspect_ratio(1.0 / TALLER).rounded(px(radius)).object_fit(ObjectFit::Cover)
        }))
        .child(title)
        .children(badge)
        .child(more)
}
