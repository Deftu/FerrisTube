use ferristube_backend::{Word, word};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme, white};
use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, Rgba, Role, SharedString, Stateful, Transformation, Window, div, percentage, px, rgb,
};

use crate::letters::Grows;
use crate::press::Touchable;
// Measured on YouTube's app for Android: the middle of the bar. What is drawn of the logo is 19 high, and of search 20.
pub const TOP_BAR: f32 = 48.0;
const LOGO: f32 = 20.5;
const SEARCH: f32 = 27.5;
const BELL: f32 = 26.0;
// Of a page's name, which begins 72 from the left.
const TITLE: f32 = 20.0;
const TITLE_SIDE: f32 = 4.0;
const BEFORE_TITLE: f32 = 20.0;
// Guessed.
const BADGE: f32 = 16.0;
const ORANGE: u32 = 0xf4511e;

pub fn top_bar(
    // Nothing if there is no bell.
    bell: Option<Option<SharedString>>,
    theme: &Theme,
    cx: &App,
    on_bell: impl Fn(&mut Window, &mut App) + 'static,
    on_search: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let badge = bell.clone().flatten().map(|count| {
        div()
            .absolute()
            .top(px(6.0))
            .left(px(TOP_BAR / 2.0))
            .min_w(px(BADGE))
            .tall(BADGE)
            .px(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(BRAND))
            .text_color(white(1.0))
            .text_size(px(10.0))
            .font_weight(FontWeight::MEDIUM)
            .child(count)
    });
    div()
        .w_full()
        .h(px(TOP_BAR))
        .pl(px(12.0))
        .flex()
        .items_center()
        .child(Icon::Logo.view(LOGO, rgb(ORANGE)))
        .child(div().flex_1().pl_2().text_size(px(18.0)).font_weight(FontWeight::BOLD).child("FerrisTube"))
        .when(bell.is_some(), |bar| {
            bar.child(
                icon_button("bell", Icon::NotificationsLight, text::notifications::TITLE.get(), BELL, theme)
                    .relative()
                    .on_click(move |_, window, cx| on_bell(window, cx))
                    .children(badge),
            )
        })
        .child(
            icon_button("search", Icon::SearchLight, word(Word::Search, cx), SEARCH, theme)
                .on_click(move |_, window, cx| on_search(window, cx)),
        )
}

// For a page that opened over another one.
pub fn title_bar(title: SharedString, theme: &Theme, on_back: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    let back = icon_button("back", Icon::Back, text::common::BACK.get(), 24.0, theme)
        .on_click(move |_, window, cx| on_back(window, cx));
    let title = div().flex_1().min_w_0().truncate().text_size(px(TITLE)).font_weight(FontWeight::MEDIUM).child(title);
    div()
        .w_full()
        .h(px(TOP_BAR))
        .px(px(TITLE_SIDE))
        .flex()
        .items_center()
        .gap(px(BEFORE_TITLE))
        .child(back)
        .child(title)
}

pub fn icon_button(
    id: &'static str,
    icon: Icon,
    label: impl Into<SharedString>,
    size: f32,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .size(px(TOP_BAR))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .lights_up(theme)
        .child(match icon {
            Icon::Back => BackArrow { size, color: theme.text }.into_any_element(),
            _ => icon.view(size, theme.text).into_any_element(),
        })
}

// The arrow down, turned to point back.
#[derive(IntoElement)]
struct BackArrow {
    size: f32,
    color: Rgba,
}

impl RenderOnce for BackArrow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let turn = if cx.direction().is_rtl() { 0.75 } else { 0.25 };
        Icon::Down.view(self.size, self.color).with_transformation(Transformation::rotate(percentage(turn)))
    }
}
