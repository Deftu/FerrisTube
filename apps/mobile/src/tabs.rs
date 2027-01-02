use std::rc::Rc;

use crate::press::Touchable;
use crate::top_bar::TOP_BAR;
use crate::wide::{RAIL, bar};
use ferristube_backend::{Word, word};
use ferristube_gpui_sys::blur_below;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{
    App, Div, Hsla, ImageSource, ObjectFit, Pixels, Rgba, Role, SharedString, Window, canvas, div, fill, img, px, rgb,
};

// Without what the system has below them.
pub const TABS: f32 = 58.0;
// Guessed: how much of the bar's own color covers the blurred page below it, and how wide the blur is.
const TINTED: f32 = 0.85;
const BLUR: Pixels = px(9.0);
// Measured on YouTube's app for Android, from the upper edge of the bar.
const ICON_MIDDLE: f32 = 17.0;
const ICON_MIDDLE_ALONE: f32 = 30.0;
const NAME_MIDDLE: f32 = 37.0;
const CREATE: f32 = 36.5;
const PICTURE: f32 = 24.0;
pub const DOT: f32 = 8.0;
// Until October 2026 the subscriptions had a place in the bar, and every place had its name. Both can come back.
pub const SUBSCRIPTIONS_IN_BAR: bool = false;
const HAS_NAMES: bool = false;
// So that what is drawn of the icons is about 22 high, and of the plus 18.5.
const ICON: f32 = 26.0;
const PLUS: f32 = 32.0;
const NAME_LINE: f32 = 12.0;
// The plus in a ring, where nothing has a name.
const RING: f32 = 22.0;
const RIM: f32 = 2.0;
const PLUS_IN_RING: f32 = 18.0;
// Guessed: how high each of them is beside the page.
const PLACE: f32 = 64.0;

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

    fn label(self, cx: &App) -> SharedString {
        let word_of = match self {
            Self::Home => Word::Home,
            Self::Shorts => Word::Shorts,
            Self::Subscriptions => Word::Subscriptions,
            Self::You => Word::You,
        };
        word(word_of, cx)
    }

    // The place in the bar that leads to it.
    pub fn place(self) -> Self {
        if self == Self::Subscriptions && !SUBSCRIPTIONS_IN_BAR { Self::Home } else { self }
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
    // There is a new version of the app, which the settings have.
    pub has_update: bool,
    // The account's own, in place of an icon.
    pub picture: Option<ImageSource>,
    pub has_shorts: bool,
    pub has_create: bool,
}

impl Default for Marks {
    fn default() -> Self {
        Self { has_news: false, has_update: false, picture: None, has_shorts: true, has_create: true }
    }
}

// How much of a page the bar covers, with what the system has below it. On a large window, the tabs are beside the page.
pub fn bar_height(window: &Window) -> Pixels {
    window.insets().safe_area.bottom + bar(window)
}

// Where the system leaves room for them.
#[derive(Clone, Copy, PartialEq)]
pub enum Room {
    Below(Pixels),
    // From the left and from the top.
    Beside(Pixels, Pixels),
}

pub struct Ground {
    pub room: Room,
    // The page goes on below the bar.
    pub is_glass: bool,
}

pub fn tab_bar(
    open: Tab,
    marks: &Marks,
    below: Ground,
    theme: &Theme,
    cx: &App,
    on_open: impl Fn(Tab, &mut Window, &mut App) + 'static,
    on_create: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let on_open = Rc::new(on_open);
    let Ground { room, is_glass } = below;
    let is_beside = matches!(room, Room::Beside(..));
    let tab = |tab: Tab| {
        let on_open = on_open.clone();
        let is_open = tab == open.place();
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
        let has_dot = match tab {
            Tab::Subscriptions => marks.has_news,
            Tab::You => marks.has_update,
            _ => false,
        };
        let dot = has_dot.then(|| div().absolute().top_0().right_0().size(px(DOT)).rounded_full().bg(rgb(BRAND)));
        div()
            .id(tab.name())
            .role(Role::Tab)
            .aria_label(tab.label(cx))
            .aria_selected(is_open)
            .map(|tab| match is_beside {
                true => tab.w_full().h(px(PLACE)).pt(px((PLACE - ICON) / 2.0)),
                false => {
                    tab.flex_1().h_full().pt(px(if HAS_NAMES { ICON_MIDDLE } else { ICON_MIDDLE_ALONE } - ICON / 2.0))
                }
            })
            .flex()
            .flex_col()
            .items_center()
            .rounded_full()
            .lights_up(theme)
            .on_click(move |_, window, cx| on_open(tab, window, cx))
            .child(div().relative().child(icon).children(dot))
            .children(HAS_NAMES.then(|| {
                div()
                    .mt(px(NAME_MIDDLE - NAME_LINE / 2.0 - ICON_MIDDLE - ICON / 2.0))
                    .text_size(px(10.0))
                    .line_height(px(NAME_LINE))
                    .child(tab.label(cx))
            }))
    };
    let (home, shorts) = (tab(Tab::Home), marks.has_shorts.then(|| tab(Tab::Shorts)));
    let subscriptions = SUBSCRIPTIONS_IN_BAR.then(|| tab(Tab::Subscriptions));
    let you = tab(Tab::You);
    // Not a tab: it has no page, and stays as it is.
    let create = div()
        .id("create")
        .role(Role::Button)
        .aria_label(text::phone::CREATE.get())
        .map(|create| if is_beside { create.w_full().h(px(PLACE)) } else { create.flex_1().h_full() })
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| on_create(window, cx))
        .child(
            div()
                .id("circle")
                .size(px(if HAS_NAMES { CREATE } else { RING }))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .map(|circle| match HAS_NAMES {
                    true => circle.bg(theme.chip),
                    false => circle.border(px(RIM)).border_color(theme.text),
                })
                .lights_up(theme)
                .child(Icon::Add.view(if HAS_NAMES { PLUS } else { PLUS_IN_RING }, theme.text)),
        );
    div()
        .flex_none()
        .map(|bar| match room {
            Room::Below(below) => bar.w_full().h(px(TABS) + below).pb(below),
            Room::Beside(left, top) => bar.w(px(RAIL) + left).h_full().pl(left).pt(top + px(TOP_BAR)).flex_col(),
        })
        .occlude()
        .flex()
        .relative()
        .child(ground(theme.background, is_glass))
        .text_color(theme.text)
        .child(home)
        .children(shorts)
        .when(marks.has_create, |bar| bar.child(create))
        .children(subscriptions)
        .child(you)
}

// The page shows through it, blurred, where the system can do that.
fn ground(color: Rgba, is_glass: bool) -> impl IntoElement {
    let paint = move |bounds, (), window: &mut Window, _: &mut App| {
        let is_seen_through = is_glass && blur_below(window, bounds, BLUR);
        window.paint_quad(fill(bounds, Hsla::from(color).opacity(if is_seen_through { TINTED } else { 1.0 })));
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}
