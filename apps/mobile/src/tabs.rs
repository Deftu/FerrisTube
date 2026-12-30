use std::rc::Rc;

use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{App, Div, ImageSource, ObjectFit, Pixels, Role, Window, div, img, px, rgb};

// Without what the system has below them.
pub const TABS: f32 = 48.0;
// Measured on YouTube's app for Android, from the upper edge of the bar.
const ICON_MIDDLE: f32 = 17.0;
const NAME_MIDDLE: f32 = 37.0;
const CREATE: f32 = 36.5;
const PICTURE: f32 = 24.0;
const DOT: f32 = 8.0;
// So that what is drawn of the icons is about 22 high, and of the plus 18.5.
const ICON: f32 = 26.0;
const PLUS: f32 = 32.0;
const NAME_LINE: f32 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Home,
    Shorts,
    Subscriptions,
    You,
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Shorts => "Shorts",
            Self::Subscriptions => "Subscriptions",
            Self::You => "You",
        }
    }

    pub fn icon(self, is_open: bool) -> Icon {
        match (self, is_open) {
            (Self::Home, true) => Icon::HomeFilled,
            (Self::Home, false) => Icon::Home,
            (Self::Shorts, true) => Icon::ShortsFilled,
            (Self::Shorts, false) => Icon::Shorts,
            (Self::Subscriptions, true) => Icon::SubscriptionsFilled,
            (Self::Subscriptions, false) => Icon::Subscriptions,
            (Self::You, _) => Icon::Account,
        }
    }
}

// What an account adds to them, and which of them the person keeps.
#[derive(Clone)]
pub struct Marks {
    // Something came out in the subscriptions.
    pub has_news: bool,
    // The account's own, in place of an icon.
    pub picture: Option<ImageSource>,
    pub has_shorts: bool,
    pub has_create: bool,
}

impl Default for Marks {
    fn default() -> Self {
        Self { has_news: false, picture: None, has_shorts: true, has_create: true }
    }
}

pub fn tab_bar(
    open: Tab,
    marks: &Marks,
    below: Pixels,
    theme: &Theme,
    on_open: impl Fn(Tab, &mut Window, &mut App) + 'static,
    on_create: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let on_open = Rc::new(on_open);
    let tab = |tab: Tab| {
        let on_open = on_open.clone();
        let is_open = tab == open;
        let icon = match marks.picture.clone().filter(|_| tab == Tab::You) {
            Some(picture) => div()
                .flex_none()
                .size(px(PICTURE))
                .rounded_full()
                .bg(theme.chip)
                .my(px((ICON - PICTURE) / 2.0))
                .child(img(picture).size_full().rounded_full().object_fit(ObjectFit::Cover)),
            None => div().child(tab.icon(is_open).view(ICON, theme.text)),
        };
        let dot = (marks.has_news && tab == Tab::Subscriptions)
            .then(|| div().absolute().top_0().right_0().size(px(DOT)).rounded_full().bg(rgb(BRAND)));
        div()
            .id(tab.name())
            .role(Role::Tab)
            .aria_label(tab.name())
            .aria_selected(is_open)
            .flex_1()
            .h_full()
            .pt(px(ICON_MIDDLE - ICON / 2.0))
            .flex()
            .flex_col()
            .items_center()
            .active(|tab| tab.opacity(0.7))
            .on_click(move |_, window, cx| on_open(tab, window, cx))
            .child(div().relative().child(icon).children(dot))
            .child(
                div()
                    .mt(px(NAME_MIDDLE - NAME_LINE / 2.0 - ICON_MIDDLE - ICON / 2.0))
                    .text_size(px(10.0))
                    .line_height(px(NAME_LINE))
                    .child(tab.name()),
            )
    };
    let (home, shorts) = (tab(Tab::Home), marks.has_shorts.then(|| tab(Tab::Shorts)));
    let after = [Tab::Subscriptions, Tab::You].map(tab);
    let pressed = theme.chip_hover;
    // Not a tab: it has no page, and stays as it is.
    let create = div()
        .id("create")
        .role(Role::Button)
        .aria_label("Create")
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| on_create(window, cx))
        .child(
            div()
                .id("circle")
                .size(px(CREATE))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.chip)
                .active(move |circle| circle.bg(pressed))
                .child(Icon::Add.view(PLUS, theme.text)),
        );
    div()
        .flex_none()
        .w_full()
        .h(px(TABS) + below)
        .pb(below)
        .occlude()
        .flex()
        .bg(theme.background)
        .text_color(theme.text)
        .child(home)
        .children(shorts)
        .when(marks.has_create, |bar| bar.child(create))
        .children(after)
}
